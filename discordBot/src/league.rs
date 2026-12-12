//! Season operations used by several commands: standings, Swiss rounds, seeding,
//! roster locks.

use crate::commands::Data;
use crate::schedule::pairing::next_swiss_round;
use crate::schedule::playoffs::{seed_teams, PlayoffResult};
use crate::schedule::standings::{compute_stats, rank, SeriesResult, TeamStats};
use crate::schedule::Format;
use crate::season::Season;
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::ScheduleTab;
use crate::sheet::teams::TeamsTab;
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use std::collections::HashMap;

pub fn date_label(d: NaiveDate) -> String {
    d.format("%B %-d").to_string()
}

/// Every team's record worked out from the Weekly Schedule.
pub struct Standings {
    /// Tag, wins and losses of every team.
    pub records: Vec<(String, u32, u32)>,
    /// Each group's tags, best first.
    pub orders: Vec<(String, Vec<String>)>,
    /// Groups of teams the tiebreakers could not separate.
    pub ties: Vec<Vec<String>>,
    /// Teams whose W/L on the sheet was different, e.g. "GGS 1-2 → 2-2".
    pub changes: Vec<String>,
    /// Scores on the schedule that could not be counted, and why.
    pub skipped: Vec<String>,
}

/// The schedule's results, with tags spelled as on the Teams tab (hand-typed ones may differ in case).
fn team_results(teams: &TeamsTab, schedule: &ScheduleTab) -> Vec<SeriesResult> {
    let mut results = schedule.results();
    for r in &mut results {
        for tag in [&mut r.winner, &mut r.loser] {
            if let Some(t) = teams.find_tag(tag) {
                *tag = t.tag.clone();
            }
        }
    }
    results
}

pub fn compute_standings(teams: &TeamsTab, schedule: &ScheduleTab) -> Standings {
    let results = team_results(teams, schedule);
    let mut out =
        Standings { records: Vec::new(), orders: Vec::new(), ties: Vec::new(), changes: Vec::new(), skipped: Vec::new() };
    for group in teams.active_groups() {
        let tags: Vec<String> = teams.teams_in_group(&group.letter).iter().map(|t| t.tag.clone()).collect();
        let ranking = rank(&tags, &results);
        out.records.extend(ranking.order.iter().map(|s| (s.tag.clone(), s.wins, s.losses)));
        out.orders.push((group.letter.clone(), ranking.order.iter().map(|s| s.tag.clone()).collect()));
        out.ties.extend(ranking.unresolved);
    }
    for (tag, w, l) in &out.records {
        let Some(t) = teams.find_tag(tag) else { continue };
        if (t.wins, t.losses) != (Some(*w), Some(*l)) {
            let old = |n: Option<u32>| n.map_or("?".to_string(), |n| n.to_string());
            out.changes.push(format!("{tag} {}-{} → {w}-{l}", old(t.wins), old(t.losses)));
        }
    }
    for (i, week) in schedule.weeks.iter().enumerate() {
        for m in &week.matches {
            let name = format!("Week {}, {} vs {}", i + 1, or_blank(&m.left), or_blank(&m.right));
            if let Some(why) = m.score_problem() {
                out.skipped.push(format!("{name}: {why}"));
            } else if m.is_reported() {
                for tag in [&m.left, &m.right].into_iter().filter(|t| teams.find_tag(t).is_none()) {
                    out.skipped.push(format!("{name}: {tag} isn't on the Teams tab (the other team's result counts)"));
                }
            }
        }
    }
    out
}

fn or_blank(tag: &str) -> &str {
    if tag.is_empty() {
        "(blank)"
    } else {
        tag
    }
}

/// Recomputes W/L from the schedule, writes it and reorders each group by standings.
pub async fn refresh_standings(data: &Data, season: &Season) -> Result<Standings> {
    let id = &season.spreadsheet_id;
    let teams = TeamsTab::load(&data.google, id, &data.cfg.league.region).await?;
    let schedule = ScheduleTab::load(&data.google, id, season.meta.match_rows).await?;
    let standings = compute_standings(&teams, &schedule);
    data.google
        .batch_update(id, teams.standings_requests(&standings.records, &standings.orders))
        .await?;
    Ok(standings)
}

/// Standings per group in current sheet order (which is the ranking once refreshed,
/// or the admin's own order if they rearranged rows).
async fn group_standings(data: &Data, season: &Season) -> Result<Vec<(String, Vec<TeamStats>)>> {
    let id = &season.spreadsheet_id;
    let teams = TeamsTab::load(&data.google, id, &data.cfg.league.region).await?;
    let schedule = ScheduleTab::load(&data.google, id, season.meta.match_rows).await?;
    let results = team_results(&teams, &schedule);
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
    let earlier: Vec<Vec<(String, String)>> = schedule
        .weeks
        .iter()
        .take(week)
        .map(|w| w.matches.iter().filter(|m| m.is_pairing()).map(|m| (m.left.clone(), m.right.clone())).collect())
        .collect();
    for group in &season.meta.group_rows {
        let ranked: Vec<String> = teams.teams_in_group(&group.letter).iter().map(|t| t.tag.clone()).collect();
        let pairs = next_swiss_round(&ranked, &earlier, week);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::sheets::{CellView, Grid, SheetProps};
    use crate::sheet::teams::sample::teams_grid;

    /// Teams A–D (all 0-0 on the sheet) and a schedule of weeks holding `[left, score, score, right]`.
    fn sheets(weeks: &[&[[&str; 4]]]) -> (TeamsTab, ScheduleTab) {
        let team = |t: &str| (t.to_string(), 1);
        let teams = TeamsTab::parse(&teams_grid(&[("A", vec![team("A"), team("B"), team("C"), team("D")])]), "na").unwrap();
        let cell = |t: &str| CellView { text: t.into(), ..Default::default() };
        let rows = weeks.iter().map(|w| w.len()).max().unwrap();
        let mut grid = vec![vec![cell(""); 1 + 5 * weeks.len()]; 2 + rows];
        for (k, week) in weeks.iter().enumerate() {
            let col = 1 + 5 * k;
            grid[0][col] = cell(&format!("Week {}", k + 1));
            for (i, m) in week.iter().enumerate() {
                for (o, t) in m.iter().enumerate() {
                    grid[2 + i][col + o] = cell(t);
                }
            }
        }
        let props = SheetProps { sheet_id: 1, row_count: grid.len(), col_count: grid[0].len() };
        (teams, ScheduleTab::parse(&Grid { props, rows: grid }, Some(rows)).unwrap())
    }

    #[test]
    fn records_come_from_hand_typed_scores() {
        // "d" is typed in lower case; the last match isn't played yet.
        let (teams, schedule) = sheets(&[&[["A", "0", "2", "B"], ["C", "1", "2", "d"]], &[["A", "2", "1", "C"], ["B", "", "", "D"]]]);
        let s = compute_standings(&teams, &schedule);
        let record = |tag: &str| s.records.iter().find(|r| r.0 == tag).map(|r| (r.1, r.2)).unwrap();
        assert_eq!([record("A"), record("B"), record("C"), record("D")], [(1, 1), (1, 0), (0, 2), (1, 0)]);
        assert_eq!(s.orders, [("A".to_string(), ["B", "D", "A", "C"].map(String::from).to_vec())]);
        assert_eq!(s.changes, ["B 0-0 → 1-0", "D 0-0 → 1-0", "A 0-0 → 1-1", "C 0-0 → 0-2"]);
        assert!(s.skipped.is_empty(), "{:?}", s.skipped);
    }

    #[test]
    fn nothing_changes_when_records_match() {
        let (teams, schedule) = sheets(&[&[["A", "", "", "B"], ["C", "", "", "D"]]]);
        let s = compute_standings(&teams, &schedule);
        assert!(s.changes.is_empty() && s.skipped.is_empty());
    }

    #[test]
    fn scores_that_cannot_count_are_listed() {
        let (teams, schedule) = sheets(&[
            &[["A", "2", "", "B"], ["C", "1", "1", "D"]],
            &[["A", "FF", "2", "C"], ["B", "2", "0", ""]],
            &[["A", "2", "0", "TYPO"], ["", "", "", ""]],
        ]);
        let s = compute_standings(&teams, &schedule);
        assert_eq!(
            s.skipped,
            [
                "Week 1, A vs B: only one side has a score",
                "Week 1, C vs D: the score is level",
                "Week 2, A vs C: a score isn't a whole number",
                "Week 2, B vs (blank): a team is missing",
                "Week 3, A vs TYPO: TYPO isn't on the Teams tab (the other team's result counts)",
            ]
        );
        assert_eq!(s.changes, ["A 0-0 → 1-0"]);
    }
}
