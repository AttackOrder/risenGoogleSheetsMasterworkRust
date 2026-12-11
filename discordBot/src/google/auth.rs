//! Service-account OAuth: signs a JWT with the account's private key and trades it
//! for an access token, cached until shortly before it expires.

use anyhow::{Context, Result};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

const SCOPES: &str = "https://www.googleapis.com/auth/spreadsheets https://www.googleapis.com/auth/drive";

#[derive(Deserialize)]
struct ServiceAccountKey {
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".into()
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: u64,
    exp: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

pub struct ServiceAccountAuth {
    key: ServiceAccountKey,
    encoding_key: EncodingKey,
    http: reqwest::Client,
    cache: Mutex<Option<(String, Instant)>>,
}

impl ServiceAccountAuth {
    pub fn from_file(path: &str, http: reqwest::Client) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading service account key {path}"))?;
        let key: ServiceAccountKey = serde_json::from_str(&text).context("parsing service account key JSON")?;
        let encoding_key =
            EncodingKey::from_rsa_pem(key.private_key.as_bytes()).context("service account private key")?;
        Ok(Self {
            key,
            encoding_key,
            http,
            cache: Mutex::new(None),
        })
    }

    pub fn client_email(&self) -> &str {
        &self.key.client_email
    }

    pub async fn token(&self) -> Result<String> {
        let mut cache = self.cache.lock().await;
        if let Some((token, expires)) = cache.as_ref() {
            if Instant::now() + Duration::from_secs(60) < *expires {
                return Ok(token.clone());
            }
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let claims = Claims {
            iss: &self.key.client_email,
            scope: SCOPES,
            aud: &self.key.token_uri,
            iat: now,
            exp: now + 3600,
        };
        let jwt = encode(&Header::new(Algorithm::RS256), &claims, &self.encoding_key)?;
        let resp = self
            .http
            .post(&self.key.token_uri)
            .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &jwt)])
            .send()
            .await
            .context("requesting Google access token")?;
        let status = resp.status();
        let body = resp.text().await?;
        anyhow::ensure!(status.is_success(), "Google token request failed ({status}): {body}");
        let token: TokenResponse = serde_json::from_str(&body).context("parsing Google token response")?;
        *cache = Some((
            token.access_token.clone(),
            Instant::now() + Duration::from_secs(token.expires_in),
        ));
        Ok(token.access_token)
    }
}
