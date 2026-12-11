//! Admin commands: /newseason, /addteam, /generatematches, /generatecodes, /seedplayoffs.

use super::{log, reply, require_admin, verdict_lines, Context, Error};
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
use crate::sheet::teams::{NewTeam, Slot, TeamsTab};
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
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    require_admin(ctx).await?;
    let data = ctx.data();
    let cfg = &data.cfg;
    if cfg.google.template_spreadsheet_id.is_empty() {
        bail!("no template sheet is configured (google.template_spreadsheet_id); run `risen-bot setup-template` first");
    }
    let (season_name, tournament) = (season.trim().to_string(), tournament_name.trim().to_string());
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

    let mut notes = Vec::new();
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
    log(ctx, format!("📄 New season **{title}** created by {}: {}", ctx.author().name, new_season.url)).await;
    reply(ctx, format!("Created **{title}**: {}\n{}", new_season.url, notes.join("\n"))).await
}

/// Register a team. Every player is vetted first; the team is added only if all are approved.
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

    let verdict = data
        .vetter
        .vet(players.iter().map(|(s, a)| (s.label(), a.clone())).collect())
        .await?;
    if !verdict.approved {
        return reply(
            ctx,
            format!("❌ **{name} ({tag})** was not approved. Nothing was added.\n{}", verdict_lines(&verdict)),
        )
        .await;
    }

    let _guard = data.lock(&season.spreadsheet_id).await;
    let mut teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    if teams.find_tag(&tag).is_some() {
        bail!("tag `{tag}` was registered while vetting ran");
    }
    if teams.ensure_free_row(&data.google, &season.spreadsheet_id, &group).await? {
        teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    }
    let row = teams.free_row(&group).context("no free row in that group")?;
    let mut roster: Vec<(Vec<RiotId>, bool)> = vec![(Vec::new(), false); 10];
    for ((slot, accounts), v) in players.iter().zip(&verdict.players) {
        roster[slot.index()] = (accounts.clone(), v.growth_clause);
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
    let today = data.today().format("%-m/%-d/%Y").to_string();
    for ((_, accounts), v) in players.iter().zip(&verdict.players) {
        if v.growth_clause {
            let player = accounts.first().map(|a| a.to_string()).unwrap_or_default();
            sheet::append_gc_row(
                &data.google,
                &season.spreadsheet_id,
                &player,
                v.peak_rank.as_deref().unwrap_or(""),
                &name,
                &tag,
                &today,
            )
            .await?;
        }
    }

    let summary = format!(
        "**{name} ({tag})** added to {} {group} of **{}**, manager <@{}>.\n{}",
        teams.group_word,
        season.title,
        manager.id,
        verdict_lines(&verdict)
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
