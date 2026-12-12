//! The request and response types of the autovetter, used over HTTP between the
//! Discord bot and the server backend.

use crate::rank::RankCap;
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

/// The eligibility rules to apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VetRules {
    /// Highest rank allowed (checked against the peaks in `peak_seasons` and the current
    /// rank). `None`: no rank cap.
    #[serde(default)]
    pub rank_cap: Option<RankCap>,
    /// The seasons whose peak ranks count, e.g. `[2025, 2026]`.
    pub peak_seasons: Vec<u16>,
    /// Pairs of seasons whose solo queue games count together, e.g. `[[2025, 2026]]`.
    /// The player is eligible if any pair meets both game minimums.
    pub game_windows: Vec<[u16; 2]>,
    /// Games needed in a pair of seasons combined.
    pub min_total_games: u32,
    /// Games needed in at least one season of the pair.
    pub min_season_games: u32,
    /// Growth-clause re-check of already approved players: only the rank is checked, and a
    /// player now over the cap is approved with `growth_clause` set instead of denied.
    #[serde(default)]
    pub recheck: bool,
}

impl VetRules {
    /// The standard rules for a split in `year`: peak ranks from `year - 2` and `year - 1`,
    /// games in `(year - 2) + (year - 1)` (200 combined with 150 in one season), no cap.
    pub fn for_split(year: u16) -> Self {
        Self {
            rank_cap: None,
            peak_seasons: vec![year - 2, year - 1],
            game_windows: vec![[year - 2, year - 1]],
            min_total_games: 200,
            min_season_games: 150,
            recheck: false,
        }
    }

    /// Every season whose game count is needed.
    pub fn seasons(&self) -> Vec<u16> {
        let mut s: Vec<u16> = self.game_windows.iter().flatten().copied().collect();
        s.sort_unstable();
        s.dedup();
        s
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VetRequest {
    pub players: Vec<PlayerToVet>,
    /// Rules to apply; the backend's defaults when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<VetRules>,
}

/// The outcome for a player or a roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VetStatus {
    Approved,
    Denied,
    /// The vetter couldn't decide (e.g. op.gg couldn't be read); an admin must look.
    ManualReview,
}

impl VetStatus {
    /// A roster's status: denied if anyone is, else manual review if anyone needs it.
    pub fn combine(statuses: impl IntoIterator<Item = VetStatus>) -> VetStatus {
        let mut out = VetStatus::Approved;
        for s in statuses {
            match s {
                VetStatus::Denied => return VetStatus::Denied,
                VetStatus::ManualReview => out = VetStatus::ManualReview,
                VetStatus::Approved => {}
            }
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerVerdict {
    pub slot: String,
    pub accounts: Vec<RiotId>,
    pub status: VetStatus,
    /// Why; shown to admins and captains.
    pub reason: String,
    /// Highest rank that counted, e.g. "Emerald 2 40 LP". Written to the GC Tracker.
    #[serde(default)]
    pub peak_rank: Option<String>,
    /// The player is now over the cap but stays under the growth clause (re-checks only).
    #[serde(default)]
    pub growth_clause: bool,
    /// Extra remarks for admins, e.g. an alt with more games than the highest account.
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VetResponse {
    /// Approved only when every player is; see [`VetStatus::combine`].
    pub status: VetStatus,
    pub players: Vec<PlayerVerdict>,
}
