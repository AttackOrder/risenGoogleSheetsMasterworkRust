//! A small Google API client (Drive v3 and Sheets v4) authenticated as a service account.

pub mod auth;
pub mod drive;
pub mod sheets;

use anyhow::{Context, Result};
use auth::ServiceAccountAuth;
use reqwest::{RequestBuilder, StatusCode};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub struct GoogleClient {
    http: reqwest::Client,
    auth: Arc<ServiceAccountAuth>,
}

impl GoogleClient {
    pub fn new(service_account_key_path: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .context("building HTTP client")?;
        let auth = ServiceAccountAuth::from_file(service_account_key_path, http.clone())?;
        Ok(Self {
            http,
            auth: Arc::new(auth),
        })
    }

    pub fn service_account_email(&self) -> &str {
        self.auth.client_email()
    }

    /// Sends a request built by `build`, retrying rate limits and server errors.
    async fn send(&self, build: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<Value> {
        let mut delay = Duration::from_millis(800);
        for attempt in 1..=5 {
            let token = self.auth.token().await?;
            let resp = build(&self.http).bearer_auth(token).send().await;
            let resp = match resp {
                Ok(r) => r,
                Err(e) if attempt < 5 && (e.is_timeout() || e.is_connect()) => {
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
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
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
            anyhow::bail!("Google API error ({status}): {message}");
        }
        unreachable!("retry loop always returns")
    }

    pub async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.send(|http| http.get(url).query(query)).await
    }

    pub async fn post(&self, url: &str, query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.send(|http| http.post(url).query(query).json(body)).await
    }

    pub async fn patch(&self, url: &str, query: &[(&str, &str)], body: &Value) -> Result<Value> {
        self.send(|http| http.patch(url).query(query).json(body)).await
    }

    pub async fn post_raw(
        &self,
        url: &str,
        query: &[(&str, &str)],
        content_type: &str,
        body: Vec<u8>,
    ) -> Result<Value> {
        self.send(|http| {
            http.post(url)
                .query(query)
                .header("content-type", content_type)
                .body(body.clone())
        })
        .await
    }
}
