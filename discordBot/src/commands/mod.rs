//! Discord side: framework setup, shared state and helpers.

mod admin;
mod captain;

use crate::config::{self, Config};
use crate::google::drive::DriveFile;
use crate::google::GoogleClient;
use crate::riot_codes::{CodeProvider, DummyCodeProvider};
use crate::schedule::calendar::Calendar;
use crate::season::{self, Season};
use crate::sheet::teams::{TeamRow, TeamsTab};
use crate::vetter_client::VetterClient;
use anyhow::{bail, Result};
use chrono::{NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use poise::serenity_prelude as serenity;
use crate::sheet::settings::{self, StoredCap};
use risen_shared::vetting::{VetResponse, VetRules, VetStatus};
use risen_shared::RiotId;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Error = anyhow::Error;
pub type Context<'a> = poise::Context<'a, Data, Error>;

/// How long a non-admin waits between commands (any command, not each one separately).
const USER_COOLDOWN: Duration = Duration::from_secs(5);

pub struct Data {
    pub cfg: Config,
    pub google: GoogleClient,
    pub vetter: VetterClient,
    pub codes: Arc<dyn CodeProvider>,
    pub calendar: Calendar,
    pub tz: Tz,
    pub match_time: NaiveTime,
    locks: SheetLocks,
    cooldowns: Cooldowns,
}

/// One async mutex per spreadsheet, so edits to one sheet never interleave while different
/// seasons' sheets are edited independently.
#[derive(Default)]
pub struct SheetLocks(std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl SheetLocks {
    pub async fn lock(&self, spreadsheet_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let m = self.0.lock().expect("lock map poisoned").entry(spreadsheet_id.to_string()).or_default().clone();
        m.lock_owned().await
    }
}

/// When each user's last allowed command started.
#[derive(Default)]
struct Cooldowns(std::sync::Mutex<HashMap<serenity::UserId, Instant>>);

impl Cooldowns {
    /// Starts `user`'s cooldown, or returns how long is left of the one running. A refused
    /// attempt doesn't extend it.
    fn start(&self, user: serenity::UserId, now: Instant) -> std::result::Result<(), Duration> {
        let mut last = self.0.lock().expect("cooldown map poisoned");
        last.retain(|_, at| now.duration_since(*at) < USER_COOLDOWN);
        if let Some(at) = last.get(&user) {
            return Err(USER_COOLDOWN - now.duration_since(*at));
        }
        last.insert(user, now);
        Ok(())
    }
}

impl Data {
    pub fn new(cfg: Config, google: GoogleClient) -> Result<Self> {
        Ok(Self {
            vetter: VetterClient::new(&cfg.backend.url, config::vet_api_key())?,
            codes: Arc::new(DummyCodeProvider),
            calendar: Calendar::from_config(&cfg.schedule),
            tz: cfg.timezone()?,
            match_time: cfg.match_time()?,
            locks: Default::default(),
            cooldowns: Default::default(),
            google,
            cfg,
        })
    }

    /// Serialises edits to one spreadsheet so two commands never interleave writes.
    pub async fn lock(&self, spreadsheet_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.locks.lock(spreadsheet_id).await
    }

    pub fn today(&self) -> NaiveDate {
        Utc::now().with_timezone(&self.tz).date_naive()
    }
}

pub async fn run_bot(cfg: Config, google: GoogleClient) -> Result<()> {
    let token = config::discord_token()?;
    let guild_id = serenity::GuildId::new(cfg.discord.guild_id);
    let data = Data::new(cfg, google)?;
    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![
                admin::newseason(),
                admin::addteam(),
                admin::addteammulti(),
                admin::changecaptain(),
                admin::generatematches(),
                admin::generatecodes(),
                admin::seedplayoffs(),
                admin::checkgrowth(),
                admin::setrankcap(),
                admin::vet(),
                captain::replacemember(),
                captain::subin(),
                captain::reportmatch(),
            ],
            command_check: Some(|ctx| Box::pin(check_cooldown(ctx))),
            on_error: |error| Box::pin(on_error(error)),
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            Box::pin(async move {
                poise::builtins::register_in_guild(ctx, &framework.options().commands, guild_id).await?;
                tracing::info!("logged in as {}; commands registered in guild {guild_id}", ready.user.name);
                Ok(data)
            })
        })
        .build();
    let intents = serenity::GatewayIntents::non_privileged();
    let mut client = serenity::ClientBuilder::new(token, intents).framework(framework).await?;
    client.start().await?;
    Ok(())
}

/// Runs before every command: non-admins wait [`USER_COOLDOWN`] between commands.
async fn check_cooldown(ctx: Context<'_>) -> Result<bool> {
    if !is_admin(ctx).await {
        if let Err(left) = ctx.data().cooldowns.start(ctx.author().id, Instant::now()) {
            let secs = left.as_secs_f32().ceil();
            bail!("slow down: you can use another command in {secs} second{}", if secs == 1.0 { "" } else { "s" });
        }
    }
    Ok(true)
}

async fn on_error(error: poise::FrameworkError<'_, Data, Error>) {
    match error {
        poise::FrameworkError::Command { error, ctx, .. }
        | poise::FrameworkError::CommandCheckFailed { error: Some(error), ctx, .. } => {
            tracing::warn!("/{} failed: {error:#}", ctx.command().name);
            let _ = ctx
                .send(
                    poise::CreateReply::default()
                        .content(truncate(&format!("❌ {error}"), 1900))
                        .ephemeral(true),
                )
                .await;
        }
        other => {
            if let Err(e) = poise::builtins::on_error(other).await {
                tracing::error!("error while handling an error: {e}");
            }
        }
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub async fn is_admin(ctx: Context<'_>) -> bool {
    let role = serenity::RoleId::new(ctx.data().cfg.discord.admin_role_id);
    match ctx.author_member().await {
        Some(member) => member.roles.contains(&role),
        None => false,
    }
}

pub async fn require_admin(ctx: Context<'_>) -> Result<()> {
    if !is_admin(ctx).await {
        bail!("this command is for admins only");
    }
    Ok(())
}

/// Replies privately, splitting long text over several messages.
pub async fn reply(ctx: Context<'_>, text: impl AsRef<str>) -> Result<()> {
    for chunk in split_message(text.as_ref(), 1900) {
        ctx.send(poise::CreateReply::default().content(chunk).ephemeral(true)).await?;
    }
    Ok(())
}

/// Posts to the configured log channel. Failures are logged, not raised.
pub async fn log(ctx: Context<'_>, text: impl AsRef<str>) {
    let channel = serenity::ChannelId::new(ctx.data().cfg.discord.log_channel_id);
    for chunk in split_message(text.as_ref(), 1900) {
        if let Err(e) = channel.say(ctx.http(), chunk).await {
            tracing::error!("could not post to the log channel: {e}");
        }
    }
}

fn split_message(text: &str, max: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if current.chars().count() + line.chars().count() + 1 > max && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(&truncate(line, max));
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// A finished vetting run.
pub struct Vetting {
    pub resp: VetResponse,
    /// Set when no rank cap applied, saying why.
    pub cap_note: Option<String>,
}

impl Vetting {
    pub fn status(&self) -> VetStatus {
        self.resp.status
    }

    /// The cap note (if any), then one line per player with its notes.
    pub fn lines(&self) -> String {
        let mut out = Vec::new();
        if let Some(note) = &self.cap_note {
            out.push(format!("⚠️ {note}"));
        }
        out.push(verdict_lines(&self.resp));
        out.join("\n")
    }
}

/// Vets players for `season`'s tournament with the configured rules. Posts a progress
/// note first, since op.gg checks take a while. `recheck`: growth-clause re-check.
pub async fn vet_players(
    ctx: Context<'_>,
    season: &Season,
    players: Vec<(String, Vec<RiotId>)>,
    recheck: bool,
) -> Result<Vetting> {
    let (rules, cap_note) = vet_rules(ctx.data(), season, recheck).await?;
    let accounts: usize = players.iter().map(|(_, a)| a.len()).sum();
    reply(
        ctx,
        format!(
            "⏳ Checking {} player{} ({accounts} account{}) on op.gg. This can take a few minutes.",
            players.len(),
            if players.len() == 1 { "" } else { "s" },
            if accounts == 1 { "" } else { "s" }
        ),
    )
    .await?;
    let resp = ctx.data().vetter.vet(players, rules).await?;
    Ok(Vetting { resp, cap_note })
}

/// The rules for `season`: its rank cap from the sheet's hidden Bot Settings tab, the rest
/// from config. Also returns a note when no rank cap applies. A cap the bot can't read is an
/// error, so a typo never silently means "no cap".
pub async fn vet_rules(data: &Data, season: &Season, recheck: bool) -> Result<(VetRules, Option<String>)> {
    let v = &data.cfg.vetting;
    let fix = format!(
        "Set one with /setrankcap (`none` for no cap), or on the season's hidden `{}` tab.",
        settings::SETTINGS_TAB
    );
    // Vetting without a cap is only allowed when the season says so (`none`); a missing or
    // unusable cap refuses, so players are never approved on rank by accident.
    let (rank_cap, cap_note) = match settings::read_rank_cap(&data.google, &season.spreadsheet_id).await? {
        StoredCap::Set(settings::CapSetting::NoCap) => {
            (None, Some("this season's rank cap is set to `none`: ranks are not checked.".to_string()))
        }
        StoredCap::Set(cap) => match cap.resolve(v.gm_cutoff_lp) {
            Ok(cap) => (Some(cap), None),
            Err(why) => bail!("can't vet: {why}. {fix}"),
        },
        StoredCap::Missing => bail!("can't vet: this season has no rank cap. {fix}"),
        StoredCap::Invalid(text) => bail!("can't vet: the season's rank cap `{text}` isn't a rank. {fix}"),
    };
    let year = v.split_year;
    let rules = VetRules {
        rank_cap,
        peak_seasons: vec![year - 2, year - 1],
        game_windows: vec![[year - 2, year - 1]],
        min_total_games: v.min_total_games,
        min_season_games: v.min_season_games,
        recheck,
    };
    Ok((rules, cap_note))
}

fn status_icon(s: VetStatus) -> &'static str {
    match s {
        VetStatus::Approved => "✅",
        VetStatus::Denied => "❌",
        VetStatus::ManualReview => "🔍",
    }
}

/// One line per player: ✅/❌/🔍, slot, account, reason, then any notes.
pub fn verdict_lines(resp: &VetResponse) -> String {
    let mut lines = Vec::new();
    for p in &resp.players {
        let account = p.accounts.first().map(|a| a.to_string()).unwrap_or_default();
        let alts = if p.accounts.len() > 1 { format!(" (+{} alts)", p.accounts.len() - 1) } else { String::new() };
        let gc = if p.growth_clause { " [growth clause]" } else { "" };
        lines.push(format!("{} **{}** `{account}`{alts}{gc}: {}", status_icon(p.status), p.slot, p.reason));
        for note in &p.notes {
            lines.push(format!("   • {note}"));
        }
    }
    lines.join("\n")
}

/// The team a captain command acts on.
pub struct TeamContext {
    pub season: Season,
    pub teams: TeamsTab,
    pub team: TeamRow,
    pub as_admin: bool,
}

/// Finds the team the user captains (or, for admins passing `team_tag`, that team).
pub async fn resolve_team(ctx: Context<'_>, tournament: &str, team_tag: Option<&str>) -> Result<TeamContext> {
    let data = ctx.data();
    let admin = is_admin(ctx).await;
    let region = &data.cfg.league.region;
    if let Some(tag) = team_tag {
        if !admin {
            bail!("only admins can act for another team; leave out the `team` option");
        }
        let season = season::resolve(&data.google, &data.cfg, tournament).await?;
        let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, region).await?;
        let team = teams
            .find_tag(tag)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no team with tag `{tag}` in {}", season.title))?;
        return Ok(TeamContext { season, teams, team, as_admin: true });
    }

    let user = ctx.author().id.get();
    let files = season::active_season_files(&data.google, &data.cfg).await?;
    let files: Vec<_> = files.into_iter().filter(|f| season::matches_tournament(f, tournament)).collect();
    if files.is_empty() {
        bail!("no active season for tournament `{tournament}`");
    }
    let mut seasons = Vec::new();
    for f in files {
        let teams = TeamsTab::load(&data.google, &f.id, region).await?;
        seasons.push((f, teams));
    }
    let (file, teams, team) = captain_team(seasons, user)?;
    let season = season::load(&data.google, &file).await?;
    Ok(TeamContext { season, teams, team, as_admin: admin })
}

/// The one team `user` captains across `seasons` (each season's file and Teams tab).
pub fn captain_team(seasons: Vec<(DriveFile, TeamsTab)>, user: u64) -> Result<(DriveFile, TeamsTab, TeamRow)> {
    let mut found = Vec::new();
    for (f, teams) in seasons {
        let mine: Vec<TeamRow> = teams.teams_managed_by(user).into_iter().cloned().collect();
        for t in mine {
            found.push((f.clone(), teams.clone(), t));
        }
    }
    match found.len() {
        0 => bail!("you are not the captain of a team in that tournament's active season"),
        1 => Ok(found.remove(0)),
        _ => {
            let list: Vec<String> = found.iter().map(|(f, _, t)| format!("{} ({})", t.tag, f.name)).collect();
            bail!(
                "you captain more than one team in this tournament: {}. An admin can make the change for you with \
                 the `team` option.",
                list.join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_is_per_user_and_not_extended_by_retries() {
        let cooldowns = Cooldowns::default();
        let (a, b) = (serenity::UserId::new(1), serenity::UserId::new(2));
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert_eq!(cooldowns.start(a, t0), Ok(()));
        assert_eq!(cooldowns.start(b, at(100)), Ok(()), "another user isn't held up");
        assert_eq!(cooldowns.start(a, at(2000)), Err(Duration::from_secs(3)));
        assert_eq!(cooldowns.start(a, at(4999)), Err(Duration::from_millis(1)));
        assert_eq!(cooldowns.start(a, at(5000)), Ok(()), "5 seconds after the allowed one");
        assert!(cooldowns.start(a, at(5001)).is_err());
        // Finished cooldowns are forgotten, so the map doesn't grow forever.
        assert_eq!(cooldowns.start(b, at(60_000)), Ok(()));
        assert_eq!(cooldowns.0.lock().unwrap().len(), 1);
    }
}
