//! Works out a season's schedule before anything is written: pairings per group, the match
//! rows each group uses, weekly dates and the playoff size. `/generatematches` writes the result.

use super::calendar::Calendar;
use super::pairing::{balance_round_robin, balance_sides, default_swiss_rounds, round_robin, swiss_first_round, Pair};
use super::playoffs::default_qualifiers;
use super::Format;
use crate::season::GroupRows;
use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate};
use std::collections::HashMap;

/// What a season asks for. `groups` holds each group's letter and team tags in sheet order.
pub struct PlanRequest<'a> {
    pub groups: &'a [(String, Vec<String>)],
    /// "Division" or "Group", for error messages.
    pub group_word: &'a str,
    pub format: Format,
    pub swiss_rounds: Option<usize>,
    pub playoff_teams: Option<usize>,
    pub start: NaiveDate,
}

#[derive(Debug, Clone)]
pub struct SchedulePlan {
    /// Per week, one entry per match row; `None` leaves the row empty.
    pub weeks: Vec<Vec<Option<Pair>>>,
    pub dates: Vec<NaiveDate>,
    pub skipped: Vec<(NaiveDate, String)>,
    /// Where each group's matches sit within a week.
    pub group_rows: Vec<GroupRows>,
    /// Match rows per week (all groups).
    pub rows: usize,
    /// Swiss rounds (also the week count for Swiss).
    pub swiss_rounds: usize,
    pub qualifiers: usize,
    /// One date per playoff round, weekly after the regular season.
    pub playoff_dates: Vec<NaiveDate>,
    pub playoff_skipped: Vec<(NaiveDate, String)>,
}

impl SchedulePlan {
    pub fn bracket_size(&self) -> usize {
        self.qualifiers.next_power_of_two()
    }
}

/// Plans the regular season and the playoff dates, or explains why it can't.
pub fn plan_season(req: &PlanRequest, calendar: &Calendar) -> Result<SchedulePlan> {
    let groups = req.groups;
    if groups.is_empty() {
        bail!("no teams are registered yet");
    }
    if let Some((letter, _)) = groups.iter().find(|(_, t)| t.len() < 2) {
        bail!("{} {letter} needs at least two teams", req.group_word);
    }
    let total_teams: usize = groups.iter().map(|(_, t)| t.len()).sum();
    let largest = groups.iter().map(|(_, t)| t.len()).max().unwrap_or(0);
    let qualifiers = req.playoff_teams.unwrap_or_else(|| default_qualifiers(total_teams));
    if qualifiers < 2 || qualifiers > total_teams {
        bail!("playoff teams must be between 2 and the number of teams ({total_teams})");
    }

    let swiss_rounds = req.swiss_rounds.unwrap_or_else(|| default_swiss_rounds(largest));
    let group_rounds: Vec<Vec<Vec<Pair>>> = groups
        .iter()
        .map(|(_, tags)| match req.format {
            Format::RoundRobin => {
                let mut rounds = round_robin(tags);
                balance_round_robin(tags, &mut rounds);
                rounds
            }
            Format::Swiss => {
                let (mut first, _bye) = swiss_first_round(tags);
                balance_sides(&mut first, &mut HashMap::new(), 0);
                let mut rounds = vec![first];
                rounds.resize(swiss_rounds, Vec::new());
                rounds
            }
        })
        .collect();
    let week_count = group_rounds.iter().map(Vec::len).max().unwrap_or(0);

    let mut group_rows = Vec::new();
    let mut offset = 0;
    for (letter, tags) in groups {
        group_rows.push(GroupRows { letter: letter.clone(), offset, count: tags.len() / 2 });
        offset += tags.len() / 2;
    }
    let rows = offset;

    let (dates, skipped) = calendar.weekly_dates(req.start, week_count);
    let last_regular = *dates.last().context("no regular-season dates")?;
    let weeks = (0..week_count)
        .map(|w| {
            let mut matches = vec![None; rows];
            for (g, rounds) in group_rounds.iter().enumerate() {
                if let Some(round) = rounds.get(w) {
                    for (i, pair) in round.iter().enumerate() {
                        matches[group_rows[g].offset + i] = Some(pair.clone());
                    }
                }
            }
            matches
        })
        .collect();

    let playoff_rounds = qualifiers.next_power_of_two().trailing_zeros() as usize;
    let (playoff_dates, playoff_skipped) = calendar.weekly_dates(last_regular + Duration::days(7), playoff_rounds);
    Ok(SchedulePlan {
        weeks,
        dates,
        skipped,
        group_rows,
        rows,
        swiss_rounds,
        qualifiers,
        playoff_dates,
        playoff_skipped,
    })
}
