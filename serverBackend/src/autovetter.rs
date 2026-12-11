//! The autovetter decides whether each player is eligible.
//!
//! Only a stub exists for now: [`StubAutovetter`] approves everyone. To add the real
//! checks (Riot API rank history, op.gg scraping, ban lists…), write a new type that
//! implements [`Autovetter`] and construct it in `main.rs` instead of the stub.

use async_trait::async_trait;
use risen_shared::vetting::{PlayerToVet, PlayerVerdict, VetResponse};

#[async_trait]
pub trait Autovetter: Send + Sync {
    /// Vets one player. `player.accounts` is always filled in (never empty) by the time
    /// this is called.
    async fn vet_player(&self, player: &PlayerToVet) -> anyhow::Result<PlayerVerdict>;

    /// Vets a whole roster. The roster is approved only if every player is.
    async fn vet_roster(&self, players: &[PlayerToVet]) -> anyhow::Result<VetResponse> {
        let mut verdicts = Vec::with_capacity(players.len());
        for player in players {
            verdicts.push(self.vet_player(player).await?);
        }
        Ok(VetResponse {
            approved: verdicts.iter().all(|v| v.approved),
            players: verdicts,
        })
    }
}

/// Placeholder that approves every player without checking anything.
pub struct StubAutovetter;

#[async_trait]
impl Autovetter for StubAutovetter {
    async fn vet_player(&self, player: &PlayerToVet) -> anyhow::Result<PlayerVerdict> {
        Ok(PlayerVerdict {
            slot: player.slot.clone(),
            accounts: player.accounts.clone(),
            approved: true,
            reason: "Approved (stub autovetter: no eligibility checks are run yet)".into(),
            peak_rank: None,
            growth_clause: false,
            flags: Vec::new(),
        })
    }
}
