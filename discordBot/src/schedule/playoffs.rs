//! Single-elimination playoff brackets: size, seeding, and working out who plays whom
//! from the results so far.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::standings::TeamStats;

/// Default number of playoff teams for a league of `teams` teams.
pub fn default_qualifiers(teams: usize) -> usize {
    let k = match teams {
        0..=5 => 4,
        6..=9 => 6,
        10..=12 => 8,
        _ => 12,
    };
    k.min(teams)
}

/// Bracket slot order for a bracket of `size` (a power of two): seed pairs in the first
/// round are `(order[0], order[1])`, `(order[2], order[3])`, … so that 1 meets 2 last.
pub fn seed_order(size: usize) -> Vec<usize> {
    let mut order = vec![1usize];
    let mut n = 1;
    while n < size {
        n *= 2;
        order = order.iter().flat_map(|&s| [s, n + 1 - s]).collect();
    }
    order
}

/// Where to draw each match: rows from the top of the bracket, by round and index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketShape {
    /// First-round byes have a row too, but aren't drawn (see [`PlayoffMeta::is_bye_match`]).
    pub rows: Vec<Vec<usize>>,
    /// Rows the whole bracket takes.
    pub height: usize,
}

/// Lays a bracket out as a sideways V: outer matches first, narrowing to the final.
///
/// With at most two matches drawn per round (up to 6 teams) the sides are straight. Bigger
/// brackets are a tree, each match halfway between its two feeders. When one feeder is a bye,
/// the other is drawn on the outer side, so the shape stays symmetric.
pub fn bracket_shape(qualifiers: usize) -> BracketShape {
    let size = qualifiers.next_power_of_two().max(2);
    let rounds = size.trailing_zeros() as usize;
    let first_round_drawn = qualifiers.saturating_sub(size / 2);
    if size <= 4 || (size == 8 && first_round_drawn <= 2) {
        let center = 2 * (rounds - 1);
        let rows = (0..rounds)
            .map(|r| {
                let count = size >> (r + 1);
                let off = 2 * (rounds - 1 - r);
                (0..count).map(|j| if 2 * j < count { center - off } else { center + off }).collect()
            })
            .collect();
        return BracketShape { rows, height: 2 * center + 1 };
    }
    let order = seed_order(size);
    let drawn = |j: usize| order[2 * j].max(order[2 * j + 1]) <= qualifiers;
    let rows = (0..rounds)
        .map(|r| {
            (0..size >> (r + 1))
                .map(|j| {
                    // The upper match of a pair draws its feeder above it, the lower one below.
                    let swap = r == 0 && drawn(j) != drawn(j ^ 1) && drawn(j) == ((j / 2 % 2 == 0) == (j % 2 == 1));
                    let slot = if swap { j ^ 1 } else { j };
                    (1 << (r + 1)) * slot + (1 << r) - 1
                })
                .collect()
        })
        .collect();
    BracketShape { rows, height: size - 1 }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SlotRef {
    Seed(usize),
    Winner(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BracketMatch {
    pub id: String,
    pub round: usize,
    pub index: usize,
    pub a: SlotRef,
    pub b: SlotRef,
    /// Cell on the Playoff Bracket tab (0-based).
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundMeta {
    pub name: String,
    pub date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayoffMeta {
    pub qualifiers: usize,
    pub bracket_size: usize,
    pub best_of: u32,
    pub rounds: Vec<RoundMeta>,
    pub matches: Vec<BracketMatch>,
    /// Team tags by seed, filled in once the regular season is over.
    #[serde(default)]
    pub seeds: Vec<String>,
}

/// Builds an empty bracket for `qualifiers` teams. `dates` must have one date per round.
/// `cell` maps (round, index within round) to the tab cell for that match.
pub fn build_bracket(
    qualifiers: usize,
    best_of: u32,
    dates: &[NaiveDate],
    cell: impl Fn(usize, usize) -> (usize, usize),
) -> PlayoffMeta {
    let size = qualifiers.next_power_of_two().max(2);
    let rounds_count = size.trailing_zeros() as usize;
    let order = seed_order(size);
    let mut matches = Vec::new();
    for r in 0..rounds_count {
        let count = size >> (r + 1);
        for j in 0..count {
            let (a, b) = if r == 0 {
                (SlotRef::Seed(order[2 * j]), SlotRef::Seed(order[2 * j + 1]))
            } else {
                (
                    SlotRef::Winner(match_id(r - 1, 2 * j)),
                    SlotRef::Winner(match_id(r - 1, 2 * j + 1)),
                )
            };
            let (row, col) = cell(r, j);
            matches.push(BracketMatch {
                id: match_id(r, j),
                round: r,
                index: j,
                a,
                b,
                row,
                col,
            });
        }
    }
    let rounds = (0..rounds_count)
        .map(|r| RoundMeta {
            name: round_name(r, size, qualifiers, best_of),
            date: dates[r],
        })
        .collect();
    PlayoffMeta {
        qualifiers,
        bracket_size: size,
        best_of,
        rounds,
        matches,
        seeds: Vec::new(),
    }
}

pub fn match_id(round: usize, index: usize) -> String {
    format!("R{round}M{index}")
}

fn round_name(round: usize, size: usize, qualifiers: usize, best_of: u32) -> String {
    let matches = size >> (round + 1);
    let name = match matches {
        1 => "Finals".to_string(),
        2 => "Semifinals".to_string(),
        4 => "Quarterfinals".to_string(),
        _ if round == 0 => format!("Round of {qualifiers}"),
        _ => format!("Round of {}", size >> round),
    };
    format!("{name} (BO{best_of})")
}

/// Seeds for one group or several. `groups` holds each group's standings, best first.
/// With several groups, every group's winner is seeded ahead of every runner-up, and
/// so on; within a placement, better records seed higher.
pub fn seed_teams(groups: &[Vec<TeamStats>], qualifiers: usize) -> Vec<String> {
    if groups.len() == 1 {
        return groups[0].iter().take(qualifiers).map(|s| s.tag.clone()).collect();
    }
    let mut seeds = Vec::new();
    let max_len = groups.iter().map(Vec::len).max().unwrap_or(0);
    for place in 0..max_len {
        let mut tier: Vec<(usize, &TeamStats)> = groups
            .iter()
            .enumerate()
            .filter_map(|(g, standings)| standings.get(place).map(|s| (g, s)))
            .collect();
        tier.sort_by(|(ga, a), (gb, b)| {
            b.wins
                .cmp(&a.wins)
                .then(a.losses.cmp(&b.losses))
                .then(b.game_diff().cmp(&a.game_diff()))
                .then(ga.cmp(gb))
        });
        for (_, s) in tier {
            if seeds.len() < qualifiers {
                seeds.push(s.tag.clone());
            }
        }
    }
    seeds
}

/// One side of a bracket match as currently known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    Team(String),
    Bye,
    /// Not decided yet; the text is what the sheet shows, e.g. "#3 Seed" or "TBD".
    Pending(String),
}

impl Side {
    pub fn label(&self) -> String {
        match self {
            Side::Team(t) => t.clone(),
            Side::Bye => "BYE".into(),
            Side::Pending(p) => p.clone(),
        }
    }

    pub fn team(&self) -> Option<&str> {
        match self {
            Side::Team(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayoffResult {
    pub winner: String,
    pub loser: String,
    pub winner_games: u32,
    pub loser_games: u32,
}

impl PlayoffResult {
    /// The text written in the bracket cell, e.g. `TF 3-2 RFO`.
    pub fn cell_text(&self) -> String {
        format!("{} {}-{} {}", self.winner, self.winner_games, self.loser_games, self.loser)
    }

    /// Parses `TF 3-2 RFO`.
    pub fn parse(text: &str) -> Option<Self> {
        let re = regex::Regex::new(r"^\s*(\S+)\s+(\d+)\s*-\s*(\d+)\s+(\S+)\s*$").ok()?;
        let c = re.captures(text)?;
        let (a, ag, bg, b) = (c[1].to_string(), c[2].parse().ok()?, c[3].parse().ok()?, c[4].to_string());
        Some(if ag >= bg {
            Self { winner: a, loser: b, winner_games: ag, loser_games: bg }
        } else {
            Self { winner: b, loser: a, winner_games: bg, loser_games: ag }
        })
    }
}

impl PlayoffMeta {
    pub fn resolve_slot(&self, slot: &SlotRef, results: &HashMap<String, PlayoffResult>) -> Side {
        match slot {
            SlotRef::Seed(n) if *n > self.qualifiers => Side::Bye,
            SlotRef::Seed(n) => match self.seeds.get(n - 1) {
                Some(tag) => Side::Team(tag.clone()),
                None => Side::Pending(format!("#{n} Seed")),
            },
            SlotRef::Winner(id) => {
                let Some(m) = self.matches.iter().find(|m| &m.id == id) else {
                    return Side::Pending("TBD".into());
                };
                let (a, b) = (self.resolve_slot(&m.a, results), self.resolve_slot(&m.b, results));
                match (a, b, results.get(id)) {
                    (Side::Bye, other, _) | (other, Side::Bye, _) => other,
                    (_, _, Some(r)) => Side::Team(r.winner.clone()),
                    _ => Side::Pending("TBD".into()),
                }
            }
        }
    }

    pub fn sides(&self, m: &BracketMatch, results: &HashMap<String, PlayoffResult>) -> (Side, Side) {
        (self.resolve_slot(&m.a, results), self.resolve_slot(&m.b, results))
    }

    /// A first-round pairing against a bye is not played or shown.
    pub fn is_bye_match(&self, m: &BracketMatch) -> bool {
        let bye = |s: &SlotRef| matches!(s, SlotRef::Seed(n) if *n > self.qualifiers);
        bye(&m.a) || bye(&m.b)
    }

    /// The text for a match cell.
    pub fn cell_text(&self, m: &BracketMatch, results: &HashMap<String, PlayoffResult>) -> String {
        if self.is_bye_match(m) {
            return String::new();
        }
        if let Some(r) = results.get(&m.id) {
            return r.cell_text();
        }
        let (a, b) = self.sides(m, results);
        format!("{} vs {}", a.label(), b.label())
    }

    pub fn final_match(&self) -> Option<&BracketMatch> {
        self.matches.iter().max_by_key(|m| m.round)
    }

    /// The team's next unreported match, with its round date.
    pub fn next_match_for(
        &self,
        team: &str,
        results: &HashMap<String, PlayoffResult>,
    ) -> Option<(&BracketMatch, NaiveDate)> {
        self.matches
            .iter()
            .filter(|m| !self.is_bye_match(m) && !results.contains_key(&m.id))
            .find(|m| {
                let (a, b) = self.sides(m, results);
                a.team().is_some_and(|t| t.eq_ignore_ascii_case(team))
                    || b.team().is_some_and(|t| t.eq_ignore_ascii_case(team))
            })
            .map(|m| (m, self.rounds[m.round].date))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn stats(tag: &str, w: u32, l: u32) -> TeamStats {
        TeamStats { tag: tag.into(), wins: w, losses: l, games_won: w * 2, games_lost: l * 2 }
    }

    #[test]
    fn qualifier_table() {
        assert_eq!(default_qualifiers(4), 4);
        assert_eq!(default_qualifiers(5), 4);
        assert_eq!(default_qualifiers(8), 6);
        assert_eq!(default_qualifiers(10), 8);
        assert_eq!(default_qualifiers(13), 12);
        assert_eq!(default_qualifiers(3), 3);
    }

    #[test]
    fn seed_order_for_eight() {
        assert_eq!(seed_order(8), vec![1, 8, 4, 5, 2, 7, 3, 6]);
        assert_eq!(seed_order(4), vec![1, 4, 2, 3]);
    }

    #[test]
    fn bracket_is_a_v() {
        // Rows of the matches that are drawn, by round.
        let drawn = |q: usize| -> Vec<Vec<usize>> {
            let shape = bracket_shape(q);
            let meta = build_bracket(q, 5, &[ymd(11, 7); 6], |r, j| (shape.rows[r][j], r));
            let of = |r| meta.matches.iter().filter(|m| m.round == r && !meta.is_bye_match(m)).map(|m| m.row).collect();
            (0..meta.rounds.len()).map(of).collect()
        };
        assert_eq!(drawn(4), [vec![0, 4], vec![2]]);
        assert_eq!(drawn(6), [vec![0, 8], vec![2, 6], vec![4]]);
        assert_eq!(drawn(8), [vec![0, 2, 4, 6], vec![1, 5], vec![3]]);
        assert_eq!(drawn(12), [vec![0, 6, 8, 14], vec![1, 5, 9, 13], vec![3, 11], vec![7]]);

        for q in 2..=32 {
            let (shape, rounds) = (bracket_shape(q), drawn(q));
            for (r, rows) in rounds.iter().enumerate() {
                assert!(rows.is_sorted_by(|a, b| a < b), "{q} teams, round {r}: {rows:?}");
                assert!(rows.iter().all(|&row| row < shape.height), "{q} teams, round {r}: {rows:?}");
                // With a symmetric number of byes the picture is the same upside down.
                if q.is_multiple_of(2) && (q.is_power_of_two() || q == 6 || q == 12 || q == 24) {
                    let mut flipped: Vec<_> = rows.iter().map(|row| shape.height - 1 - row).collect();
                    flipped.reverse();
                    assert_eq!(rows, &flipped, "{q} teams, round {r}");
                }
            }
        }
    }

    #[test]
    fn six_team_bracket_like_fall_2026() {
        let dates = [ymd(11, 7), ymd(11, 14), ymd(11, 21)];
        let mut meta = build_bracket(6, 5, &dates, |r, j| (j, r));
        assert_eq!(meta.bracket_size, 8);
        assert_eq!(meta.rounds[0].name, "Quarterfinals (BO5)");
        assert_eq!(meta.rounds[2].name, "Finals (BO5)");
        meta.seeds = ["GGS", "CBT", "TF", "RWZ", "BARN", "RFO"].iter().map(|s| s.to_string()).collect();

        let mut results = HashMap::new();
        // Seeds 1 and 2 have byes; quarterfinals are 4v5 and 3v6.
        let qf: Vec<String> = meta
            .matches
            .iter()
            .filter(|m| m.round == 0 && !meta.is_bye_match(m))
            .map(|m| meta.cell_text(m, &results))
            .collect();
        assert_eq!(qf, vec!["RWZ vs BARN", "TF vs RFO"]);

        let semi = meta.matches.iter().find(|m| m.id == "R1M0").unwrap();
        assert_eq!(meta.cell_text(semi, &results), "GGS vs TBD");

        results.insert("R0M1".into(), PlayoffResult::parse("RWZ 3-0 BARN").unwrap());
        results.insert("R0M3".into(), PlayoffResult::parse("TF 3-2 RFO").unwrap());
        assert_eq!(meta.cell_text(semi, &results), "GGS vs RWZ");
        assert_eq!(meta.next_match_for("rwz", &results).unwrap().0.id, "R1M0");
        assert_eq!(meta.next_match_for("CBT", &results).unwrap().1, ymd(11, 14));
    }

    #[test]
    fn twelve_team_bracket_names() {
        let dates = [ymd(11, 1), ymd(11, 8), ymd(11, 15), ymd(11, 22)];
        let meta = build_bracket(12, 5, &dates, |r, j| (j, r));
        assert_eq!(meta.bracket_size, 16);
        assert_eq!(meta.rounds[0].name, "Round of 12 (BO5)");
        assert_eq!(meta.rounds[1].name, "Quarterfinals (BO5)");
        assert_eq!(meta.matches.iter().filter(|m| meta.is_bye_match(m)).count(), 4);
    }

    #[test]
    fn group_seeding_like_mythical() {
        let a = vec![stats("KHAN", 3, 1), stats("CRAB", 3, 1), stats("EORB", 2, 2), stats("UAFS", 1, 3)];
        let b = vec![stats("FS", 4, 0), stats("XSV", 3, 1), stats("TBRY", 2, 2), stats("TMG", 1, 3)];
        let seeds = seed_teams(&[a, b], 6);
        assert_eq!(seeds, vec!["FS", "KHAN", "CRAB", "XSV", "EORB", "TBRY"]);
        // 3v6 = CRAB vs TBRY and 4v5 = XSV vs EORB, the same quarterfinals as the real sheet.
    }

    #[test]
    fn parse_result_either_order() {
        let r = PlayoffResult::parse("RFO 2-3 TF").unwrap();
        assert_eq!(r.winner, "TF");
        assert_eq!(r.cell_text(), "TF 3-2 RFO");
        assert!(PlayoffResult::parse("GGS vs TBD").is_none());
    }
}
