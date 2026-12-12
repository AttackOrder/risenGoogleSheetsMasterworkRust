//! The `week` option of `/reportmatch`: which part of the season a match belongs to.

use std::fmt;

/// How many tiebreaker matches a season can hold.
pub const TIEBREAKERS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Regular-season week, 1-based.
    Week(usize),
    /// A playoff round, by how many matches it has: 1 = Finals, 2 = Semifinals, 4 =
    /// Quarterfinals; or `Round of N`, where N is the number of teams (`Round of 12` for a
    /// 12-team first round) or the bracket size (`Round of 16`).
    Playoff(PlayoffRound),
    /// Tiebreaker 1–3.
    Tiebreaker(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayoffRound {
    /// Matches in the round: 1, 2 or 4.
    Named(usize),
    RoundOf(usize),
}

impl PlayoffRound {
    /// Which round of a bracket this is. `round_names` are the bracket's round names without
    /// the "(BO5)" suffix; round `r` has `bracket_size >> (r + 1)` matches.
    pub fn round_index(self, round_names: &[String], bracket_size: usize) -> Option<usize> {
        let by_matches = |m: usize| (0..round_names.len()).find(|&r| bracket_size >> (r + 1) == m);
        match self {
            PlayoffRound::Named(m) => by_matches(m),
            PlayoffRound::RoundOf(n) => {
                let wanted = format!("round of {n}");
                round_names
                    .iter()
                    .position(|name| name.trim().eq_ignore_ascii_case(&wanted))
                    .or_else(|| n.is_power_of_two().then(|| by_matches(n / 2)).flatten())
            }
        }
    }
}

impl fmt::Display for PlayoffRound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlayoffRound::Named(1) => f.write_str("Finals"),
            PlayoffRound::Named(2) => f.write_str("Semifinals"),
            PlayoffRound::Named(_) => f.write_str("Quarterfinals"),
            PlayoffRound::RoundOf(n) => write!(f, "Round of {n}"),
        }
    }
}

impl Stage {
    /// `3`, `week 3`, `quarterfinals`, `semifinals`, `finals`, `round of 12`, `tiebreaker1`…
    /// `tiebreaker3` (also `qf`, `semis`, `final`, `tiebreaker 2`, `tb2`), any case.
    pub fn parse(input: &str) -> Option<Self> {
        if input.trim_start().starts_with('-') {
            return None;
        }
        let s: String = input.to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
        if let Ok(n) = s.trim_start_matches("week").parse::<usize>() {
            return (n >= 1).then_some(Stage::Week(n));
        }
        match s.as_str() {
            "finals" | "final" | "grandfinal" | "grandfinals" => return Some(Stage::Playoff(PlayoffRound::Named(1))),
            "semifinals" | "semifinal" | "semis" | "semi" | "sf" => return Some(Stage::Playoff(PlayoffRound::Named(2))),
            "quarterfinals" | "quarterfinal" | "quarters" | "qf" => return Some(Stage::Playoff(PlayoffRound::Named(4))),
            _ => {}
        }
        if let Some(n) = s.strip_prefix("roundof").and_then(|n| n.parse::<usize>().ok()) {
            return (n >= 3).then_some(Stage::Playoff(PlayoffRound::RoundOf(n)));
        }
        let n = s.strip_prefix("tiebreaker").or_else(|| s.strip_prefix("tb"))?.parse::<u8>().ok()?;
        (1..=TIEBREAKERS).contains(&n).then_some(Stage::Tiebreaker(n))
    }

}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stage::Week(n) => write!(f, "Week {n}"),
            Stage::Playoff(r) => write!(f, "{r}"),
            Stage::Tiebreaker(n) => write!(f, "Tiebreaker {n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stages() {
        use PlayoffRound::*;
        for (input, want) in [
            ("3", Stage::Week(3)),
            (" Week 12 ", Stage::Week(12)),
            ("week3", Stage::Week(3)),
            ("Quarterfinals", Stage::Playoff(Named(4))),
            ("qf", Stage::Playoff(Named(4))),
            ("SEMIFINALS", Stage::Playoff(Named(2))),
            ("semis", Stage::Playoff(Named(2))),
            ("finals", Stage::Playoff(Named(1))),
            ("Final", Stage::Playoff(Named(1))),
            ("round of 16", Stage::Playoff(RoundOf(16))),
            ("Round of 12", Stage::Playoff(RoundOf(12))),
            ("tiebreaker1", Stage::Tiebreaker(1)),
            ("Tiebreaker 2", Stage::Tiebreaker(2)),
            ("tie-breaker3", Stage::Tiebreaker(3)),
            ("tb2", Stage::Tiebreaker(2)),
        ] {
            assert_eq!(Stage::parse(input), Some(want), "{input}");
        }
        for bad in ["0", "week 0", "tiebreaker4", "tiebreaker0", "tiebreaker", "round of 2", "playoffs", "", "-1"] {
            assert_eq!(Stage::parse(bad), None, "{bad}");
        }
        assert_eq!(Stage::Week(4).to_string(), "Week 4");
        assert_eq!(Stage::Playoff(Named(4)).to_string(), "Quarterfinals");
        assert_eq!(Stage::Playoff(RoundOf(12)).to_string(), "Round of 12");
        assert_eq!(Stage::Tiebreaker(2).to_string(), "Tiebreaker 2");
    }

    #[test]
    fn finds_playoff_rounds() {
        use PlayoffRound::*;
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // 12 teams: a 16-slot bracket whose first round is called "Round of 12".
        let twelve = names(&["Round of 12", "Quarterfinals", "Semifinals", "Finals"]);
        assert_eq!(RoundOf(12).round_index(&twelve, 16), Some(0));
        assert_eq!(RoundOf(16).round_index(&twelve, 16), Some(0), "the bracket size works too");
        assert_eq!(Named(4).round_index(&twelve, 16), Some(1));
        assert_eq!(Named(1).round_index(&twelve, 16), Some(3));
        assert_eq!(RoundOf(10).round_index(&twelve, 16), None);
        // 6 teams: an 8-slot bracket starting at the quarterfinals.
        let six = names(&["Quarterfinals", "Semifinals", "Finals"]);
        assert_eq!(Named(4).round_index(&six, 8), Some(0));
        assert_eq!(RoundOf(8).round_index(&six, 8), Some(0));
        assert_eq!(RoundOf(16).round_index(&six, 8), None);
        // 4 teams: no quarterfinals.
        assert_eq!(Named(4).round_index(&names(&["Semifinals", "Finals"]), 4), None);
    }
}
