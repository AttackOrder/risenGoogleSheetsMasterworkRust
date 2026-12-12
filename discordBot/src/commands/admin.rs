//! Admin commands: /newseason, /addteam, /generatematches, /generatecodes, /seedplayoffs.

use super::{log, reply, require_admin, Context, Error};
use risen_shared::vetting::VetStatus;
use crate::league::{self, date_label};
use crate::riot_codes::CodeRequest;
use crate::schedule::pairing::{
    balance_round_robin, balance_sides, default_swiss_rounds, round_robin, swiss_first_round, Pair,
};
use crate::schedule::playoffs::{build_bracket, default_qualifiers, PlayoffResult};
use crate::schedule::Format;
use crate::season::{self, GroupRows, SeasonMeta};
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::{ScheduleTab, WeekPlan};
use crate::sheet::teams::{NewTeam, PlayerCell, Slot, TeamRow, TeamsTab, PLAYER_SLOTS};
use crate::sheet::settings::{self as sheet_settings, CapSetting, StoredCap};
use crate::sheet::{self, CodeRow};
use anyhow::{bail, Context as _};
use chrono::{Duration, NaiveDate};
use poise::serenity_prelude as serenity;
use risen_shared::{opgg, RiotId};
use std::collections::HashMap;

/// Start a new season: copies the template sheet into the organization's Shared Drive folder.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn newseason(
    ctx: Context<'_>,
    #[description = "Season, e.g. Fall"] season: String,
    #[description = "Year, e.g. 2026"]
    #[min = 2000]
    #[max = 2100]
    year: i32,
    #[description = "Tournament name, e.g. Unstoppable"] tournament_name: String,
    #[description = "Rank cap for vetting: Emerald 1, Master 399 LP, GM cutoff or none (default from config)"]
    rank_cap: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let cfg = &data.cfg;
    if cfg.google.template_spreadsheet_id.is_empty() {
        bail!("no template sheet is configured (google.template_spreadsheet_id); run `risen-bot setup-template` first");
    }
    let (season_name, tournament) = (season.trim().to_string(), tournament_name.trim().to_string());
    // The cap is stored in the sheet; vetting reads it from there, whatever the sheet is called.
    let (cap, cap_source) = match rank_cap.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => (parse_cap(text)?, "set with `rank_cap`".to_string()),
        None => match cfg.vetting.default_cap_for(&tournament) {
            Some(cap) => (cap, format!("the config default for {tournament}")),
            None => (
                CapSetting::NoCap,
                format!("⚠️ {tournament} has no default in `[vetting.rank_caps]`, so there is no cap; set one with /setrankcap"),
            ),
        },
    };
    let title = cfg.season_title(&season_name, year, &tournament);

    let active = season::active_season_files(&data.google, cfg).await?;
    if active.iter().any(|f| f.name.eq_ignore_ascii_case(&title)) {
        bail!("an active sheet named `{title}` already exists");
    }
    let key = season::tournament_key(&tournament);
    let mut retired = Vec::new();
    for f in active.iter().filter(|f| f.app_properties.get(season::PROP_TOURNAMENT) == Some(&key)) {
        data.google
            .drive_update_app_properties(&f.id, &season::season_properties(&tournament, false))
            .await?;
        retired.push(f.name.clone());
    }

    let file = data
        .google
        .drive_copy(
            &cfg.google.template_spreadsheet_id,
            &title,
            &cfg.google.shared_folder_id,
            &season::season_properties(&tournament, true),
        )
        .await?;
    let folder = data
        .google
        .drive_find_or_create_folder(&format!("{title} Screenshots"), &cfg.google.shared_folder_id)
        .await?;
    let new_season = season::Season {
        spreadsheet_id: file.id.clone(),
        title: title.clone(),
        url: file.web_view_link.clone().unwrap_or_else(|| season::spreadsheet_url(&file.id)),
        meta: SeasonMeta {
            tournament: tournament.clone(),
            season: season_name,
            year,
            screenshots_folder_id: Some(folder.id),
            ..Default::default()
        },
    };
    new_season.save_meta(&data.google).await?;
    sheet_settings::write_rank_cap(&data.google, &file.id, cap).await?;
    sheet::tiebreakers::ensure_tab(&data.google, &file.id).await?;

    let mut notes = vec![format!("Rank cap: **{cap}** ({cap_source}).")];
    if let Err(e) = data.google.drive_share_anyone_reader(&file.id).await {
        tracing::warn!("could not share {title} publicly: {e:#}");
        notes.push(format!(
            "⚠️ Could not make the sheet viewable by anyone with the link ({e}). The Shared Drive may not allow \
             link sharing; share it by hand."
        ));
    }
    if !retired.is_empty() {
        notes.push(format!("Previous {tournament} season(s) are no longer active: {}", retired.join(", ")));
    }
    log(
        ctx,
        format!("📄 New season **{title}** created by {} (rank cap {cap}): {}", ctx.author().name, new_season.url),
    )
    .await;
    reply(ctx, format!("Created **{title}**: {}\n{}", new_season.url, notes.join("\n"))).await
}

/// Register a team. Players are added purple (not vetted yet); vet them with /vet.
// /vet turns passing names back to the normal colour and failing ones red.
#[poise::command(slash_command, guild_only, ephemeral)]
#[allow(clippy::too_many_arguments)]
pub async fn addteam(
    ctx: Context<'_>,
    #[description = "Team name"] team_name: String,
    #[description = "Short tag, e.g. GGS"] short_tag: String,
    #[description = "Team manager (also the captain)"] manager: serenity::User,
    #[description = "Top: Riot ID or op.gg / multi op.gg link"] top: String,
    #[description = "Jungle: Riot ID or op.gg / multi op.gg link"] jungle: String,
    #[description = "Mid: Riot ID or op.gg / multi op.gg link"] mid: String,
    #[description = "Bottom: Riot ID or op.gg / multi op.gg link"] bottom: String,
    #[description = "Support: Riot ID or op.gg / multi op.gg link"] support: String,
    #[description = "Sub 1"] sub1: Option<String>,
    #[description = "Sub 2"] sub2: Option<String>,
    #[description = "Sub 3"] sub3: Option<String>,
    #[description = "Sub 4"] sub4: Option<String>,
    #[description = "Sub 5"] sub5: Option<String>,
    #[description = "Division/group letter (default A)"] group: Option<String>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let region = ctx.data().cfg.league.region.clone();

    // Parse every player.
    let inputs = [Some(top), Some(jungle), Some(mid), Some(bottom), Some(support), sub1, sub2, sub3, sub4, sub5];
    let mut players: Vec<(Slot, Vec<RiotId>)> = Vec::new();
    let mut errors = Vec::new();
    for (i, input) in inputs.into_iter().enumerate() {
        let Some(input) = input.filter(|s| !s.trim().is_empty()) else { continue };
        let slot = Slot::from_index(i);
        match opgg::parse_player_input(&input, &region) {
            Ok(accounts) => players.push((slot, accounts)),
            Err(e) => errors.push(format!("**{}**: {e}", slot.label())),
        }
    }
    if !errors.is_empty() {
        bail!("some players could not be read:\n{}", errors.join("\n"));
    }
    add_team(ctx, &team_name, &short_tag, &manager, players, group, tournament).await
}

/// Register a team from one multi op.gg link: Top, Jungle, Mid, Bottom, Support, then subs.
// Each account in the link is one player, in the link's order (5–10 accounts). Players are
// added purple, like /addteam; vet them with /vet.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn addteammulti(
    ctx: Context<'_>,
    #[description = "Team name"] team_name: String,
    #[description = "Short tag, e.g. GGS"] short_tag: String,
    #[description = "Team manager (also the captain)"] manager: serenity::User,
    #[description = "Multi op.gg link: Top, Jungle, Mid, Bottom, Support, then up to 5 subs"] roster: String,
    #[description = "Division/group letter (default A)"] group: Option<String>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let region = ctx.data().cfg.league.region.clone();
    let players = roster_from_multi(opgg::parse_player_input(&roster, &region)?)?;
    add_team(ctx, &team_name, &short_tag, &manager, players, group, tournament).await
}

/// One player per account, in order: Top, Jungle, Mid, Bottom, Support, Sub 1–5.
fn roster_from_multi(accounts: Vec<RiotId>) -> anyhow::Result<Vec<(Slot, Vec<RiotId>)>> {
    if !(5..=PLAYER_SLOTS).contains(&accounts.len()) {
        bail!(
            "the link has {} account{}; a roster needs 5 to {PLAYER_SLOTS} \
             (Top, Jungle, Mid, Bottom, Support, then subs, in that order)",
            accounts.len(),
            if accounts.len() == 1 { "" } else { "s" }
        );
    }
    Ok(accounts.into_iter().enumerate().map(|(i, a)| (Slot::from_index(i), vec![a])).collect())
}

/// Shared by /addteam and /addteammulti: checks and writes the team, players purple.
async fn add_team(
    ctx: Context<'_>,
    team_name: &str,
    short_tag: &str,
    manager: &serenity::User,
    players: Vec<(Slot, Vec<RiotId>)>,
    group: Option<String>,
    tournament: Option<String>,
) -> Result<(), Error> {
    let data = ctx.data();
    let region = data.cfg.league.region.clone();
    let name = team_name.trim().to_string();
    let tag = short_tag.trim().to_uppercase();
    if name.is_empty() {
        bail!("the team name is empty");
    }
    if !(1..=6).contains(&tag.chars().count()) || !tag.chars().all(char::is_alphanumeric) {
        bail!("the short tag must be 1–6 letters or digits");
    }
    let group = group.map(|g| g.trim().to_uppercase()).unwrap_or_else(|| "A".into());
    if !(1..=3).contains(&group.len()) || !group.chars().all(|c| c.is_ascii_alphanumeric()) {
        bail!("the group must be a letter such as A or B");
    }

    let mut errors = Vec::new();
    let season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    if let Some(t) = teams.find_tag(&tag) {
        bail!("tag `{tag}` is already used by {}", t.name);
    }
    if teams.find_name(&name).is_some() {
        bail!("a team named `{name}` is already registered");
    }
    let mut seen = HashMap::new();
    for (slot, accounts) in &players {
        for a in accounts {
            if let Some((t, s)) = teams.who_has(a) {
                errors.push(format!("**{}** `{a}` is already on {} ({})", slot.label(), t.tag, s.label()));
            }
            if let Some(other) = seen.insert(a.key(), slot.label()) {
                errors.push(format!("`{a}` is listed twice ({other} and {})", slot.label()));
            }
        }
    }
    if !errors.is_empty() {
        bail!("roster not added:\n{}", errors.join("\n"));
    }

    let _guard = data.lock(&season.spreadsheet_id).await;
    let mut teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    if teams.find_tag(&tag).is_some() {
        bail!("tag `{tag}` was registered by someone else just now");
    }
    if teams.ensure_free_row(&data.google, &season.spreadsheet_id, &group).await? {
        teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    }
    let row = teams.free_row(&group).context("no free row in that group")?;
    let mut roster: Vec<Vec<RiotId>> = vec![Vec::new(); 10];
    for (slot, accounts) in &players {
        roster[slot.index()] = accounts.clone();
    }
    let new_team = NewTeam {
        name: name.clone(),
        tag: tag.clone(),
        manager: manager.name.clone(),
        manager_id: manager.id.get(),
        players: roster,
    };
    data.google
        .batch_update(&season.spreadsheet_id, teams.new_team_requests(row, &new_team, &region))
        .await?;
    let summary = format!(
        "**{name} ({tag})** added to {} {group} of **{}**, manager <@{}>. Its {} players are purple until \
         vetted: run `/vet tournament:{}`.",
        teams.group_word,
        season.title,
        manager.id,
        players.len(),
        season.meta.tournament
    );
    log(ctx, format!("🆕 {summary}\nAdded by {}.", ctx.author().name)).await;
    reply(ctx, format!("✅ {summary}\n{}", season.url)).await
}

/// Build the weekly schedule and the playoff bracket slots.
#[poise::command(slash_command, guild_only, ephemeral)]
#[allow(clippy::too_many_arguments)]
pub async fn generatematches(
    ctx: Context<'_>,
    #[description = "Day of the first match (1–31)"]
    #[min = 1]
    #[max = 31]
    start_day: u32,
    #[description = "Month of the first match (1–12)"]
    #[min = 1]
    #[max = 12]
    start_month: u32,
    #[description = "Round robin (default) or Swiss"] format: Option<Format>,
    #[description = "Swiss only: number of rounds"]
    #[min = 1]
    #[max = 20]
    swiss_rounds: Option<u32>,
    #[description = "Number of playoff teams (default depends on team count)"]
    #[min = 2]
    #[max = 64]
    playoff_teams: Option<u32>,
    #[description = "Replace a schedule that already has results"] overwrite: Option<bool>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let region = &data.cfg.league.region;
    let mut season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let _guard = data.lock(&season.spreadsheet_id).await;
    let id = season.spreadsheet_id.clone();

    let start = NaiveDate::from_ymd_opt(season.meta.year, start_month, start_day)
        .with_context(|| format!("{start_month}/{start_day}/{} is not a real date", season.meta.year))?;
    let format = format.unwrap_or(Format::RoundRobin);

    let schedule = ScheduleTab::load(&data.google, &id, season.meta.match_rows).await?;
    if schedule.any_reported() && overwrite != Some(true) {
        bail!("the schedule already has results. Run again with `overwrite: True` to replace it.");
    }

    // Tidy the Teams tab (drop empty rows), then read the groups.
    let teams = TeamsTab::load(&data.google, &id, region).await?;
    data.google.batch_update(&id, teams.delete_empty_rows_requests()).await?;
    let teams = TeamsTab::load(&data.google, &id, region).await?;
    let groups: Vec<(String, Vec<String>)> = teams
        .active_groups()
        .iter()
        .map(|g| (g.letter.clone(), teams.teams_in_group(&g.letter).iter().map(|t| t.tag.clone()).collect()))
        .collect();
    if groups.is_empty() {
        bail!("no teams are registered yet");
    }
    if let Some((letter, _)) = groups.iter().find(|(_, t)| t.len() < 2) {
        bail!("{} {letter} needs at least two teams", teams.group_word);
    }
    let total_teams: usize = groups.iter().map(|(_, t)| t.len()).sum();
    let largest = groups.iter().map(|(_, t)| t.len()).max().unwrap_or(0);

    // Pairings per group.
    let swiss_count = swiss_rounds.map(|r| r as usize).unwrap_or_else(|| default_swiss_rounds(largest));
    let mut group_rounds: Vec<Vec<Vec<Pair>>> = Vec::new();
    for (_, tags) in &groups {
        let rounds = match format {
            Format::RoundRobin => {
                let mut rounds = round_robin(tags);
                balance_round_robin(tags, &mut rounds);
                rounds
            }
            Format::Swiss => {
                let (mut first, _bye) = swiss_first_round(tags);
                balance_sides(&mut first, &mut HashMap::new(), 0);
                let mut rounds = vec![first];
                rounds.resize(swiss_count, Vec::new());
                rounds
            }
        };
        group_rounds.push(rounds);
    }
    let weeks = group_rounds.iter().map(Vec::len).max().unwrap_or(0);
    let mut group_rows = Vec::new();
    let mut offset = 0;
    for (letter, tags) in &groups {
        group_rows.push(GroupRows { letter: letter.clone(), offset, count: tags.len() / 2 });
        offset += tags.len() / 2;
    }
    let rows = offset;

    let (dates, skipped) = data.calendar.weekly_dates(start, weeks);
    let plans: Vec<WeekPlan> = (0..weeks)
        .map(|w| {
            let mut matches = vec![None; rows];
            for (g, rounds) in group_rounds.iter().enumerate() {
                if let Some(round) = rounds.get(w) {
                    for (i, pair) in round.iter().enumerate() {
                        matches[group_rows[g].offset + i] = Some(pair.clone());
                    }
                }
            }
            WeekPlan { date_text: date_label(dates[w]), matches }
        })
        .collect();
    schedule.write_plan(&data.google, &id, &plans, rows).await?;

    // Playoff bracket slots.
    let qualifiers = playoff_teams.map(|k| k as usize).unwrap_or_else(|| default_qualifiers(total_teams));
    if qualifiers < 2 || qualifiers > total_teams {
        bail!("playoff teams must be between 2 and the number of teams ({total_teams})");
    }
    let bracket_size = qualifiers.next_power_of_two();
    let playoff_rounds = bracket_size.trailing_zeros() as usize;
    let last_regular = *dates.last().context("no regular-season dates")?;
    let (playoff_dates, playoff_skipped) =
        data.calendar.weekly_dates(last_regular + Duration::days(7), playoff_rounds);
    let bracket_tab = BracketTab::load(&data.google, &id).await?;
    let playoff = build_bracket(qualifiers, data.cfg.league.playoff_best_of, &playoff_dates, |r, j| {
        bracket_tab.cell_for(r, j)
    });
    let byes = bracket_size - qualifiers;
    let mut note = if groups.len() > 1 && qualifiers.is_multiple_of(groups.len()) {
        format!("Top {} teams from each group qualify for playoffs.", qualifiers / groups.len())
    } else {
        format!("Top {qualifiers} teams qualify for playoffs.")
    };
    if byes > 0 {
        let seeds: Vec<String> = (1..=byes).map(|s| format!("#{s}")).collect();
        note.push_str(&format!(
            " {} seed{} get{} a first-round bye.",
            join_and(&seeds),
            if byes > 1 { "s" } else { "" },
            if byes > 1 { "" } else { "s" }
        ));
    }
    note.push_str(
        " For all series, the higher-seeded team has side selection in game 1. The loser of each game gets side \
         selection in the next game.",
    );
    bracket_tab.write_layout(&data.google, &id, &playoff, &note).await?;
    if let Some((r, c)) = teams.playoffs_begin {
        data.google
            .values_write(
                &id,
                vec![(
                    crate::google::sheets::a1(crate::sheet::teams::TAB, r, c),
                    vec![vec![serde_json::json!(playoff_dates[0].format("%-m/%-d/%Y").to_string())]],
                )],
                true,
            )
            .await?;
    }

    season.meta.format = Some(format);
    season.meta.swiss_rounds = (format == Format::Swiss).then_some(swiss_count);
    season.meta.match_dates = dates.clone();
    season.meta.match_rows = Some(rows.max(1));
    season.meta.group_rows = group_rows;
    season.meta.playoff_teams_override = playoff_teams.map(|k| k as usize);
    season.meta.playoff = Some(playoff.clone());
    season.save_meta(&data.google).await?;

    let mut msg = format!(
        "✅ **{}**: {} schedule, {weeks} weeks from {} to {}.\n",
        season.title,
        if format == Format::Swiss { "Swiss" } else { "round-robin" },
        date_label(dates[0]),
        date_label(last_regular)
    );
    if format == Format::Swiss {
        msg.push_str("Week 1 is paired; each later round is paired when the week before it is fully reported.\n");
    }
    let round_list: Vec<String> = playoff.rounds.iter().map(|r| format!("{} {}", r.name, date_label(r.date))).collect();
    msg.push_str(&format!("Playoffs: top {qualifiers}. {}\n", round_list.join(", ")));
    let all_skipped: Vec<String> = skipped
        .iter()
        .chain(&playoff_skipped)
        .map(|(d, why)| format!("{} ({why})", date_label(*d)))
        .collect();
    if !all_skipped.is_empty() {
        msg.push_str(&format!("Skipped: {}\n", all_skipped.join(", ")));
    }
    msg.push_str(&season.url);
    log(ctx, format!("📅 Schedule generated for **{}** by {}.", season.title, ctx.author().name)).await;
    reply(ctx, msg).await
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Generate tournament codes for every match on the nearest match date (placeholder codes for now).
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn generatecodes(
    ctx: Context<'_>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let id = &season.spreadsheet_id;
    let today = data.today();

    let next_regular = season.meta.match_dates.iter().enumerate().find(|(_, d)| **d >= today);
    let next_playoff = season
        .meta
        .playoff
        .as_ref()
        .and_then(|p| p.rounds.iter().enumerate().find(|(_, r)| r.date >= today));

    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    let label;
    let date;
    match (next_regular, next_playoff) {
        (Some((week, d)), p) if p.is_none_or(|(_, r)| *d <= r.date) => {
            date = *d;
            label = format!("Week {}", week + 1);
            let schedule = ScheduleTab::load(&data.google, id, season.meta.match_rows).await?;
            let w = schedule.weeks.get(week).context("that week is missing from the Weekly Schedule tab")?;
            let pairs: Vec<_> = w.matches.iter().filter(|m| m.is_pairing()).collect();
            if pairs.is_empty() {
                bail!("{label} ({}) has no pairings yet", date_label(date));
            }
            for m in pairs {
                let matchup = format!("{} vs {}", m.left, m.right);
                let codes = data
                    .codes
                    .generate(&CodeRequest {
                        matchup: &matchup,
                        count: data.cfg.league.regular_best_of,
                        label: &format!("{} {label}", season.title),
                    })
                    .await?;
                rows.push(CodeRow { matchup, codes });
            }
        }
        (_, Some((round, r))) => {
            date = r.date;
            label = r.name.clone();
            let playoff = season.meta.playoff.as_ref().expect("checked above");
            let bracket = BracketTab::load(&data.google, id).await?;
            let results: HashMap<String, PlayoffResult> = bracket.results(playoff);
            for m in playoff.matches.iter().filter(|m| m.round == round && !playoff.is_bye_match(m)) {
                let (a, b) = playoff.sides(m, &results);
                match (a.team(), b.team()) {
                    (Some(a), Some(b)) => {
                        let matchup = format!("{a} vs {b}");
                        let codes = data
                            .codes
                            .generate(&CodeRequest {
                                matchup: &matchup,
                                count: playoff.best_of,
                                label: &format!("{} {label}", season.title),
                            })
                            .await?;
                        rows.push(CodeRow { matchup, codes });
                    }
                    _ => skipped.push(format!("{} vs {}", a.label(), b.label())),
                }
            }
        }
        _ => bail!("there are no upcoming match dates; run /generatematches first"),
    }
    if rows.is_empty() {
        bail!("no matches on {} have both teams decided yet", date_label(date));
    }

    let title = format!("Codes: {label} ({})", date_label(date));
    sheet::write_codes(&data.google, id, &title, &rows).await?;
    let mut msg = format!(
        "✅ {} codes for {} match(es) on {} ({label}) written to the TOURNAMENT CODES tab.\n\
         ⚠️ These are placeholders until the Riot tournament API is connected.",
        rows.iter().map(|r| r.codes.len()).sum::<usize>(),
        rows.len(),
        date_label(date)
    );
    if !skipped.is_empty() {
        msg.push_str(&format!("\nNot generated (teams not decided yet): {}", skipped.join(", ")));
    }
    log(ctx, format!("🎟️ Tournament codes generated for **{}** {label} by {}.", season.title, ctx.author().name)).await;
    reply(ctx, msg).await
}

/// Re-seed the playoff bracket from the Teams tab's current order (use after settling a tie by hand).
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn seedplayoffs(
    ctx: Context<'_>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let mut season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let _guard = data.lock(&season.spreadsheet_id).await;
    let playoff = season.meta.playoff.as_ref().context("there is no playoff bracket yet; run /generatematches")?;
    let bracket = BracketTab::load(&data.google, &season.spreadsheet_id).await?;
    if !bracket.results(playoff).is_empty() {
        bail!("playoff results are already in; edit the bracket by hand instead");
    }
    let seeds = league::seed_playoffs(data, &mut season).await?;
    log(ctx, format!("🏆 Playoff seeds for **{}** set by {}: {seeds}", season.title, ctx.author().name)).await;
    reply(ctx, format!("✅ Seeds: {seeds}\n{}", season.url)).await
}

/// Re-check rostered players' ranks; anyone now above the cap is marked as growth clause.
// Marked players get the Growth Clause colour and a GC Tracker row. Results are posted in the log
// channel team by team, because a whole league can take longer than Discord's 15-minute reply window.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn checkgrowth(
    ctx: Context<'_>,
    #[description = "Only this team (tag); default every team"] team: Option<String>,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let region = data.cfg.league.region.clone();
    let season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let (rules, cap_note) = super::vet_rules(data, &season, true).await?;
    if let Some(note) = cap_note {
        bail!("can't check the growth clause: {note}");
    }
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    let wanted = team.map(|t| t.trim().to_uppercase());
    let targets: Vec<_> = teams.teams.iter().filter(|t| wanted.as_ref().is_none_or(|w| &t.tag == w)).cloned().collect();
    if targets.is_empty() {
        bail!("no team matches `{}`", wanted.unwrap_or_default());
    }
    // Purple (not vetted yet) and red (failed) names aren't approved players: skip them.
    let counts = |p: &&crate::sheet::teams::PlayerCell| !p.accounts.is_empty() && !p.is_pending() && !p.is_failed();
    let players: usize = targets.iter().map(|t| t.players.iter().filter(counts).count()).sum();
    reply(
        ctx,
        format!(
            "⏳ Re-checking {players} players on {} team{} against the {} cap. Results go to the log channel, team by team.",
            targets.len(),
            if targets.len() == 1 { "" } else { "s" },
            rules.rank_cap.map(|c| c.to_string()).unwrap_or_default()
        ),
    )
    .await?;
    log(ctx, format!("🔎 Growth-clause check of {} started by {}.", season.title, ctx.author().name)).await;

    let today = data.today().format("%-m/%-d/%Y").to_string();
    let mut new_gc = 0;
    for t in &targets {
        let slots: Vec<(Slot, Vec<RiotId>)> = (0..10)
            .map(Slot::from_index)
            .filter(|s| counts(&&t.players[s.index()]))
            .map(|s| (s, t.players[s.index()].accounts.clone()))
            .collect();
        if slots.is_empty() {
            continue;
        }
        let resp = match data.vetter.vet(slots.iter().map(|(s, a)| (s.label(), a.clone())).collect(), rules.clone()).await {
            Ok(r) => r,
            Err(e) => {
                log(ctx, format!("⚠️ **{}**: couldn't re-check ({e:#}).", t.tag)).await;
                continue;
            }
        };
        // Players already in the GC Tracker stay as they are.
        let tracked: Vec<String> = data
            .google
            .values_get(&season.spreadsheet_id, &sheet::gc_players_range())
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| row.first().map(|s| s.trim().to_lowercase()))
            .collect();
        let _guard = data.lock(&season.spreadsheet_id).await;
        let fresh = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
        let Some(row) = fresh.find_tag(&t.tag).map(|r| r.row) else { continue };
        let mut lines = Vec::new();
        let mut requests = Vec::new();
        for ((slot, accounts), v) in slots.iter().zip(&resp.players) {
            let main = accounts[0].to_string();
            if v.growth_clause && !tracked.contains(&main.to_lowercase()) {
                requests.push(fresh.player_color_request(row, *slot, fresh.legend.growth));
                sheet::append_gc_row(
                    &data.google,
                    &season.spreadsheet_id,
                    &main,
                    v.peak_rank.as_deref().unwrap_or(""),
                    &t.name,
                    &t.tag,
                    &today,
                )
                .await?;
                new_gc += 1;
                lines.push(format!("📈 {} `{main}`: {} Marked as growth clause.", slot.label(), v.reason));
            } else if v.status != VetStatus::Approved {
                lines.push(format!("⚠️ {} `{main}`: {}", slot.label(), v.reason));
            }
        }
        if !requests.is_empty() {
            data.google.batch_update(&season.spreadsheet_id, requests).await?;
        }
        let body = if lines.is_empty() { "no changes.".to_string() } else { format!("\n{}", lines.join("\n")) };
        log(ctx, format!("**{}** ({}): {body}", t.tag, t.name)).await;
    }
    log(ctx, format!("✅ Growth-clause check of {} done: {new_gc} new growth-clause player(s).", season.title)).await;
    Ok(())
}

fn parse_cap(text: &str) -> anyhow::Result<CapSetting> {
    CapSetting::parse(text).with_context(|| {
        format!("`{text}` isn't a rank cap. Use a rank such as `Emerald 1` or `Master 399 LP`, `GM cutoff`, or `none`.")
    })
}

/// Set the season's rank cap for vetting (stored in the sheet's hidden Bot Settings tab).
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn setrankcap(
    ctx: Context<'_>,
    #[description = "Emerald 1, Master 399 LP, GM cutoff (uses gm_cutoff_lp) or none"] cap: String,
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let cap = parse_cap(cap.trim())?;
    let season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let previous = {
        let _guard = data.lock(&season.spreadsheet_id).await;
        sheet_settings::write_rank_cap(&data.google, &season.spreadsheet_id, cap).await?
    };
    let previous = match previous {
        StoredCap::Set(p) => p.to_string(),
        StoredCap::Missing => "not set".into(),
        StoredCap::Invalid(text) => format!("`{text}` (unreadable)"),
    };
    let mut text = format!("Rank cap for **{}** is now **{cap}** (was {previous}).", season.title);
    if let Err(why) = cap.resolve(data.cfg.vetting.gm_cutoff_lp) {
        if cap != CapSetting::NoCap {
            text.push_str(&format!("\n⚠️ {why}"));
        }
    }
    log(ctx, format!("🎚️ {text} Set by {}.", ctx.author().name)).await;
    reply(ctx, text).await
}

/// Vet every purple (not yet vetted) name on the roster list. Failures turn red.
// Passing names get the Rostered Player colour; failing ones turn red with the reason as a cell
// note; names op.gg couldn't be checked for stay purple for the next /vet. Results are posted
// to the log channel team by team, since a full league can outlast Discord's 15-minute reply window.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn vet(
    ctx: Context<'_>,
    #[description = "Tournament name (e.g. Unstoppable) or the sheet's full title"] tournament: String,
    #[description = "Only this team (tag); default every team"] team: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let region = data.cfg.league.region.clone();
    let season = season::resolve(&data.google, &data.cfg, Some(&tournament)).await?;
    let (rules, cap_note) = super::vet_rules(data, &season, false).await?;
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    let wanted = team.map(|t| t.trim().to_uppercase());

    // Every team's purple names, by slot.
    let queue: Vec<(TeamRow, Vec<(Slot, PlayerCell)>)> = teams
        .teams
        .iter()
        .filter(|t| wanted.as_ref().is_none_or(|w| &t.tag == w))
        .filter_map(|t| {
            let pending: Vec<_> = (0..PLAYER_SLOTS)
                .map(Slot::from_index)
                .filter(|s| t.players[s.index()].is_pending())
                .map(|s| (s, t.players[s.index()].clone()))
                .collect();
            (!pending.is_empty()).then(|| (t.clone(), pending))
        })
        .collect();
    let scope = wanted.as_ref().map(|w| format!(" for team `{w}`")).unwrap_or_default();
    if queue.is_empty() {
        return reply(ctx, format!("No purple (unvetted) names on **{}**{scope}.", season.title)).await;
    }
    let total: usize = queue.iter().map(|(_, p)| p.len()).sum();
    let mut start = format!(
        "⏳ Vetting {total} purple name{} on {} team{} of **{}** on op.gg (about 20 seconds per account). \
         Results go to the log channel team by team.",
        if total == 1 { "" } else { "s" },
        queue.len(),
        if queue.len() == 1 { "" } else { "s" },
        season.title
    );
    if let Some(note) = &cap_note {
        start.push_str(&format!("\n⚠️ {note}"));
    }
    reply(ctx, &start).await?;
    log(ctx, format!("🔎 Vetting {total} name(s) on {}{scope}, started by {}.", season.title, ctx.author().name)).await;

    let (mut passed, mut failed, mut held) = (0, 0, 0);
    for (t, pending) in &queue {
        let (readable, unreadable): (Vec<_>, Vec<_>) = pending.iter().partition(|(_, p)| !p.accounts.is_empty());
        let resp = if readable.is_empty() {
            None
        } else {
            let players = readable.iter().map(|(s, p)| (s.label(), p.accounts.clone())).collect();
            match data.vetter.vet(players, rules.clone()).await {
                Ok(r) => Some(r),
                Err(e) => {
                    held += readable.len();
                    log(ctx, format!("⚠️ **{}**: couldn't vet ({e:#}). Its names stay purple.", t.tag)).await;
                    None
                }
            }
        };

        let _guard = data.lock(&season.spreadsheet_id).await;
        let fresh = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
        let Some(now) = fresh.find_tag(&t.tag) else {
            log(ctx, format!("⚠️ **{}** is no longer on the sheet; skipped.", t.tag)).await;
            continue;
        };
        // Only recolour a cell that still holds the name that was vetted.
        let unchanged = |slot: Slot, cell: &PlayerCell| now.players[slot.index()].text == cell.text;
        let mut requests = Vec::new();
        let mut lines = Vec::new();
        for (slot, cell) in &unreadable {
            if unchanged(*slot, cell) {
                let why = "not a Riot ID (name#tag) or op.gg link";
                requests.push(fresh.player_vetted_request(now.row, *slot, fresh.legend.failed, why));
                lines.push(format!("❌ {} `{}`: {why}", slot.label(), cell.text));
                failed += 1;
            }
        }
        if let Some(resp) = &resp {
            for ((slot, cell), v) in readable.iter().zip(&resp.players) {
                if !unchanged(*slot, cell) {
                    lines.push(format!("↷ {} `{}`: changed while vetting; left alone.", slot.label(), cell.text));
                    continue;
                }
                match v.status {
                    VetStatus::Approved => {
                        requests.push(fresh.player_vetted_request(now.row, *slot, fresh.legend.rostered, ""));
                        lines.push(format!("✅ {} `{}`: {}", slot.label(), cell.text, v.reason));
                        passed += 1;
                    }
                    VetStatus::Denied => {
                        let mut note = v.reason.clone();
                        for n in &v.notes {
                            note.push_str(&format!("\n{n}"));
                        }
                        requests.push(fresh.player_vetted_request(now.row, *slot, fresh.legend.failed, &note));
                        lines.push(format!("❌ {} `{}`: {}", slot.label(), cell.text, v.reason));
                        failed += 1;
                    }
                    VetStatus::ManualReview => {
                        lines.push(format!("🔍 {} `{}`: {} Stays purple.", slot.label(), cell.text, v.reason));
                        held += 1;
                    }
                }
                lines.extend(v.notes.iter().map(|n| format!("   • {n}")));
            }
        }
        if !requests.is_empty() {
            data.google.batch_update(&season.spreadsheet_id, requests).await?;
        }
        if !lines.is_empty() {
            log(ctx, format!("**{}** ({}):\n{}", t.tag, t.name, lines.join("\n"))).await;
        }
    }

    let mut done = format!("✅ Vetting of **{}**{scope} done: {passed} passed, {failed} failed (now red)", season.title);
    if held > 0 {
        done.push_str(&format!(", {held} still purple (op.gg couldn't be checked; run /vet again or check by hand)"));
    }
    done.push('.');
    log(ctx, &done).await;
    // The interaction may have expired on a long run; the log channel has the result anyway.
    if let Err(e) = reply(ctx, &done).await {
        tracing::warn!("couldn't send the /vet summary reply: {e:#}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_link_roster_order() {
        let link = "https://op.gg/lol/multisearch/na?summoners=A%23NA1%2CB%23NA1%2CC%23NA1%2CD%23NA1%2CE%23NA1%2CF%23NA1";
        let players = roster_from_multi(opgg::parse_player_input(link, "na").unwrap()).unwrap();
        let got: Vec<String> = players.iter().map(|(s, a)| format!("{}={}", s.label(), a[0])).collect();
        assert_eq!(got, ["Top=A#NA1", "Jungle=B#NA1", "Mid=C#NA1", "Bottom=D#NA1", "Support=E#NA1", "Sub 1=F#NA1"]);
        assert!(players.iter().all(|(_, a)| a.len() == 1));

        let four = opgg::parse_player_input("A#NA1, B#NA1, C#NA1, D#NA1", "na").unwrap();
        assert!(roster_from_multi(four).unwrap_err().to_string().contains("4 accounts"));
        let eleven: Vec<RiotId> = (0..11).map(|i| RiotId::parse(&format!("P{i}#NA1")).unwrap()).collect();
        assert!(roster_from_multi(eleven).is_err());
    }
}
