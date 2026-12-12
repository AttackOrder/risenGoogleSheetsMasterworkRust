//! Finding season sheets and the bot's bookkeeping stored inside each sheet.
//!
//! Season sheets are found through Drive `appProperties` set when `/newseason` creates
//! them. The schedule format, dates and bracket structure are kept as developer
//! metadata in the sheet itself, so the sheet stays the single source of truth.

use crate::config::Config;
use crate::google::drive::{q_escape, DriveFile, SPREADSHEET_MIME};
use crate::google::GoogleClient;
use crate::schedule::playoffs::PlayoffMeta;
use crate::schedule::Format;
use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const META_KEY: &str = "risenSeason";
pub const PROP_KIND: &str = "risenKind";
pub const PROP_ACTIVE: &str = "risenActive";
pub const PROP_TOURNAMENT: &str = "risenTournament";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupRows {
    pub letter: String,
    /// First match row of this group within each week, counted from the first match row.
    pub offset: usize,
    pub count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeasonMeta {
    pub tournament: String,
    pub season: String,
    pub year: i32,
    #[serde(default)]
    pub format: Option<Format>,
    #[serde(default)]
    pub swiss_rounds: Option<usize>,
    #[serde(default)]
    pub match_dates: Vec<NaiveDate>,
    #[serde(default)]
    pub match_rows: Option<usize>,
    #[serde(default)]
    pub group_rows: Vec<GroupRows>,
    #[serde(default)]
    pub playoff_teams_override: Option<usize>,
    #[serde(default)]
    pub playoff: Option<PlayoffMeta>,
    #[serde(default)]
    pub screenshots_folder_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Season {
    pub spreadsheet_id: String,
    pub title: String,
    pub url: String,
    pub meta: SeasonMeta,
}

impl Season {
    pub async fn save_meta(&self, client: &GoogleClient) -> Result<()> {
        let json = serde_json::to_string(&self.meta)?;
        client.metadata_set(&self.spreadsheet_id, META_KEY, &json).await
    }

    pub fn regular_season_done(&self) -> bool {
        self.meta.playoff.as_ref().is_some_and(|p| !p.seeds.is_empty())
    }
}

pub fn spreadsheet_url(id: &str) -> String {
    format!("https://docs.google.com/spreadsheets/d/{id}/edit")
}

async fn read_meta(client: &GoogleClient, spreadsheet_id: &str) -> Result<SeasonMeta> {
    let (_, json) = client
        .metadata_get(spreadsheet_id, META_KEY)
        .await?
        .context("this sheet has no season data; was it made with /newseason?")?;
    serde_json::from_str(&json).context("reading the season data stored in the sheet")
}

/// Active season sheets in the shared folder, newest first.
pub async fn active_season_files(client: &GoogleClient, cfg: &Config) -> Result<Vec<DriveFile>> {
    let q = format!(
        "'{}' in parents and mimeType = '{SPREADSHEET_MIME}' and trashed = false \
         and appProperties has {{ key='{PROP_KIND}' and value='season' }} \
         and appProperties has {{ key='{PROP_ACTIVE}' and value='true' }}",
        q_escape(&cfg.google.shared_folder_id)
    );
    client.drive_list(&q).await
}

pub async fn load(client: &GoogleClient, file: &DriveFile) -> Result<Season> {
    Ok(Season {
        spreadsheet_id: file.id.clone(),
        title: file.name.clone(),
        url: file.web_view_link.clone().unwrap_or_else(|| spreadsheet_url(&file.id)),
        meta: read_meta(client, &file.id).await?,
    })
}

pub fn tournament_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Whether a season sheet is the one a user meant by `input` in a `tournament` option: the
/// tournament name ("Unstoppable") or the sheet's full title ("Fall 2026 Unstoppable"),
/// ignoring case and spacing.
pub fn matches_tournament(file: &DriveFile, input: &str) -> bool {
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let wanted = squash(input);
    file.app_properties.get(PROP_TOURNAMENT).is_some_and(|t| squash(t) == wanted) || squash(&file.name) == wanted
}

/// Picks the active season for `tournament`, or the only active one if not given.
pub async fn resolve(client: &GoogleClient, cfg: &Config, tournament: Option<&str>) -> Result<Season> {
    let files = active_season_files(client, cfg).await?;
    load(client, pick(&files, tournament)?).await
}

/// The active season a `tournament` option means. `files` are newest first, so if a failed
/// /newseason left two seasons of a tournament active, the newer one is picked.
pub fn pick<'a>(files: &'a [DriveFile], tournament: Option<&str>) -> Result<&'a DriveFile> {
    Ok(match tournament {
        Some(t) => files
            .iter()
            .find(|f| matches_tournament(f, t))
            .with_context(|| format!("no active season for tournament `{t}`. {}", list_active(files)))?,
        None => match files {
            [] => bail!("there is no active season. An admin can start one with /newseason."),
            [only] => only,
            _ => bail!("more than one tournament is running; add the `tournament` option. {}", list_active(files)),
        },
    })
}

pub fn list_active(files: &[DriveFile]) -> String {
    if files.is_empty() {
        return "No seasons are active.".into();
    }
    let names: Vec<String> = files
        .iter()
        .map(|f| match f.app_properties.get(PROP_TOURNAMENT) {
            Some(t) => format!("{} (tournament: `{t}`)", f.name),
            None => f.name.clone(),
        })
        .collect();
    format!("Active: {}", names.join(", "))
}

/// Drive properties for a new season sheet.
pub fn season_properties(tournament: &str, active: bool) -> HashMap<String, String> {
    HashMap::from([
        (PROP_KIND.to_string(), "season".to_string()),
        (PROP_ACTIVE.to_string(), active.to_string()),
        (PROP_TOURNAMENT.to_string(), tournament_key(tournament)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tournament_option_accepts_name_or_title() {
        let file = DriveFile {
            id: "x".into(),
            name: "Winter 2027 UnstoppableBUTCOOLER".into(),
            web_view_link: None,
            app_properties: season_properties("UnstoppableBUTCOOLER", true),
        };
        assert!(matches_tournament(&file, "UnstoppableBUTCOOLER"));
        assert!(matches_tournament(&file, " unstoppablebutcooler "));
        assert!(matches_tournament(&file, "Winter 2027 UnstoppableBUTCOOLER"));
        assert!(matches_tournament(&file, "winter  2027 unstoppablebutcooler"));
        assert!(!matches_tournament(&file, "Unstoppable"));
        assert!(!matches_tournament(&file, "Winter 2027"));
        assert!(list_active(&[file]).contains("(tournament: `unstoppablebutcooler`)"));
    }
}
