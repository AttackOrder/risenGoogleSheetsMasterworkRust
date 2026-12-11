//! The request and response types of the autovetter, used over HTTP between the
//! Discord bot and the server backend.

use crate::riot_id::RiotId;
use serde::{Deserialize, Serialize};

/// One player to vet. Send either `accounts` (already parsed) or `input`
/// (raw text: op.gg links or Riot IDs), which the backend parses itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerToVet {
    /// Where the player goes, e.g. "Top" or "Sub 2". Informational only.
    #[serde(default)]
    pub slot: String,
    /// All of the player's accounts; alts grouped together. The first is their main.
    #[serde(default)]
    pub accounts: Vec<RiotId>,
    /// Raw input to parse when `accounts` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VetRequest {
    pub players: Vec<PlayerToVet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerVerdict {
    pub slot: String,
    pub accounts: Vec<RiotId>,
    pub approved: bool,
    /// Why the player was approved or denied; shown to admins and captains.
    pub reason: String,
    /// Highest rank found, e.g. "E4 83LP". Written to the GC Tracker for growth-clause players.
    #[serde(default)]
    pub peak_rank: Option<String>,
    /// The player is eligible only under the growth clause.
    #[serde(default)]
    pub growth_clause: bool,
    /// Any other labels the vetter wants to attach.
    #[serde(default)]
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VetResponse {
    /// True only when every player was approved.
    pub approved: bool,
    pub players: Vec<PlayerVerdict>,
}
