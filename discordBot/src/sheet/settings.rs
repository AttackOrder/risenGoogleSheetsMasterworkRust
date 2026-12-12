//! The hidden "Bot Settings" tab: per-season settings the bot reads, kept in the sheet so an
//! admin can see and change them (unhide the tab, or use `/setrankcap`).
//!
//! ```text
//! Setting   | Value      | Notes
//! Rank cap  | Emerald 1  | Highest solo queue rank allowed when vetting. …
//! ```
//! Rows are found by the label in column A, so the order doesn't matter.

use crate::google::sheets::a1_range;
use crate::google::GoogleClient;
use anyhow::{Context, Result};
use risen_shared::rank::{RankCap, Tier};
use serde_json::json;
use std::fmt;

pub const SETTINGS_TAB: &str = "Bot Settings";
const RANK_CAP_LABEL: &str = "Rank cap";
const RANK_CAP_NOTE: &str = "Highest solo queue rank (2026 peak or current) allowed when vetting players for \
     this season. Write a rank such as Emerald 1 or Master 399 LP, GM cutoff (uses gm_cutoff_lp from \
     the bot's config), or none. Change it here or with /setrankcap.";

/// A season's rank cap setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapSetting {
    NoCap,
    Rank(RankCap),
    /// Below the Grandmaster cutoff, whose LP is in the bot's config.
    GmCutoff,
}

impl CapSetting {
    /// `"Emerald 1"`, `"Master 399 LP"`, `"GM cutoff"` or `"none"` (case-insensitive).
    pub fn parse(s: &str) -> Option<Self> {
        let squashed = s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        match squashed.as_str() {
            "none" | "no cap" => Some(Self::NoCap),
            "gm cutoff" | "grandmaster cutoff" => Some(Self::GmCutoff),
            _ => RankCap::parse(s).map(Self::Rank),
        }
    }

    /// The cap to vet with, given the configured Grandmaster cutoff (Master LP).
    /// `Err` explains why there is no cap.
    pub fn resolve(self, gm_cutoff_lp: Option<u32>) -> Result<RankCap, String> {
        match self {
            Self::Rank(cap) => Ok(cap),
            Self::NoCap => Err("no rank cap: this season's rank cap is set to `none`".into()),
            Self::GmCutoff => match gm_cutoff_lp {
                Some(lp) => Ok(RankCap { tier: Tier::Master, division: 0, lp: Some(lp.saturating_sub(1)) }),
                None => Err("this season uses the GM cutoff, but `gm_cutoff_lp` isn't set in the bot's config.toml"
                    .into()),
            },
        }
    }
}

impl fmt::Display for CapSetting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCap => f.write_str("none"),
            Self::Rank(cap) => write!(f, "{cap}"),
            Self::GmCutoff => f.write_str("GM cutoff"),
        }
    }
}

/// What the sheet holds for the rank cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredCap {
    /// No Bot Settings tab, or no "Rank cap" row (sheets made before this existed).
    Missing,
    Set(CapSetting),
    /// Text that isn't a cap; the raw text is kept for the error message.
    Invalid(String),
}

fn find_cap(rows: &[Vec<String>]) -> StoredCap {
    let Some(row) = rows.iter().find(|r| r.first().is_some_and(|l| l.trim().eq_ignore_ascii_case(RANK_CAP_LABEL)))
    else {
        return StoredCap::Missing;
    };
    let value = row.get(1).map(|v| v.trim()).unwrap_or_default();
    if value.is_empty() {
        return StoredCap::Missing;
    }
    match CapSetting::parse(value) {
        Some(cap) => StoredCap::Set(cap),
        None => StoredCap::Invalid(value.to_string()),
    }
}

/// Reads the season's rank cap from the hidden tab.
pub async fn read_rank_cap(client: &GoogleClient, spreadsheet_id: &str) -> Result<StoredCap> {
    if !client.tab_titles(spreadsheet_id).await?.iter().any(|t| t == SETTINGS_TAB) {
        return Ok(StoredCap::Missing);
    }
    let rows = client
        .values_get(spreadsheet_id, &a1_range(SETTINGS_TAB, 0, 0, 49, 1))
        .await
        .context("reading the Bot Settings tab")?;
    Ok(find_cap(&rows))
}

/// Writes the rank cap, creating the hidden tab if the sheet doesn't have it.
/// Returns the previous value.
/// `None` empties the value, so vetting refuses until a cap is set.
pub async fn write_rank_cap(client: &GoogleClient, spreadsheet_id: &str, cap: Option<CapSetting>) -> Result<StoredCap> {
    let titles = client.tab_titles(spreadsheet_id).await?;
    let (previous, row) = if titles.iter().any(|t| t == SETTINGS_TAB) {
        let rows = client.values_get(spreadsheet_id, &a1_range(SETTINGS_TAB, 0, 0, 49, 1)).await?;
        let at = rows
            .iter()
            .position(|r| r.first().is_some_and(|l| l.trim().eq_ignore_ascii_case(RANK_CAP_LABEL)))
            .unwrap_or_else(|| rows.len().max(1));
        (find_cap(&rows), at)
    } else {
        client
            .batch_update(
                spreadsheet_id,
                vec![json!({ "addSheet": { "properties": {
                    "title": SETTINGS_TAB,
                    "hidden": true,
                    "gridProperties": { "rowCount": 20, "columnCount": 3 }
                }}})],
            )
            .await
            .context("adding the hidden Bot Settings tab")?;
        (StoredCap::Missing, 1)
    };
    client
        .values_write(
            spreadsheet_id,
            vec![
                (a1_range(SETTINGS_TAB, 0, 0, 0, 2), vec![vec![json!("Setting"), json!("Value"), json!("Notes")]]),
                (
                    a1_range(SETTINGS_TAB, row, 0, row, 2),
                    vec![vec![json!(RANK_CAP_LABEL), json!(cap.map(|c| c.to_string()).unwrap_or_default()), json!(RANK_CAP_NOTE)]],
                ),
            ],
            false,
        )
        .await?;
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[&[&str]]) -> Vec<Vec<String>> {
        r.iter().map(|row| row.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn parses_settings() {
        assert_eq!(CapSetting::parse(" None ").unwrap(), CapSetting::NoCap);
        assert_eq!(CapSetting::parse("gm  cutoff").unwrap(), CapSetting::GmCutoff);
        assert_eq!(CapSetting::parse("Master 399 LP").unwrap().to_string(), "Master 399 LP");
        assert_eq!(CapSetting::parse("emerald 1").unwrap().to_string(), "Emerald 1");
        assert!(CapSetting::parse("Emerld").is_none());
        assert_eq!(CapSetting::GmCutoff.resolve(Some(500)).unwrap().to_string(), "Master 499 LP");
        assert!(CapSetting::GmCutoff.resolve(None).unwrap_err().contains("gm_cutoff_lp"));
        assert!(CapSetting::NoCap.resolve(Some(500)).is_err());
    }

    #[test]
    fn finds_the_cap_row() {
        assert_eq!(find_cap(&[]), StoredCap::Missing);
        assert_eq!(find_cap(&rows(&[&["Setting", "Value"], &["Rank cap"]])), StoredCap::Missing);
        assert_eq!(
            find_cap(&rows(&[&["Setting", "Value"], &["Other", "x"], &[" rank CAP ", "Diamond 1", "note"]])),
            StoredCap::Set(CapSetting::parse("Diamond 1").unwrap())
        );
        assert_eq!(find_cap(&rows(&[&["Rank cap", "Plat"]])), StoredCap::Invalid("Plat".into()));
    }
}
