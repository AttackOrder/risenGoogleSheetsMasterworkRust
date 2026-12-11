//! Google sign-in. Two modes, picked by `[google] auth` in the config:
//!
//! - `service_account`: signs a JWT with the service account's private key. Files the bot
//!   creates are owned by the service account, which has no storage, so they must go in a
//!   Shared Drive.
//! - `oauth`: uses a refresh token for a real Google account, saved once by
//!   `risen-bot google-login`. Files are owned by that account and can live in its My Drive.
//!
//! Either way the access token is cached until shortly before it expires.

use anyhow::{Context, Result};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

pub const SCOPES: &str = "https://www.googleapis.com/auth/spreadsheets https://www.googleapis.com/auth/drive";
const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";

#[derive(Deserialize)]
struct ServiceAccountKey {
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
}

fn default_token_uri() -> String {
    DEFAULT_TOKEN_URI.into()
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

/// The OAuth client file downloaded from Google Cloud ("Desktop app" client).
#[derive(Debug, Clone, Deserialize)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: String,
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
}

impl OAuthClient {
    /// Reads the downloaded client JSON, which wraps the fields in `installed` (Desktop app)
    /// or `web`; a flat object is accepted too.
    pub fn from_file(path: &str) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading OAuth client file {path}"))?;
        let v: serde_json::Value = serde_json::from_str(&text).context("parsing OAuth client JSON")?;
        let inner = v.get("installed").or_else(|| v.get("web")).unwrap_or(&v).clone();
        serde_json::from_value(inner).context("OAuth client JSON has no client_id / client_secret")
    }
}

/// What `risen-bot google-login` saves.
#[derive(Debug, Serialize, Deserialize)]
pub struct OAuthToken {
    pub refresh_token: String,
    /// The Google account that signed in, for display.
    #[serde(default)]
    pub account: String,
}

enum Credentials {
    ServiceAccount { key: ServiceAccountKey, encoding_key: EncodingKey },
    OAuth { client: OAuthClient, token: OAuthToken },
}

pub struct GoogleAuth {
    creds: Credentials,
    http: reqwest::Client,
    cache: Mutex<Option<(String, Instant)>>,
}

impl GoogleAuth {
    pub fn service_account(path: &str, http: reqwest::Client) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading service account key {path}"))?;
        let key: ServiceAccountKey = serde_json::from_str(&text).context("parsing service account key JSON")?;
        let encoding_key =
            EncodingKey::from_rsa_pem(key.private_key.as_bytes()).context("service account private key")?;
        Ok(Self::with(Credentials::ServiceAccount { key, encoding_key }, http))
    }

    pub fn oauth(client_path: &str, token_path: &str, http: reqwest::Client) -> Result<Self> {
        let client = OAuthClient::from_file(client_path)?;
        let text = std::fs::read_to_string(token_path).with_context(|| {
            format!("reading OAuth token {token_path}; run `risen-bot google-login` first")
        })?;
        let token: OAuthToken = serde_json::from_str(&text).context("parsing OAuth token JSON")?;
        Ok(Self::with(Credentials::OAuth { client, token }, http))
    }

    fn with(creds: Credentials, http: reqwest::Client) -> Self {
        Self { creds, http, cache: Mutex::new(None) }
    }

    /// Who the bot acts as, for log lines.
    pub fn identity(&self) -> String {
        match &self.creds {
            Credentials::ServiceAccount { key, .. } => format!("service account {}", key.client_email),
            Credentials::OAuth { token, .. } if !token.account.is_empty() => {
                format!("Google account {}", token.account)
            }
            Credentials::OAuth { .. } => "Google account (OAuth)".into(),
        }
    }

    pub fn is_service_account(&self) -> bool {
        matches!(self.creds, Credentials::ServiceAccount { .. })
    }

    pub async fn token(&self) -> Result<String> {
        let mut cache = self.cache.lock().await;
        if let Some((token, expires)) = cache.as_ref() {
            if Instant::now() + Duration::from_secs(60) < *expires {
                return Ok(token.clone());
            }
        }
        let token = match &self.creds {
            Credentials::ServiceAccount { key, encoding_key } => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
                let claims = Claims { iss: &key.client_email, scope: SCOPES, aud: &key.token_uri, iat: now, exp: now + 3600 };
                let jwt = encode(&Header::new(Algorithm::RS256), &claims, encoding_key)?;
                let form = [("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", jwt.as_str())];
                request_token(&self.http, &key.token_uri, &form).await?
            }
            Credentials::OAuth { client, token } => {
                let form = [
                    ("grant_type", "refresh_token"),
                    ("refresh_token", token.refresh_token.as_str()),
                    ("client_id", client.client_id.as_str()),
                    ("client_secret", client.client_secret.as_str()),
                ];
                request_token(&self.http, &client.token_uri, &form).await.context(
                    "refreshing the OAuth sign-in failed; if it says invalid_grant, the sign-in expired or was \
                     revoked: run `risen-bot google-login` again (and publish the OAuth app so it lasts)",
                )?
            }
        };
        *cache = Some((token.access_token.clone(), Instant::now() + Duration::from_secs(token.expires_in)));
        Ok(token.access_token)
    }
}

async fn request_token(http: &reqwest::Client, uri: &str, form: &[(&str, &str)]) -> Result<TokenResponse> {
    let resp = http.post(uri).form(form).send().await.context("requesting Google access token")?;
    let status = resp.status();
    let body = resp.text().await?;
    anyhow::ensure!(status.is_success(), "Google token request failed ({status}): {body}");
    serde_json::from_str(&body).context("parsing Google token response")
}
