//! A small Google API client (Drive v3 and Sheets v4), signed in as a service account or,
//! with OAuth, as a real Google account (see [`auth`]).

pub mod auth;
pub mod drive;
pub mod login;
pub mod sheets;

use anyhow::{Context, Result};
use crate::config::{GoogleAuthMode, GoogleConfig};
use auth::GoogleAuth;
use reqwest::{RequestBuilder, StatusCode};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .context("building HTTP client")
}

#[derive(Clone)]
pub struct GoogleClient {
    http: reqwest::Client,
    auth: Arc<GoogleAuth>,
}

impl GoogleClient {
    pub fn new(cfg: &GoogleConfig) -> Result<Self> {
        let http = http_client()?;
        let auth = match cfg.auth {
            GoogleAuthMode::ServiceAccount => GoogleAuth::service_account(&cfg.service_account_key_path, http.clone())?,
            GoogleAuthMode::Oauth => GoogleAuth::oauth(&cfg.oauth_client_path, &cfg.oauth_token_path, http.clone())?,
        };
        Ok(Self {
            http,
            auth: Arc::new(auth),
        })
    }

    /// Who the bot acts as, e.g. "service account x@y.iam.gserviceaccount.com".
    pub fn identity(&self) -> String {
        self.auth.identity()
    }

    pub fn is_service_account(&self) -> bool {
        self.auth.is_service_account()
    }

    /// Sends a request built by `build`, retrying rate limits and server errors.
    /// Sends a request, retrying when it is safe to. A request that was never sent (connection
    /// failed) or was refused for rate limiting (429) is always retried. A timeout or server
    /// error may come after Google already did the work, so those are retried only when
    /// `idempotent`: repeating it changes nothing (reads, writes to fixed cells).
    async fn send(&self, idempotent: bool, build: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<Value> {
        let mut delay = Duration::from_millis(800);
        for attempt in 1..=5 {
            let token = self.auth.token().await?;
            let resp = build(&self.http).bearer_auth(token).send().await;
            let resp = match resp {
                Ok(r) => r,
                Err(e) if attempt < 5 && (e.is_connect() || (idempotent && e.is_timeout())) => {
                    tokio::time::sleep(delay).await;
                    delay *= 2;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if status.is_success() {
                return if text.trim().is_empty() {
                    Ok(Value::Null)
                } else {
                    serde_json::from_str(&text).context("parsing Google API response")
                };
            }
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || (idempotent && status.is_server_error());
            if retryable && attempt < 5 {
                tracing::warn!("Google API returned {status}, retrying in {delay:?}");
                tokio::time::sleep(delay).await;
                delay *= 2;
                continue;
            }
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(String::from))
                .unwrap_or(text);
            if message.contains("storage quota") && self.is_service_account() {
                anyhow::bail!(
                    "Google API error ({status}): {message}\n\nThe folder in [google] shared_folder_id is not in a \
                     Shared Drive. Use a Shared Drive folder, or sign in as a regular Google account with \
                     auth = \"oauth\" (see \"OAuth instead of a service account\" in the Setup Guide)."
                );
            }
            anyhow::bail!("Google API error ({status}): {message}");
        }
        unreachable!("retry loop always returns")
    }

    pub async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.send(true, |http| http.get(url).query(query)).await
    }

    /// A POST that may create something (a file, a row): not repeated after a timeout or
    /// server error, since the first attempt may have gone through.
    pub async fn post(&self, url: &str, query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.send(false, |http| http.post(url).query(query).json(body)).await
    }

    /// A POST that is safe to repeat (a search, or writing fixed cells).
    pub async fn post_idempotent(&self, url: &str, query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.send(true, |http| http.post(url).query(query).json(body)).await
    }

    pub async fn patch(&self, url: &str, query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.send(true, |http| http.patch(url).query(query).json(body)).await
    }

    pub async fn post_raw(
        &self,
        url: &str,
        query: &[(&str, &str)],
        content_type: &str,
        body: Vec<u8>,
    ) -> Result<Value> {
        self.send(false, |http| {
            http.post(url)
                .query(query)
                .header("content-type", content_type)
                .body(body.clone())
        })
        .await
    }
}
