//! Calls the server backend's `/vet` endpoint.

use anyhow::{Context, Result};
use risen_shared::vetting::{PlayerToVet, VetRequest, VetResponse, VetRules};
use risen_shared::RiotId;
use std::time::Duration;

#[derive(Clone)]
pub struct VetterClient {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl VetterClient {
    pub fn new(base_url: &str, api_key: Option<String>) -> Result<Self> {
        Ok(Self {
            // A full roster can take several minutes on op.gg; Discord allows 15.
            http: reqwest::Client::builder().timeout(Duration::from_secs(14 * 60)).build()?,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
        })
    }

    /// Vets players given as (slot label, accounts).
    pub async fn vet(&self, players: Vec<(String, Vec<RiotId>)>, rules: VetRules) -> Result<VetResponse> {
        let body = VetRequest {
            players: players
                .into_iter()
                .map(|(slot, accounts)| PlayerToVet { slot, accounts, input: None })
                .collect(),
            rules: Some(rules),
        };
        let mut req = self.http.post(format!("{}/vet", self.base_url)).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().await.context("could not reach the autovetter (server backend)")?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        anyhow::ensure!(status.is_success(), "the autovetter returned {status}: {text}");
        serde_json::from_str(&text).context("reading the autovetter's answer")
    }
}
