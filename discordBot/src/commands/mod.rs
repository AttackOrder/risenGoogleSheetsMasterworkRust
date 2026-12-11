//! Discord side: framework setup, shared state and helpers.

mod admin;
mod captain;

use crate::config::{self, Config};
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
use risen_shared::vetting::VetResponse;
use std::collections::HashMap;
use std::sync::Arc;

pub type Error = anyhow::Error;
pub type Context<'a> = poise::Context<'a, Data, Error>;

pub struct Data {
    pub cfg: Config,
    pub google: GoogleClient,
    pub vetter: VetterClient,
    pub codes: Arc<dyn CodeProvider>,
    pub calendar: Calendar,
    pub tz: Tz,
    pub match_time: NaiveTime,
    locks: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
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
            google,
            cfg,
        })
    }

    /// Serialises edits to one spreadsheet so two commands never interleave writes.
    pub async fn lock(&self, spreadsheet_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let m = self
            .locks
            .lock()
            .expect("lock map poisoned")
            .entry(spreadsheet_id.to_string())
            .or_default()
            .clone();
        m.lock_owned().await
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
                admin::generatematches(),
                admin::generatecodes(),
                admin::seedplayoffs(),
                captain::replacemember(),
                captain::subin(),
                captain::reportmatch(),
            ],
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

async fn on_error(error: poise::FrameworkError<'_, Data, Error>) {
    match error {
        poise::FrameworkError::Command { error, ctx, .. } => {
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

/// One line per player: ✅/❌, slot, account, reason.
pub fn verdict_lines(resp: &VetResponse) -> String {
    resp.players
        .iter()
        .map(|p| {
            let account = p.accounts.first().map(|a| a.to_string()).unwrap_or_default();
            let alts = if p.accounts.len() > 1 { format!(" (+{} alts)", p.accounts.len() - 1) } else { String::new() };
            let gc = if p.growth_clause { " [growth clause]" } else { "" };
            format!(
                "{} **{}** `{account}`{alts}{gc}: {}",
                if p.approved { "✅" } else { "❌" },
                p.slot,
                p.reason
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The team a captain command acts on.
pub struct TeamContext {
    pub season: Season,
    pub teams: TeamsTab,
    pub team: TeamRow,
    pub as_admin: bool,
}

/// Finds the team the user captains (or, for admins passing `team_tag`, that team).
pub async fn resolve_team(ctx: Context<'_>, tournament: Option<&str>, team_tag: Option<&str>) -> Result<TeamContext> {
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
    let files: Vec<_> = match tournament {
        Some(t) => {
            let key = season::tournament_key(t);
            files
                .into_iter()
                .filter(|f| f.app_properties.get(season::PROP_TOURNAMENT) == Some(&key))
                .collect()
        }
        None => files,
    };
    let mut found = Vec::new();
    for f in &files {
        let teams = TeamsTab::load(&data.google, &f.id, region).await?;
        for t in teams.teams_managed_by(user) {
            found.push((f.clone(), teams.clone(), t.clone()));
        }
    }
    match found.len() {
        0 => bail!("you are not the captain of a team in any active season"),
        1 => {
            let (file, teams, team) = found.remove(0);
            let season = season::load(&data.google, &file).await?;
            Ok(TeamContext { season, teams, team, as_admin: admin })
        }
        _ => {
            let list: Vec<String> = found.iter().map(|(f, _, t)| format!("{} ({})", t.tag, f.name)).collect();
            bail!(
                "you captain more than one team: {}. Add the `tournament` option to pick one.",
                list.join(", ")
            )
        }
    }
}
