//! `risen-bot google-login`: signs a Google account in once and saves its refresh token, for
//! `[google] auth = "oauth"`.
//!
//! Standard OAuth flow for desktop apps: print a Google sign-in link, wait on a local port for
//! Google to redirect the browser back with a code, trade the code for a refresh token.

use super::auth::{OAuthClient, OAuthToken, SCOPES};
use crate::config::GoogleConfig;
use anyhow::{bail, Context, Result};
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use rand::Rng;
use serde::Deserialize;
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const AUTH_URI: &str = "https://accounts.google.com/o/oauth2/v2/auth";

#[derive(Deserialize)]
struct CodeExchange {
    refresh_token: Option<String>,
    access_token: String,
}

pub async fn google_login(cfg: &GoogleConfig, port: u16) -> Result<()> {
    let client = OAuthClient::from_file(&cfg.oauth_client_path)?;
    let http = super::http_client()?;
    let redirect_uri = format!("http://localhost:{port}");
    let state: String = rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();

    // Inside a container the published port arrives on the container's own interface.
    let bind = if std::path::Path::new("/.dockerenv").exists() { "0.0.0.0" } else { "127.0.0.1" };
    let listener = TcpListener::bind((bind, port))
        .await
        .with_context(|| format!("listening on port {port} for the sign-in redirect"))?;

    let enc = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "{AUTH_URI}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        enc(&client.client_id),
        enc(&redirect_uri),
        enc(SCOPES),
        enc(&state),
    );
    println!("Open this link in a browser on this computer and sign in with the Google account");
    println!("the bot should act as:\n\n{url}\n");
    println!("Waiting for Google to send the browser back to {redirect_uri} ...");

    let params = wait_for_redirect(&listener).await?;
    if let Some(err) = params.get("error") {
        bail!("Google sign-in was not completed: {err}");
    }
    anyhow::ensure!(params.get("state") == Some(&state), "sign-in response did not match this request; try again");
    let code = params.get("code").context("Google did not return a sign-in code")?;

    let resp = http
        .post(&client.token_uri)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
        ])
        .send()
        .await
        .context("exchanging the sign-in code")?;
    let status = resp.status();
    let body = resp.text().await?;
    anyhow::ensure!(status.is_success(), "Google refused the sign-in code ({status}): {body}");
    let exchange: CodeExchange = serde_json::from_str(&body).context("parsing Google's token response")?;
    let refresh_token = exchange
        .refresh_token
        .context("Google returned no refresh token; remove the app's access at https://myaccount.google.com/permissions and run google-login again")?;

    let account = http
        .get("https://www.googleapis.com/drive/v3/about")
        .query(&[("fields", "user(emailAddress)")])
        .bearer_auth(&exchange.access_token)
        .send()
        .await
        .ok();
    let account = match account {
        Some(r) => r
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v["user"]["emailAddress"].as_str().map(String::from))
            .unwrap_or_default(),
        None => String::new(),
    };

    let token = OAuthToken { refresh_token, account: account.clone() };
    let json = serde_json::to_string_pretty(&token)?;
    match std::fs::write(&cfg.oauth_token_path, &json) {
        Ok(()) => println!("\nSigned in as {account}. Saved to {}.", cfg.oauth_token_path),
        Err(e) => {
            println!("\nSigned in as {account}, but could not write {}: {e}", cfg.oauth_token_path);
            println!("Save the following as that file yourself (it is a secret, keep it out of git):\n\n{json}\n");
        }
    }
    println!("Make sure config.toml has  auth = \"oauth\"  under [google].");
    Ok(())
}

/// Accepts connections until one carries the OAuth redirect, answers it with a short page,
/// and returns its query parameters.
async fn wait_for_redirect(listener: &TcpListener) -> Result<HashMap<String, String>> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]);
        // "GET /?code=…&state=… HTTP/1.1"
        let target = request.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("");
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let params: HashMap<String, String> = query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_string(), percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().into_owned()))
            .collect();
        if !params.contains_key("code") && !params.contains_key("error") {
            // e.g. the browser asking for /favicon.ico
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        }
        let page = if params.contains_key("code") {
            "Signed in. You can close this tab and go back to the terminal."
        } else {
            "Sign-in was cancelled or refused. Check the terminal."
        };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        return Ok(params);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_desktop_client_file() {
        let dir = std::env::temp_dir().join(format!("risen-oauth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("client.json");
        std::fs::write(
            &path,
            r#"{"installed":{"client_id":"abc.apps.googleusercontent.com","project_id":"p",
               "auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token",
               "client_secret":"shh","redirect_uris":["http://localhost"]}}"#,
        )
        .unwrap();
        let c = OAuthClient::from_file(path.to_str().unwrap()).unwrap();
        assert_eq!(c.client_id, "abc.apps.googleusercontent.com");
        assert_eq!(c.client_secret, "shh");
        assert_eq!(c.token_uri, "https://oauth2.googleapis.com/token");
        std::fs::remove_dir_all(dir).ok();
    }
}
