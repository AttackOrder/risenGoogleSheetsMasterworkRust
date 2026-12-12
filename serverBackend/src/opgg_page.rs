//! Reads op.gg pages from their visible text (`document.body.innerText`). Plain functions,
//! so they can be tested against captured page text.
//!
//! Profile page, Ranked Solo/Duo box (ranked account):
//! ```text
//! Ranked Solo/Duo
//! Challenger            <- current rank
//! 3,817 LP
//! 910W 697L
//! Win rate 57%
//! Challenger            <- this season's peak ("Top tier")
//! 3,879 LP
//! Top tier
//! Season    Tier    LP      <- past seasons, if any
//! S2025
//! Grandmaster
//!     926
//! ...
//! Ranked Flex
//! ```
//! An account without solo rank shows `Ranked Solo/Duo` then `Unranked`.
//!
//! Champions page filtered to Ranked Solo/Duo and one season: a table whose first row is
//! `All champions` then `369W` / `298L`, or "No matches recorded yet."

use regex::Regex;
use risen_shared::rank::Rank;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// What the profile page says about solo queue.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    /// The season op.gg is showing as current, e.g. 2026.
    pub current_season: Option<u16>,
    /// Current solo rank; `None` when unranked.
    pub current: Option<Rank>,
    /// The current season's peak ("Top tier").
    pub season_top: Option<Rank>,
    /// Past seasons' ranks by year (op.gg's season entry; the highest when a year had splits).
    pub past: BTreeMap<u16, Rank>,
}

const TIERS: &str = "Iron|Bronze|Silver|Gold|Platinum|Emerald|Diamond|Master|Grandmaster|Challenger";

static SOLO_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\nRanked Solo/Duo\n(?:Unranked|(?:{TIERS}))")).unwrap());
static SOLO_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n(?:Ranked Flex|Ranked 5s)\n").unwrap());
static RANK_LINES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^((?:{TIERS})(?: [1-4])?)\n([\d,]+) LP")).unwrap());
static TOP_TIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\n((?:{TIERS})(?: [1-4])?)\n([\d,]+) LP\nTop tier")).unwrap());
static PAST_ROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"S(\d{{4}})(?: S\d)?\s*\n((?:{TIERS})(?: [1-4])?)\n\s*([\d,]+)")).unwrap());
static CURRENT_SEASON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bS(\d{4}) (?:play style|most-played champions)").unwrap());
static ALL_CHAMPIONS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"All champions\s*\n\s*([\d,]+)W\s*\n\s*([\d,]+)L").unwrap());
static SEASON_OPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Season (\d{4})(?: S\d)?$").unwrap());

fn rank_of(tier_line: &str, lp: &str) -> Option<Rank> {
    Rank::parse(&format!("{tier_line} {}", lp.replace(',', "")))
}

/// Parses the profile page. `None` when the Ranked Solo/Duo box isn't there.
pub fn parse_profile(text: &str) -> Option<Profile> {
    let start = SOLO_START.find(text)?.start() + "\nRanked Solo/Duo\n".len();
    let rest = &text[start..];
    let section = match SOLO_END.find(rest) {
        Some(m) => &rest[..m.start()],
        None => rest,
    };
    let current = RANK_LINES.captures(section).and_then(|c| rank_of(&c[1], &c[2]));
    let season_top = TOP_TIER.captures(section).and_then(|c| rank_of(&c[1], &c[2]));
    let mut past: BTreeMap<u16, Rank> = BTreeMap::new();
    for c in PAST_ROW.captures_iter(section) {
        let (Ok(year), Some(rank)) = (c[1].parse::<u16>(), rank_of(&c[2], &c[3])) else { continue };
        let entry = past.entry(year).or_insert(rank);
        *entry = (*entry).max(rank);
    }
    let current_season = CURRENT_SEASON.captures(text).and_then(|c| c[1].parse().ok());
    Some(Profile { current_season, current, season_top, past })
}

/// Solo queue games on a champions page: `Some(0)` for "No matches recorded yet.", `None`
/// when the page isn't recognised (not loaded yet, or op.gg changed its layout).
pub fn parse_season_games(text: &str) -> Option<u32> {
    if let Some(c) = ALL_CHAMPIONS.captures(text) {
        let n = |s: &str| s.replace(',', "").parse::<u32>().ok();
        return Some(n(&c[1])? + n(&c[2])?);
    }
    text.contains("No matches recorded yet").then_some(0)
}

/// op.gg's season ids from the season dropdown's (value, label) pairs, by year. A year
/// split into several seasons ("Season 2024 S1"…) has several ids.
pub fn season_ids(options: &[(String, String)]) -> BTreeMap<u16, Vec<String>> {
    let mut out: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for (value, label) in options {
        if let Some(c) = SEASON_OPTION.captures(label.trim()) {
            if let Ok(year) = c[1].parse() {
                out.entry(year).or_default().push(value.clone());
            }
        }
    }
    out
}

/// op.gg's "no such summoner" page.
pub fn is_not_found(text: &str) -> bool {
    text.contains("No search results for")
}

/// A bot check (e.g. Cloudflare) instead of the page.
pub fn is_challenge(title: &str, text: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("just a moment") || t.contains("attention required")
        || text.contains("Verify you are human")
        || text.contains("Checking your browser")
        || text.contains("needs to review the security of your connection")
}

#[cfg(test)]
mod tests {
    use super::*;
    use risen_shared::rank::Tier;

    // Captured from op.gg (Dec 2026), trimmed.
    const RANKED: &str = "Stats\nLeague of Legends\n...\nAll\nRanked Solo/Duo\nRanked Flex\nRanked 5s\nNormal\nARAM\n\
Featured\nAll\nS2026\n2000+ OP Summoner\nRanked Solo/Duo\nChallenger\n3,817 LP\n910W 697L\nWin rate 57%\nChallenger\n\
3,879 LP\nTop tier\nSeason\tTier\tLP\nS2025\t\nGrandmaster\n\t926\nS2024 S3\t\nChallenger\n\t1,180\nS2024 S2\t\n\
Challenger\n\t1,269\nS2024 S1\t\nDiamond 1\n\t50\nS2023 S2\t\nChallenger\n\t1,443\nView all season tiers\nRanked Flex\n\
Emerald 2\n35 LP\n7W 6L\nWin rate 54%\nEmerald 2\n55 LP\nTop tier\nSeason\tTier\tLP\nS2025\t\nEmerald 4\n\t65\n\
Ranked 5s\nMaster\n50 LP\n8W 1L\nWin rate 89%\nS2026 play style\nRole share\n";

    const NEW_ACCOUNT: &str = "Featured\nAll\nRanked Solo/Duo\nDiamond 2\n41 LP\n132W 55L\nWin rate 71%\nDiamond 1\n\
12 LP\nTop tier\nRanked Flex\nUnranked\nRanked 5s\nUnranked\nS2026 play style\n";

    const UNRANKED: &str = "Featured\nAll\nRanked Solo/Duo\nUnranked\nSeason\tTier\tLP\nS2025\t\nGold 3\n\t20\n\
View all season tiers\nRanked Flex\nUnranked\nS2026 most-played champions\n";

    #[test]
    fn ranked_profile() {
        let p = parse_profile(RANKED).unwrap();
        assert_eq!(p.current_season, Some(2026));
        assert_eq!(p.current, Some(Rank::new(Tier::Challenger, 0, 3817)));
        assert_eq!(p.season_top, Some(Rank::new(Tier::Challenger, 0, 3879)));
        assert_eq!(p.past[&2025], Rank::new(Tier::Grandmaster, 0, 926));
        // 2024 had three splits; the highest counts. Flex's S2025 must not leak in.
        assert_eq!(p.past[&2024], Rank::new(Tier::Challenger, 0, 1269));
        assert_eq!(p.past[&2023], Rank::new(Tier::Challenger, 0, 1443));
    }

    #[test]
    fn divisions_and_unranked() {
        let p = parse_profile(NEW_ACCOUNT).unwrap();
        assert_eq!(p.current, Some(Rank::new(Tier::Diamond, 2, 41)));
        assert_eq!(p.season_top, Some(Rank::new(Tier::Diamond, 1, 12)));
        assert!(p.past.is_empty());

        let p = parse_profile(UNRANKED).unwrap();
        assert_eq!(p.current, None);
        assert_eq!(p.season_top, None);
        assert_eq!(p.past[&2025], Rank::new(Tier::Gold, 3, 20));
        assert_eq!(p.current_season, Some(2026));

        assert!(parse_profile("Loading...").is_none());
    }

    #[test]
    fn season_games() {
        let page = "#\t\nChampion\n\tPlayed\tKDA\n-\t\nAll champions\n\t\n369W\n298L\n55%\n\t\n2.75:1\n1\t\nNidalee\n\t\n20W\n12L\n";
        assert_eq!(parse_season_games(page), Some(667));
        assert_eq!(parse_season_games("Season 2025\nMy champions\n\nNo matches recorded yet.\n"), Some(0));
        assert_eq!(parse_season_games("Loading"), None);
    }

    #[test]
    fn season_options() {
        let opts: Vec<(String, String)> = [
            ("33", "Season 2026"),
            ("31", "Season 2025"),
            ("29", "Season 2024 S3"),
            ("27", "Season 2024 S2"),
            ("11", "Season 9"),
        ]
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect();
        let ids = season_ids(&opts);
        assert_eq!(ids[&2026], vec!["33"]);
        assert_eq!(ids[&2024], vec!["29", "27"]);
        assert!(!ids.contains_key(&2027));
    }

    #[test]
    fn special_pages() {
        assert!(is_not_found("No search results for \"Doublelift#NA1\" on the North America Server (NA)."));
        assert!(is_challenge("Just a moment...", ""));
        assert!(!is_challenge("T0mio#NA1 - Summoner stats - League of Legends", RANKED));
    }
}
