//! Tournament codes. Only a placeholder exists for now.
//!
//! The real version will call Riot's tournament API with the organizer's production key:
//! 1. once per season, `POST /lol/tournament/v5/providers` (region + callback URL, which
//!    should point at the server backend's `/riot/callback`) and
//!    `POST /lol/tournament/v5/tournaments` (provider id + season name), storing both ids;
//! 2. per match, `POST /lol/tournament/v5/codes?tournamentId=…&count=<games>` with
//!    `{ "teamSize": 5, "pickType": "TOURNAMENT_DRAFT", "mapType": "SUMMONERS_RIFT",
//!    "spectatorType": "ALL", "enoughPlayers": false }`, which returns `count` codes.
//!
//! To switch over, implement [`CodeProvider`] for a Riot-backed type and construct it in
//! `commands::run_bot` instead of [`DummyCodeProvider`].

use async_trait::async_trait;

pub struct CodeRequest<'a> {
    /// e.g. "GGS vs CBT"
    pub matchup: &'a str,
    /// How many codes: one per possible game in the series.
    pub count: u32,
    /// e.g. "Fall 2026 Unstoppable — Week 3"
    pub label: &'a str,
}

#[async_trait]
pub trait CodeProvider: Send + Sync {
    async fn generate(&self, request: &CodeRequest<'_>) -> anyhow::Result<Vec<String>>;
}

/// Returns obviously fake codes so the rest of the flow (sheet writing) can be tested.
pub struct DummyCodeProvider;

#[async_trait]
impl CodeProvider for DummyCodeProvider {
    async fn generate(&self, request: &CodeRequest<'_>) -> anyhow::Result<Vec<String>> {
        tracing::debug!("placeholder codes for {} ({})", request.matchup, request.label);
        Ok((1..=request.count)
            .map(|g| format!("PLACEHOLDER-{:08X}-G{g}", rand::random::<u32>()))
            .collect())
    }
}
