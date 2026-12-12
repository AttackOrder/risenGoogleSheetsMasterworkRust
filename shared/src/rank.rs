//! League ranks ("Diamond 1 50 LP", "Grandmaster 926 LP") and rank caps ("Emerald 1",
//! "Master 399 LP"), with parsing and comparison.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    Iron,
    Bronze,
    Silver,
    Gold,
    Platinum,
    Emerald,
    Diamond,
    Master,
    Grandmaster,
    Challenger,
}

impl Tier {
    /// Master, Grandmaster and Challenger have no divisions.
    pub fn is_apex(self) -> bool {
        self >= Tier::Master
    }

    pub fn parse(s: &str) -> Option<Tier> {
        Some(match s.trim().to_lowercase().as_str() {
            "iron" => Tier::Iron,
            "bronze" => Tier::Bronze,
            "silver" => Tier::Silver,
            "gold" => Tier::Gold,
            "platinum" | "plat" => Tier::Platinum,
            "emerald" => Tier::Emerald,
            "diamond" => Tier::Diamond,
            "master" => Tier::Master,
            "grandmaster" | "gm" => Tier::Grandmaster,
            "challenger" | "chall" => Tier::Challenger,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Tier::Iron => "Iron",
            Tier::Bronze => "Bronze",
            Tier::Silver => "Silver",
            Tier::Gold => "Gold",
            Tier::Platinum => "Platinum",
            Tier::Emerald => "Emerald",
            Tier::Diamond => "Diamond",
            Tier::Master => "Master",
            Tier::Grandmaster => "Grandmaster",
            Tier::Challenger => "Challenger",
        }
    }
}

/// A rank. `division` is 1–4 (1 is highest) below Master, 0 for Master and above.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rank {
    pub tier: Tier,
    pub division: u8,
    pub lp: u32,
}

impl Rank {
    pub fn new(tier: Tier, division: u8, lp: u32) -> Self {
        Self { tier, division: if tier.is_apex() { 0 } else { division }, lp }
    }

    /// Tier and division as one comparable number; LP not included.
    fn step(&self) -> (Tier, u8) {
        (self.tier, if self.tier.is_apex() { 0 } else { 5 - self.division })
    }

    /// Parses "Diamond 1", "Diamond 1 50 LP", "Master 399", "Master 399 LP",
    /// "Grandmaster 926", "Plat 1". Divisions may be digits or I–IV.
    pub fn parse(text: &str) -> Option<Rank> {
        let cleaned = text.replace(',', "");
        let mut words = cleaned.split_whitespace().filter(|w| !w.eq_ignore_ascii_case("lp"));
        let tier = Tier::parse(words.next()?)?;
        let rest: Vec<&str> = words.collect();
        let roman = |w: &str| match w.to_uppercase().as_str() {
            "I" => Some(1),
            "II" => Some(2),
            "III" => Some(3),
            "IV" => Some(4),
            _ => None,
        };
        if tier.is_apex() {
            let lp = match rest.first() {
                Some(w) => w.parse().ok()?,
                None => 0,
            };
            return (rest.len() <= 1).then(|| Rank::new(tier, 0, lp));
        }
        let first = rest.first()?;
        let division: u8 = first.parse().ok().or_else(|| roman(first))?;
        if !(1..=4).contains(&division) {
            return None;
        }
        let lp = match rest.get(1) {
            Some(w) => w.parse().ok()?,
            None => 0,
        };
        (rest.len() <= 2).then(|| Rank::new(tier, division, lp))
    }
}

impl Ord for Rank {
    fn cmp(&self, other: &Self) -> Ordering {
        self.step().cmp(&other.step()).then(self.lp.cmp(&other.lp))
    }
}

impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tier.is_apex() {
            write!(f, "{} {} LP", self.tier.name(), self.lp)
        } else {
            write!(f, "{} {} {} LP", self.tier.name(), self.division, self.lp)
        }
    }
}

/// The highest rank a tournament allows. Without `lp`, any LP in the cap's division is
/// allowed ("Emerald 1"); with it, LP above it is over the cap ("Master 399 LP").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankCap {
    pub tier: Tier,
    pub division: u8,
    #[serde(default)]
    pub lp: Option<u32>,
}

impl RankCap {
    /// Parses "Platinum 1", "Emerald 1", "Master 399 LP", "Master" (any Master LP).
    pub fn parse(text: &str) -> Option<RankCap> {
        let rank = Rank::parse(text)?;
        let has_lp = if rank.tier.is_apex() {
            text.split_whitespace().nth(1).is_some()
        } else {
            text.split_whitespace().nth(2).is_some()
        };
        Some(RankCap { tier: rank.tier, division: rank.division, lp: has_lp.then_some(rank.lp) })
    }

    /// Whether `rank` is at or below the cap.
    pub fn allows(&self, rank: &Rank) -> bool {
        let cap = Rank::new(self.tier, self.division, self.lp.unwrap_or(0));
        match rank.step().cmp(&cap.step()) {
            Ordering::Less => true,
            Ordering::Greater => false,
            Ordering::Equal => self.lp.is_none_or(|max| rank.lp <= max),
        }
    }
}

impl fmt::Display for RankCap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.tier.is_apex(), self.lp) {
            (true, Some(lp)) => write!(f, "{} {lp} LP", self.tier.name()),
            (true, None) => write!(f, "{}", self.tier.name()),
            (false, Some(lp)) => write!(f, "{} {} {lp} LP", self.tier.name(), self.division),
            (false, None) => write!(f, "{} {}", self.tier.name(), self.division),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Rank {
        Rank::parse(s).unwrap_or_else(|| panic!("parse {s}"))
    }

    #[test]
    fn parses_ranks() {
        assert_eq!(r("Diamond 1"), Rank::new(Tier::Diamond, 1, 0));
        assert_eq!(r("Emerald 4 83 LP"), Rank::new(Tier::Emerald, 4, 83));
        assert_eq!(r("Grandmaster 926"), Rank::new(Tier::Grandmaster, 0, 926));
        assert_eq!(r("Challenger 3,879 LP"), Rank::new(Tier::Challenger, 0, 3879));
        assert_eq!(r("Plat II"), Rank::new(Tier::Platinum, 2, 0));
        assert!(Rank::parse("Unranked").is_none());
        assert!(Rank::parse("Gold").is_none());
        assert!(Rank::parse("Gold 5").is_none());
    }

    #[test]
    fn orders_ranks() {
        assert!(r("Emerald 1 99") < r("Diamond 4 0"));
        assert!(r("Diamond 4") < r("Diamond 1"));
        assert!(r("Diamond 1 99") < r("Master 0"));
        assert!(r("Master 900") < r("Grandmaster 200"));
        assert!(r("Gold 2 10") < r("Gold 2 50"));
        assert_eq!(r("Diamond 2 50 LP").to_string(), "Diamond 2 50 LP");
        assert_eq!(r("Master 12").to_string(), "Master 12 LP");
    }

    #[test]
    fn caps() {
        let emerald = RankCap::parse("Emerald 1").unwrap();
        assert!(emerald.allows(&r("Emerald 1 99")));
        assert!(emerald.allows(&r("Platinum 1 50")));
        assert!(!emerald.allows(&r("Diamond 4 0")));

        let plat = RankCap::parse("Platinum 1").unwrap();
        assert!(!plat.allows(&r("Emerald 4 0")));

        let divine = RankCap::parse("Master 399 LP").unwrap();
        assert_eq!(divine.lp, Some(399));
        assert!(divine.allows(&r("Master 399")));
        assert!(divine.allows(&r("Diamond 1 99")));
        assert!(!divine.allows(&r("Master 400")));
        assert!(!divine.allows(&r("Grandmaster 0")));

        let any_master = RankCap::parse("Master").unwrap();
        assert_eq!(any_master.lp, None);
        assert!(any_master.allows(&r("Master 1500")));
        assert!(!any_master.allows(&r("Grandmaster 300")));
        assert_eq!(divine.to_string(), "Master 399 LP");
        assert_eq!(emerald.to_string(), "Emerald 1");
    }
}
