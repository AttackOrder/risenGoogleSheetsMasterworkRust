//! Bot configuration: `config.toml` (path in `RISEN_CONFIG`, default `config.toml`)
//! plus secrets from environment variables (`DISCORD_TOKEN`, `VET_API_KEY`).

use crate::sheet::settings::CapSetting;
use anyhow::{Context, Result};
use chrono::{NaiveDate, NaiveTime};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub discord: DiscordConfig,
    pub google: GoogleConfig,
    pub backend: BackendConfig,
    #[serde(default)]
    pub league: LeagueConfig,
    #[serde(default)]
    pub schedule: ScheduleConfig,
    #[serde(default)]
    pub vetting: VettingConfig,
}

/// Eligibility rules sent to the autovetter.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct VettingConfig {
    /// The split players are vetted for. Peak rank counts from `split_year-2` and `split_year-1`
    /// (e.g. 2025 and 2026); games count in `split_year-2 + split_year-1`.
    pub split_year: u16,
    /// Solo queue games needed in two seasons combined.
    pub min_total_games: u32,
    /// Solo queue games needed in one of those seasons.
    pub min_season_games: u32,
    /// Default rank cap per tournament name (case-insensitive), e.g. `Unstoppable = "Emerald 1"`,
    /// written to a new season's hidden Bot Settings tab by `/newseason`. Vetting reads the
    /// sheet, so this only matters when a season is created.
    pub rank_caps: std::collections::BTreeMap<String, String>,
    /// Master LP of the current Grandmaster cutoff, for caps set to `"GM cutoff"`: players
    /// must be below it.
    pub gm_cutoff_lp: Option<u32>,
}

impl Default for VettingConfig {
    fn default() -> Self {
        Self {
            split_year: 2027,
            min_total_games: 200,
            min_season_games: 150,
            rank_caps: [
                ("Rampage", "Platinum 1"),
                ("Unstoppable", "Emerald 1"),
                ("Dominate", "Diamond 1"),
                ("Divine", "Master 399 LP"),
                ("Mythical", "GM cutoff"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            gm_cutoff_lp: None,
        }
    }
}

impl VettingConfig {
    /// The default rank cap `/newseason` writes to a new sheet for `tournament`, if listed.
    /// Vetting itself reads the cap from the sheet, not from here.
    pub fn default_cap_for(&self, tournament: &str) -> Option<CapSetting> {
        self.rank_caps
            .iter()
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(tournament.trim()))
            .and_then(|(_, v)| CapSetting::parse(v))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscordConfig {
    /// The one Discord server the bot serves; slash commands are registered there.
    pub guild_id: u64,
    /// Members with this role can use admin commands.
    pub admin_role_id: u64,
    /// Every roster change and match report is posted here.
    pub log_channel_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoogleAuthMode {
    /// A service account; files must live in a Shared Drive.
    #[default]
    ServiceAccount,
    /// A real Google account signed in with `risen-bot google-login`; files can live in its My Drive.
    Oauth,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoogleConfig {
    /// How the bot signs in to Google.
    #[serde(default)]
    pub auth: GoogleAuthMode,
    /// `service_account` mode: path to the service account's JSON key file.
    #[serde(default = "default_service_account_key_path")]
    pub service_account_key_path: String,
    /// `oauth` mode: the OAuth client JSON downloaded from Google Cloud.
    #[serde(default = "default_oauth_client_path")]
    pub oauth_client_path: String,
    /// `oauth` mode: where `risen-bot google-login` saves the sign-in.
    #[serde(default = "default_oauth_token_path")]
    pub oauth_token_path: String,
    /// Folder that holds season sheets and screenshot folders: in a Shared Drive for
    /// `service_account`, or any folder the signed-in account can edit for `oauth`.
    pub shared_folder_id: String,
    /// The blank template sheet made by `risen-bot setup-template`.
    #[serde(default)]
    pub template_spreadsheet_id: String,
}

fn default_service_account_key_path() -> String {
    "secrets/service-account.json".into()
}

fn default_oauth_client_path() -> String {
    "secrets/oauth-client.json".into()
}

fn default_oauth_token_path() -> String {
    "secrets/oauth-token.json".into()
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackendConfig {
    /// Base URL of the server backend, e.g. `http://backend:8080`.
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LeagueConfig {
    /// op.gg region accepted, e.g. `na`.
    pub region: String,
    /// IANA time zone for match times, e.g. `America/New_York`.
    pub timezone: String,
    /// Match start time in `timezone`, `HH:MM`.
    pub match_time: String,
    /// Sheet title; `{season}`, `{year}` and `{tournament}` are filled in.
    pub title_pattern: String,
    /// During playoffs, rosters lock this many hours before a team's match.
    pub roster_lock_hours: i64,
    /// Games in a regular-season series (best of N).
    pub regular_best_of: u32,
    /// Games in a playoff series (best of N).
    pub playoff_best_of: u32,
}

impl Default for LeagueConfig {
    fn default() -> Self {
        Self {
            region: "na".into(),
            timezone: "America/New_York".into(),
            match_time: "20:00".into(),
            title_pattern: "{season} {year} {tournament}".into(),
            roster_lock_hours: 48,
            regular_best_of: 3,
            playoff_best_of: 5,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    /// Built-in holidays to ignore, by name (see `schedule::calendar::BUILTIN_HOLIDAYS`).
    pub disabled_holidays: Vec<String>,
    /// Extra dates with no matches, e.g. Worlds finals weekend.
    pub blackouts: Vec<BlackoutConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlackoutConfig {
    pub name: String,
    pub start: NaiveDate,
    /// Inclusive; defaults to `start`.
    pub end: Option<NaiveDate>,
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = std::env::var("RISEN_CONFIG").unwrap_or_else(|_| "config.toml".into());
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading config file {path}"))?;
        let cfg: Config = toml::from_str(&text).with_context(|| format!("parsing config file {path}"))?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        for name in &self.schedule.disabled_holidays {
            let known = crate::schedule::calendar::BUILTIN_HOLIDAYS.iter().any(|h| h.eq_ignore_ascii_case(name));
            anyhow::ensure!(
                known,
                "unknown holiday `{name}` in disabled_holidays; known: {}",
                crate::schedule::calendar::BUILTIN_HOLIDAYS.join(", ")
            );
        }
        self.timezone()?;
        self.match_time()?;
        for (name, value) in &self.vetting.rank_caps {
            anyhow::ensure!(
                CapSetting::parse(value).is_some(),
                "rank cap `{value}` for `{name}` must be a rank such as \"Emerald 1\" or \"Master 399 LP\", or \"GM cutoff\""
            );
        }
        anyhow::ensure!(
            (2001..=2100).contains(&self.vetting.split_year),
            "vetting.split_year must be a year such as 2027"
        );
        anyhow::ensure!(
            self.league.regular_best_of % 2 == 1 && self.league.playoff_best_of % 2 == 1,
            "best_of values must be odd"
        );
        Ok(())
    }

    pub fn timezone(&self) -> Result<chrono_tz::Tz> {
        self.league
            .timezone
            .parse()
            .map_err(|_| anyhow::anyhow!("unknown timezone `{}`", self.league.timezone))
    }

    pub fn match_time(&self) -> Result<NaiveTime> {
        NaiveTime::parse_from_str(&self.league.match_time, "%H:%M")
            .with_context(|| format!("match_time `{}` must be HH:MM", self.league.match_time))
    }

    pub fn season_title(&self, season: &str, year: i32, tournament: &str) -> String {
        self.league
            .title_pattern
            .replace("{season}", season)
            .replace("{year}", &year.to_string())
            .replace("{tournament}", tournament)
    }
}

pub fn discord_token() -> Result<String> {
    std::env::var("DISCORD_TOKEN").context("DISCORD_TOKEN environment variable is not set")
}

pub fn vet_api_key() -> Option<String> {
    std::env::var("VET_API_KEY").ok().filter(|k| !k.is_empty())
}

#[cfg(test)]
mod vetting_tests {
    use super::*;

    #[test]
    fn default_rank_caps() {
        let v = VettingConfig::default();
        assert_eq!(v.default_cap_for(" unstoppable ").unwrap().to_string(), "Emerald 1");
        assert_eq!(v.default_cap_for("Mythical"), Some(CapSetting::GmCutoff));
        assert_eq!(v.default_cap_for("Winter Cup"), None);
    }
}
