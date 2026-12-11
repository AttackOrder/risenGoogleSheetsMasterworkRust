//! Season operations used by several commands: standings, Swiss rounds, seeding,
//! roster locks.

use crate::commands::Data;
use crate::schedule::pairing::{balance_sides, swiss_pairings};
use crate::schedule::playoffs::{seed_teams, PlayoffResult};
use crate::schedule::standings::{compute_stats, rank, TeamStats};
use crate::schedule::Format;
use crate::season::Season;
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::ScheduleTab;
use crate::sheet::teams::TeamsTab;
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use std::collections::{HashMap, HashSet};

pub fn date_label(d: NaiveDate) -> String {
    d.format("%B %-d").to_string()
}

/// Recomputes W/L from the schedule and reorders each group by standings.
/// Returns groups of teams the tiebreakers could not separate.
pub async fn refresh_standings(data: &Data, season: &Season) -> Result<Vec<Vec<String>>> {
    let id = &season.spreadsheet_id;
    let teams = TeamsTab::load(&data.google, id, &data.cfg.league.region).await?;
    let schedule = ScheduleTab::load(&data.google, id, season.meta.match_rows).await?;
    let results = schedule.results();
    let mut wl = Vec::new();
    let mut orders = Vec::new();
    let mut unresolved = Vec::new();
    for group in teams.active_groups() {
        let tags: Vec<String> = teams.teams_in_group(&group.letter).iter().map(|t| t.tag.clone()).collect();
        let ranking = rank(&tags, &results);
        wl.extend(ranking.order.iter().map(|s| (s.tag.clone(), s.wins, s.losses)));
        orders.push((group.letter.clone(), ranking.order.iter().map(|s| s.tag.clone()).collect()));
        unresolved.extend(ranking.unresolved);
    }
    data.google
        .batch_update(id, teams.standings_requests(&wl, &orders))
        .await?;
    Ok(unresolved)
}

/// Standings per group in current sheet order (which is the ranking once refreshed,
/// or the admin's own order if they rearranged rows).
async fn group_standings(data: &Data, season: &Season) -> Result<Vec<(String, Vec<TeamStats>)>> {
    let id = &season.spreadsheet_id;
    let teams = TeamsTab::load(&data.google, id, &data.cfg.league.region).await?;
    let schedule = ScheduleTab::load(&data.google, id, season.meta.match_rows).await?;
    let results = schedule.results();
    Ok(teams
        .active_groups()
        .iter()
        .map(|g| {
            let tags: Vec<String> = teams.teams_in_group(&g.letter).iter().map(|t| t.tag.clone()).collect();
            let stats = compute_stats(&tags, &results);
            (g.letter.clone(), tags.iter().map(|t| stats[t].clone()).collect())
        })
        .collect())
}

/// Fills the bracket's seeds from the current standings and redraws it.
pub async fn seed_playoffs(data: &Data, season: &mut Season) -> Result<String> {
    let groups = group_standings(data, season).await?;
    let playoff = season.meta.playoff.as_mut().context("there is no playoff bracket yet; run /generatematches")?;
    let standings: Vec<Vec<TeamStats>> = groups.into_iter().map(|(_, s)| s).collect();
    playoff.seeds = seed_teams(&standings, playoff.qualifiers);
    let bracket = BracketTab::load(&data.google, &season.spreadsheet_id).await?;
    let results = bracket.results(playoff);
    bracket.write_matches(&data.google, &season.spreadsheet_id, playoff, &results).await?;
    let seeds_text = playoff
        .seeds
        .iter()
        .enumerate()
        .map(|(i, t)| format!("#{} {t}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    season.save_meta(&data.google).await?;
    Ok(seeds_text)
}

/// What happened after a regular-season result was written.
pub enum Progress {
    Nothing,
    SwissRoundPaired { week: usize, pairs: Vec<(String, String)> },
    PlayoffsSeeded { seeds: String },
}

/// After a regular-season report: pairs the next Swiss round, or seeds the playoffs
/// when every regular-season match is in.
pub async fn advance_regular_season(data: &Data, season: &mut Season) -> Result<Progress> {
    if season.regular_season_done() {
        return Ok(Progress::Nothing);
    }
    let id = season.spreadsheet_id.clone();
    let schedule = ScheduleTab::load(&data.google, &id, season.meta.match_rows).await?;
    let all_done = schedule
        .weeks
        .iter()
        .all(|w| w.matches.iter().filter(|m| m.is_pairing()).all(|m| m.is_reported()));
    if !all_done {
        return Ok(Progress::Nothing);
    }
    let rounds = match season.meta.format {
        Some(Format::Swiss) => season.meta.swiss_rounds.unwrap_or(schedule.weeks.len()),
        _ => schedule.weeks.len(),
    };
    let next_unpaired = schedule
        .weeks
        .iter()
        .take(rounds)
        .position(|w| !w.matches.iter().any(|m| m.is_pairing()));
    if let (Some(Format::Swiss), Some(week)) = (season.meta.format, next_unpaired) {
        let pairs = pair_swiss_round(data, season, &schedule, week).await?;
        return Ok(Progress::SwissRoundPaired { week: week + 1, pairs });
    }
    if season.meta.playoff.is_none() {
        return Ok(Progress::Nothing);
    }
    let seeds = seed_playoffs(data, season).await?;
    Ok(Progress::PlayoffsSeeded { seeds })
}

async fn pair_swiss_round(
    data: &Data,
    season: &Season,
    schedule: &ScheduleTab,
    week: usize,
) -> Result<Vec<(String, String)>> {
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &data.cfg.league.region).await?;
    let mut all_pairs = Vec::new();
    for group in &season.meta.group_rows {
        let ranked: Vec<String> = teams.teams_in_group(&group.letter).iter().map(|t| t.tag.clone()).collect();
        let members: HashSet<&str> = ranked.iter().map(String::as_str).collect();
        let mut played = Vec::new();
        let mut blue: HashMap<String, i32> = HashMap::new();
        let mut had_bye = HashSet::new();
        for w in schedule.weeks.iter().take(week) {
            let mut seen = HashSet::new();
            for m in w.matches.iter().filter(|m| m.is_pairing() && members.contains(m.left.as_str())) {
                played.push((m.left.clone(), m.right.clone()));
                *blue.entry(m.left.clone()).or_default() += 1;
                seen.insert(m.left.clone());
                seen.insert(m.right.clone());
            }
            had_bye.extend(ranked.iter().filter(|t| !seen.contains(*t)).cloned());
        }
        let (mut pairs, _bye) = swiss_pairings(&ranked, &played, &had_bye);
        balance_sides(&mut pairs, &mut blue, week);
        schedule
            .write_pairings(&data.google, &season.spreadsheet_id, week, group.offset, &pairs)
            .await?;
        all_pairs.extend(pairs);
    }
    Ok(all_pairs)
}

/// When a team's match starts, in UTC.
pub fn match_start(data: &Data, date: NaiveDate) -> DateTime<Utc> {
    data.tz
        .from_local_datetime(&date.and_time(data.match_time))
        .earliest()
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&date.and_time(data.match_time)))
}

/// During playoffs, rosters lock `roster_lock_hours` before a team's match and stay
/// locked until that match is reported. Returns why the roster is locked, if it is.
pub async fn roster_lock(data: &Data, season: &Season, team_tag: &str) -> Result<Option<String>> {
    let Some(playoff) = season.meta.playoff.as_ref().filter(|p| !p.seeds.is_empty()) else {
        return Ok(None);
    };
    let bracket = BracketTab::load(&data.google, &season.spreadsheet_id).await?;
    let results: HashMap<String, PlayoffResult> = bracket.results(playoff);
    let Some((m, date)) = playoff.next_match_for(team_tag, &results) else {
        return Ok(None);
    };
    let start = match_start(data, date);
    let lock_from = start - Duration::hours(data.cfg.league.roster_lock_hours);
    if Utc::now() < lock_from {
        return Ok(None);
    }
    let (a, b) = playoff.sides(m, &results);
    let opponent = if a.team().is_some_and(|t| t.eq_ignore_ascii_case(team_tag)) { b } else { a };
    Ok(Some(format!(
        "Rosters are locked from {} hours before a playoff match until it is reported. \
         {team_tag}'s {} match against {} is on {}.",
        data.cfg.league.roster_lock_hours,
        playoff.rounds[m.round].name,
        opponent.label(),
        date_label(date)
    )))
}
