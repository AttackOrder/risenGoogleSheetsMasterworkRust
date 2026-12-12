//! The `week` option of `/reportmatch`: which part of the season a match belongs to.

use std::fmt;

/// How many tiebreaker matches a season can hold.
pub const TIEBREAKERS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Regular-season week, 1-based.
    Week(usize),
    /// A playoff round, by how many matches it has: 1 = Finals, 2 = Semifinals, 4 =
    /// Quarterfinals, 8 = Round of 16…
    Playoff(usize),
    /// Tiebreaker 1–3.
    Tiebreaker(u8),
}

impl Stage {
    /// `3`, `week 3`, `quarterfinals`, `semifinals`, `finals`, `tiebreaker1`…`tiebreaker3`
    /// (also `qf`, `semis`, `final`, `tiebreaker 2`, `tb2`, `round of 16`), any case.
    pub fn parse(input: &str) -> Option<Self> {
        if input.trim_start().starts_with('-') {
            return None;
        }
        let s: String = input.to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
        if let Ok(n) = s.trim_start_matches("week").parse::<usize>() {
            return (n >= 1).then_some(Stage::Week(n));
        }
        match s.as_str() {
            "finals" | "final" | "grandfinal" | "grandfinals" => return Some(Stage::Playoff(1)),
            "semifinals" | "semifinal" | "semis" | "semi" | "sf" => return Some(Stage::Playoff(2)),
            "quarterfinals" | "quarterfinal" | "quarters" | "qf" => return Some(Stage::Playoff(4)),
            _ => {}
        }
        if let Some(n) = s.strip_prefix("roundof").and_then(|n| n.parse::<usize>().ok()) {
            return (n >= 2 && n.is_power_of_two()).then_some(Stage::Playoff(n / 2));
        }
        let n = s.strip_prefix("tiebreaker").or_else(|| s.strip_prefix("tb"))?.parse::<u8>().ok()?;
        (1..=TIEBREAKERS).contains(&n).then_some(Stage::Tiebreaker(n))
    }

    /// The playoff round name this stage stands for, as the bracket names rounds.
    pub fn playoff_round_name(matches: usize) -> String {
        match matches {
            1 => "Finals".into(),
            2 => "Semifinals".into(),
            4 => "Quarterfinals".into(),
            n => format!("Round of {}", n * 2),
        }
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stage::Week(n) => write!(f, "Week {n}"),
            Stage::Playoff(m) => f.write_str(&Stage::playoff_round_name(*m)),
            Stage::Tiebreaker(n) => write!(f, "Tiebreaker {n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stages() {
        for (input, want) in [
            ("3", Stage::Week(3)),
            (" Week 12 ", Stage::Week(12)),
            ("week3", Stage::Week(3)),
            ("Quarterfinals", Stage::Playoff(4)),
            ("qf", Stage::Playoff(4)),
            ("SEMIFINALS", Stage::Playoff(2)),
            ("semis", Stage::Playoff(2)),
            ("finals", Stage::Playoff(1)),
            ("Final", Stage::Playoff(1)),
            ("round of 16", Stage::Playoff(8)),
            ("tiebreaker1", Stage::Tiebreaker(1)),
            ("Tiebreaker 2", Stage::Tiebreaker(2)),
            ("tie-breaker3", Stage::Tiebreaker(3)),
            ("tb2", Stage::Tiebreaker(2)),
        ] {
            assert_eq!(Stage::parse(input), Some(want), "{input}");
        }
        for bad in ["0", "week 0", "tiebreaker4", "tiebreaker0", "tiebreaker", "round of 12", "playoffs", "", "-1"] {
            assert_eq!(Stage::parse(bad), None, "{bad}");
        }
        assert_eq!(Stage::Week(4).to_string(), "Week 4");
        assert_eq!(Stage::Playoff(4).to_string(), "Quarterfinals");
        assert_eq!(Stage::Playoff(8).to_string(), "Round of 16");
        assert_eq!(Stage::Tiebreaker(2).to_string(), "Tiebreaker 2");
    }
}
