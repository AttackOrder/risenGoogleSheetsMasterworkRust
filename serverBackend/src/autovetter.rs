//! The autovetter decides whether each player is eligible.
//!
//! [`RankVetter`] applies the league's rules (see [`judge`]) to solo queue data fetched
//! through an [`AccountSource`] (the real one is [`crate::uc_scraper::UcScraper`], which
//! reads 2025/2026 peak ranks from League of Graphs, and this season's peak and the 2025/2026 game
//! counts from op.gg).
//! [`StubAutovetter`] approves everyone, for testing without a browser.

use async_trait::async_trait;
use risen_shared::rank::Rank;
use risen_shared::vetting::{PlayerToVet, PlayerVerdict, VetResponse, VetRules, VetStatus};
use risen_shared::RiotId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

#[async_trait]
pub trait Autovetter: Send + Sync {
    /// Vets a roster. Every player's `accounts` is filled in (never empty).
    async fn vet_roster(&self, players: &[PlayerToVet], rules: &VetRules) -> anyhow::Result<VetResponse>;
}

/// Placeholder that approves every player without checking anything.
pub struct StubAutovetter;

#[async_trait]
impl Autovetter for StubAutovetter {
    async fn vet_roster(&self, players: &[PlayerToVet], _rules: &VetRules) -> anyhow::Result<VetResponse> {
        let players: Vec<PlayerVerdict> = players
            .iter()
            .map(|p| PlayerVerdict {
                slot: p.slot.clone(),
                accounts: p.accounts.clone(),
                status: VetStatus::Approved,
                reason: "Approved (stub autovetter: no eligibility checks are run)".into(),
                peak_rank: None,
                growth_clause: false,
                notes: Vec::new(),
            })
            .collect();
        Ok(VetResponse { status: VetStatus::Approved, players })
    }
}

/// One account's solo queue data from League of Graphs and op.gg.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccountStats {
    /// Current solo queue rank, if ranked.
    pub current: Option<Rank>,
    /// Peak solo queue rank per season from League of Graphs (e.g. 2025, 2026).
    pub season_peaks: BTreeMap<u16, Rank>,
    /// op.gg's peak ("Top tier") for its current season. League of Graphs can miss a short peak.
    pub opgg_peak: Option<(u16, Rank)>,
    /// Seasons whose peak ranks were checked (used so unranked seasons still cache).
    pub checked_peak_seasons: BTreeSet<u16>,
    /// Solo queue games per season from op.gg (e.g. 2025, 2026).
    pub games: BTreeMap<u16, u32>,
}

/// Where a counted rank came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankSource {
    /// A season's peak rank from League of Graphs.
    LeagueOfGraphsPeak(u16),
    /// The current season's peak rank from op.gg.
    OpggPeak(u16),
    /// Current solo queue rank.
    Current,
}

impl RankSource {
    fn describe(self) -> String {
        match self {
            RankSource::LeagueOfGraphsPeak(y) => format!("{y} peak (League of Graphs)"),
            RankSource::OpggPeak(y) => format!("{y} peak (op.gg)"),
            RankSource::Current => "current rank".into(),
        }
    }
}

impl AccountStats {
    /// The rank that counts for the cap: the highest among `season_peaks` and `opgg_peak` for
    /// `peak_seasons`, and the `current` rank. League of Graphs is named when op.gg only matches it.
    pub fn counted_rank(&self, peak_seasons: &[u16]) -> Option<(Rank, RankSource)> {
        let peak = peak_seasons
            .iter()
            .filter_map(|&y| self.season_peaks.get(&y).map(|&r| (r, y)))
            .max_by(|(r1, y1), (r2, y2)| r1.cmp(r2).then(y1.cmp(y2)))
            .map(|(r, y)| (r, RankSource::LeagueOfGraphsPeak(y)));
        let opgg = self.opgg_peak.filter(|(y, _)| peak_seasons.contains(y)).map(|(y, r)| (r, RankSource::OpggPeak(y)));
        let current = self.current.map(|r| (r, RankSource::Current));
        // Earlier sources win ties.
        [peak, opgg, current].into_iter().flatten().reduce(|best, next| if next.0 > best.0 { next } else { best })
    }

    fn games_in(&self, season: u16) -> u32 {
        self.games.get(&season).copied().unwrap_or(0)
    }
}

/// Why an account couldn't be read.
#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    /// The account wasn't found in the region.
    NotFound,
    /// Anything else: bot check, timeout, unrecognised page. Needs a person to look.
    Failed(String),
}

#[async_trait]
pub trait AccountSource: Send + Sync {
    /// Fetches an account's data: peak ranks for `peak_seasons` (League of Graphs, and op.gg for
    /// its current season) and solo queue game counts for `game_seasons` (op.gg).
    async fn fetch(
        &self,
        account: &RiotId,
        peak_seasons: &[u16],
        game_seasons: &[u16],
    ) -> Result<AccountStats, FetchError>;
    /// Whether `fetch` would answer from its cache (no browser needed).
    async fn is_cached(&self, account: &RiotId, peak_seasons: &[u16], game_seasons: &[u16]) -> bool;
}

/// The real vetter: fetches every account of every player, then applies [`judge`].
pub struct RankVetter {
    source: Arc<dyn AccountSource>,
    /// Pause between players that needed the browser.
    player_pause: Duration,
    /// When the browser was last used. Kept between requests, because /vet sends one player per
    /// request; the lock also means one player is vetted at a time.
    last_browser_use: Mutex<Option<Instant>>,
}

impl RankVetter {
    pub fn new(source: Arc<dyn AccountSource>, player_pause: Duration) -> Self {
        Self { source, player_pause, last_browser_use: Mutex::new(None) }
    }
}

#[async_trait]
impl Autovetter for RankVetter {
    async fn vet_roster(&self, players: &[PlayerToVet], rules: &VetRules) -> anyhow::Result<VetResponse> {
        let peak_seasons = &rules.peak_seasons;
        // Re-checks look at rank only, so they skip the op.gg game-count pages.
        let game_seasons = if rules.recheck { Vec::new() } else { rules.seasons() };
        let mut verdicts = Vec::with_capacity(players.len());
        for player in players {
            let mut last_use = self.last_browser_use.lock().await;
            let mut needs_browser = false;
            for a in &player.accounts {
                needs_browser |= !self.source.is_cached(a, peak_seasons, &game_seasons).await;
            }
            if let (true, Some(at)) = (needs_browser, *last_use) {
                let elapsed = at.elapsed();
                if elapsed < self.player_pause {
                    tokio::time::sleep(self.player_pause - elapsed).await;
                }
            }
            let mut results = Vec::with_capacity(player.accounts.len());
            for a in &player.accounts {
                results.push((a.clone(), self.source.fetch(a, peak_seasons, &game_seasons).await));
            }
            if needs_browser {
                *last_use = Some(Instant::now());
            }
            drop(last_use);
            let verdict = judge(player, &results, rules);
            tracing::info!("vetted {} ({}): {:?} - {}", player.slot, player.accounts[0], verdict.status, verdict.reason);
            verdicts.push(verdict);
        }
        Ok(VetResponse { status: VetStatus::combine(verdicts.iter().map(|v| v.status)), players: verdicts })
    }
}

fn games_text(stats: &AccountStats, seasons: &[u16]) -> String {
    seasons.iter().map(|s| format!("{s}: {}", stats.games_in(*s))).collect::<Vec<_>>().join(", ")
}

/// The best window total of games, for comparing accounts.
fn best_window(stats: &AccountStats, rules: &VetRules) -> (u32, [u16; 2]) {
    rules
        .game_windows
        .iter()
        .map(|w| (stats.games_in(w[0]) + stats.games_in(w[1]), *w))
        .max_by_key(|(n, _)| *n)
        .unwrap_or((0, [0, 0]))
}

fn meets_games(stats: &AccountStats, rules: &VetRules) -> bool {
    rules.game_windows.iter().any(|w| {
        let (a, b) = (stats.games_in(w[0]), stats.games_in(w[1]));
        a + b >= rules.min_total_games && a.max(b) >= rules.min_season_games
    })
}

/// The rules, applied to one player's fetched accounts:
///
/// 1. An account not found in the region → denied (wrong Riot ID). An account that couldn't be
///    read → manual review.
/// 2. The **highest account** is the one with the highest counted rank (highest peak across
///    `peak_seasons` from League of Graphs, op.gg's peak for the current season, or current
///    rank, whichever is higher). Ties go to the earlier account.
/// 3. Its rank must be at or below the cap. Over it → denied; in a re-check, approved as
///    growth clause instead.
/// 4. (Not in re-checks.) The highest account alone must meet the game minimums in one of
///    the windows (from op.gg). Alts with more games are mentioned in the notes.
pub fn judge(player: &PlayerToVet, results: &[(RiotId, Result<AccountStats, FetchError>)], rules: &VetRules) -> PlayerVerdict {
    let verdict = |status, reason: String| PlayerVerdict {
        slot: player.slot.clone(),
        accounts: player.accounts.clone(),
        status,
        reason,
        peak_rank: None,
        growth_clause: false,
        notes: Vec::new(),
    };
    let missing: Vec<String> = results
        .iter()
        .filter(|(_, r)| matches!(r, Err(FetchError::NotFound)))
        .map(|(a, _)| format!("`{a}`"))
        .collect();
    if !missing.is_empty() {
        return verdict(
            VetStatus::Denied,
            format!("{} not found on League of Graphs / op.gg. Check the Riot ID (name#tag) and region.", missing.join(", ")),
        );
    }
    let failed: Vec<String> = results
        .iter()
        .filter_map(|(a, r)| match r {
            Err(FetchError::Failed(why)) => Some(format!("`{a}`: {why}")),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        return verdict(VetStatus::ManualReview, format!("Couldn't check player data ({}). An admin needs to review.", failed.join("; ")));
    }

    let accounts: Vec<(&RiotId, &AccountStats)> =
        results.iter().filter_map(|(a, r)| r.as_ref().ok().map(|s| (a, s))).collect();
    let Some(&(first_id, first_stats)) = accounts.first() else {
        return verdict(VetStatus::ManualReview, "No accounts to check.".into());
    };
    let mut best = (first_id, first_stats, first_stats.counted_rank(&rules.peak_seasons));
    for &(id, stats) in &accounts[1..] {
        let rank = stats.counted_rank(&rules.peak_seasons);
        if rank.map(|r| r.0) > best.2.map(|r| r.0) {
            best = (id, stats, rank);
        }
    }
    let (top_id, top, counted) = best;
    let peak_label = if rules.peak_seasons.is_empty() {
        "past".into()
    } else {
        rules.peak_seasons.iter().map(u16::to_string).collect::<Vec<_>>().join("/")
    };
    let rank_text = match counted {
        Some((r, src)) => format!("{r} ({})", src.describe()),
        None => format!("unranked (no {peak_label} or current solo rank)"),
    };
    let which = if accounts.len() > 1 { format!("Highest account `{top_id}`: ") } else { String::new() };

    let mut out = verdict(VetStatus::Approved, String::new());
    out.peak_rank = counted.map(|(r, _)| r.to_string());

    let over_cap = match (rules.rank_cap, counted) {
        (Some(cap), Some((r, _))) => !cap.allows(&r),
        _ => false,
    };
    let cap_text = rules.rank_cap.map(|c| format!("the {c} cap")).unwrap_or_else(|| "no rank cap".into());

    if rules.recheck {
        if over_cap {
            out.growth_clause = true;
            out.reason = format!("{which}{rank_text} is now above {cap_text}: growth clause.");
        } else {
            out.reason = format!("{which}{rank_text}, within {cap_text}.");
        }
        return out;
    }
    if over_cap {
        out.status = VetStatus::Denied;
        out.reason = format!("{which}{rank_text} is above {cap_text}.");
        return out;
    }

    let seasons = rules.seasons();
    for &(id, stats) in &accounts {
        if std::ptr::eq(stats, top) {
            continue;
        }
        let (theirs, window) = best_window(stats, rules);
        let (mine, _) = best_window(top, rules);
        if theirs > mine {
            out.notes.push(format!(
                "`{id}` has more solo queue games ({theirs} in {}+{}) than the highest account `{top_id}` ({mine}), \
                 but games only count on the highest account.",
                window[0], window[1]
            ));
        }
    }
    let windows: Vec<String> = rules.game_windows.iter().map(|w| format!("{}+{}", w[0], w[1])).collect();
    if !meets_games(top, rules) {
        out.status = VetStatus::Denied;
        out.reason = format!(
            "{which}not enough solo queue games ({}). Needs {} in two seasons combined ({}) with {} in one of them.",
            games_text(top, &seasons),
            rules.min_total_games,
            windows.join(" or "),
            rules.min_season_games
        );
        return out;
    }
    out.reason = format!("Eligible. {which}{rank_text}, within {cap_text}; solo queue games {}.", games_text(top, &seasons));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use risen_shared::rank::RankCap;

    fn id(s: &str) -> RiotId {
        RiotId::parse(s).unwrap()
    }

    fn rank(s: &str) -> Rank {
        Rank::parse(s).unwrap()
    }

    fn stats(current: Option<&str>, peaks: &[(u16, &str)], games: &[(u16, u32)]) -> AccountStats {
        AccountStats {
            current: current.map(rank),
            season_peaks: peaks.iter().map(|&(y, r)| (y, rank(r))).collect(),
            opgg_peak: None,
            checked_peak_seasons: [2025, 2026].into_iter().collect(),
            games: games.iter().copied().collect(),
        }
    }

    #[test]
    fn opgg_peak_counts_when_higher() {
        let seasons = [2025, 2026];
        let with = |peaks: &[(u16, &str)], opgg: (u16, &str)| AccountStats {
            opgg_peak: Some((opgg.0, rank(opgg.1))),
            ..stats(Some("Emerald 1 58 LP"), peaks, &[])
        };
        // League of Graphs missed this season's peak.
        let s = with(&[(2025, "Diamond 4 9 LP")], (2026, "Diamond 4 30 LP"));
        let (r, source) = s.counted_rank(&seasons).unwrap();
        assert_eq!((r, source.describe().as_str()), (rank("Diamond 4 30 LP"), "2026 peak (op.gg)"));
        // A higher or equal League of Graphs peak is the one named.
        for peak in ["Diamond 3 1 LP", "Diamond 4 30 LP"] {
            let s = with(&[(2026, peak)], (2026, "Diamond 4 30 LP"));
            assert_eq!(s.counted_rank(&seasons), Some((rank(peak), RankSource::LeagueOfGraphsPeak(2026))));
        }
        // A season the rules don't look at doesn't count.
        let s = with(&[(2026, "Emerald 1 60 LP")], (2027, "Diamond 1"));
        assert_eq!(s.counted_rank(&seasons), Some((rank("Emerald 1 60 LP"), RankSource::LeagueOfGraphsPeak(2026))));
    }

    fn rules(cap: &str) -> VetRules {
        VetRules { rank_cap: RankCap::parse(cap), ..VetRules::for_split(2027) }
    }

    fn player(ids: &[&str]) -> PlayerToVet {
        PlayerToVet { slot: "Mid".into(), accounts: ids.iter().map(|s| id(s)).collect(), input: None }
    }

    fn run(ids: &[&str], data: Vec<Result<AccountStats, FetchError>>, rules: &VetRules) -> PlayerVerdict {
        let p = player(ids);
        let results: Vec<_> = p.accounts.iter().cloned().zip(data).collect();
        judge(&p, &results, rules)
    }

    #[test]
    fn eligible_player() {
        let v = run(
            &["Main#NA1"],
            vec![Ok(stats(Some("Emerald 2 40"), &[(2025, "Emerald 3 10"), (2026, "Emerald 1 20")], &[(2025, 120), (2026, 160)]))],
            &rules("Emerald 1"),
        );
        assert_eq!(v.status, VetStatus::Approved, "{}", v.reason);
        assert_eq!(v.peak_rank.as_deref(), Some("Emerald 1 20 LP"));
        assert!(v.reason.contains("2025: 120, 2026: 160"), "{}", v.reason);
    }

    #[test]
    fn peak_from_2025_counts_when_higher_than_2026() {
        let v = run(
            &["Main#NA1"],
            vec![Ok(stats(Some("Emerald 2 0"), &[(2025, "Diamond 4 15"), (2026, "Emerald 1 80")], &[(2025, 200), (2026, 200)]))],
            &rules("Emerald 1"),
        );
        assert_eq!(v.status, VetStatus::Denied, "{}", v.reason);
        assert_eq!(v.peak_rank.as_deref(), Some("Diamond 4 15 LP"));
        assert!(v.reason.contains("Diamond 4 15 LP (2025 peak (League of Graphs))"), "{}", v.reason);
    }

    /// "Cached#NA1" needs no browser; everyone else does.
    struct FakeSource;

    #[async_trait]
    impl AccountSource for FakeSource {
        async fn fetch(&self, _: &RiotId, _: &[u16], _: &[u16]) -> Result<AccountStats, FetchError> {
            Ok(AccountStats::default())
        }
        async fn is_cached(&self, account: &RiotId, _: &[u16], _: &[u16]) -> bool {
            account.game_name == "Cached"
        }
    }

    #[tokio::test]
    async fn pauses_between_players_even_in_separate_requests() {
        let pause = Duration::from_millis(200);
        let vetter = RankVetter::new(Arc::new(FakeSource), pause);
        let vet = |name: &str| {
            let player = PlayerToVet { slot: "Top".into(), accounts: vec![id(name)], input: None };
            let vetter = &vetter;
            async move {
                let start = Instant::now();
                vetter.vet_roster(&[player], &rules("Emerald 1")).await.unwrap();
                start.elapsed()
            }
        };
        assert!(vet("First#NA1").await < pause, "nothing to wait for yet");
        assert!(vet("Cached#NA1").await < pause / 2, "no browser, no pause");
        assert!(vet("Second#NA1").await >= pause / 2, "waits out the rest of the pause");
    }

    #[test]
    fn over_cap_is_denied_or_growth_clause_on_recheck() {
        let data = || vec![Ok(stats(Some("Emerald 1 50"), &[(2026, "Diamond 4 10")], &[(2025, 300), (2026, 300)]))];
        let v = run(&["Main#NA1"], data(), &rules("Emerald 1"));
        assert_eq!(v.status, VetStatus::Denied);
        assert!(v.reason.contains("Diamond 4 10 LP (2026 peak (League of Graphs)) is above the Emerald 1 cap"), "{}", v.reason);

        let recheck = VetRules { recheck: true, ..rules("Emerald 1") };
        let v = run(&["Main#NA1"], data(), &recheck);
        assert_eq!(v.status, VetStatus::Approved);
        assert!(v.growth_clause);
        assert_eq!(v.peak_rank.as_deref(), Some("Diamond 4 10 LP"));
    }

    #[test]
    fn current_rank_counts_when_higher_than_peak_seasons() {
        let s = stats(Some("Diamond 3 0"), &[(2025, "Emerald 2 0"), (2026, "Emerald 1 60")], &[(2025, 300), (2026, 300)]);
        let v = run(&["Main#NA1"], vec![Ok(s)], &rules("Emerald 1"));
        assert_eq!(v.status, VetStatus::Denied);
        assert!(v.reason.contains("(current rank)"), "{}", v.reason);
    }

    #[test]
    fn games_rules() {
        let r = rules("Diamond 1");
        // 200 combined in 2025+2026, but neither season has 150.
        let v = run(&["A#NA1"], vec![Ok(stats(None, &[], &[(2025, 100), (2026, 100)]))], &r);
        assert_eq!(v.status, VetStatus::Denied);
        assert!(v.reason.contains("Needs 200 in two seasons combined (2025+2026) with 150"), "{}", v.reason);
        // 2027 games alone do not satisfy the 2025+2026 window.
        let v = run(&["A#NA1"], vec![Ok(stats(None, &[], &[(2025, 10), (2026, 150), (2027, 60)]))], &r);
        assert_eq!(v.status, VetStatus::Denied, "{}", v.reason);
        // 2025+2026 window satisfied.
        let v = run(&["A#NA1"], vec![Ok(stats(None, &[], &[(2025, 50), (2026, 150)]))], &r);
        assert_eq!(v.status, VetStatus::Approved, "{}", v.reason);
        assert!(v.reason.contains("unranked (no 2025/2026 or current solo rank)"), "{}", v.reason);
    }

    #[test]
    fn highest_account_decides_and_alts_are_noted() {
        let main = stats(Some("Emerald 3 0"), &[(2025, "Emerald 2 0")], &[(2025, 400), (2026, 400)]);
        let smurf = stats(Some("Emerald 1 10"), &[(2026, "Emerald 1 30")], &[(2025, 20), (2026, 40)]);
        let v = run(&["Main#NA1", "Smurf#NA2"], vec![Ok(main), Ok(smurf)], &rules("Emerald 1"));
        assert_eq!(v.status, VetStatus::Denied, "games only count on the highest account");
        assert!(v.reason.starts_with("Highest account `Smurf#NA2`"), "{}", v.reason);
        assert_eq!(v.notes.len(), 1);
        assert!(v.notes[0].contains("`Main#NA1` has more solo queue games (800 in 2025+2026)"), "{}", v.notes[0]);
    }

    #[test]
    fn divine_and_no_cap() {
        let s = || stats(Some("Master 350"), &[(2026, "Master 420")], &[(2025, 200), (2026, 200)]);
        assert_eq!(run(&["A#NA1"], vec![Ok(s())], &rules("Master 399 LP")).status, VetStatus::Denied);
        let v = run(&["A#NA1"], vec![Ok(s())], &VetRules::for_split(2027));
        assert_eq!(v.status, VetStatus::Approved);
        assert!(v.reason.contains("no rank cap"), "{}", v.reason);
    }

    #[test]
    fn fetch_problems() {
        let r = rules("Emerald 1");
        let ok = || Ok(stats(None, &[], &[(2025, 300), (2026, 300)]));
        let v = run(&["A#NA1", "B#NA1"], vec![ok(), Err(FetchError::NotFound)], &r);
        assert_eq!(v.status, VetStatus::Denied);
        assert!(v.reason.contains("`B#NA1` not found"), "{}", v.reason);
        let v = run(&["A#NA1", "B#NA1"], vec![ok(), Err(FetchError::Failed("Cloudflare challenge".into()))], &r);
        assert_eq!(v.status, VetStatus::ManualReview);
        assert!(v.reason.contains("`B#NA1`: Cloudflare challenge"), "{}", v.reason);
    }

    struct ConcurrentSpySource {
        active: std::sync::atomic::AtomicUsize,
        max_active: std::sync::atomic::AtomicUsize,
        cached: bool,
    }

    #[async_trait]
    impl AccountSource for ConcurrentSpySource {
        async fn fetch(
            &self,
            _account: &RiotId,
            _peak_seasons: &[u16],
            _game_seasons: &[u16],
        ) -> Result<AccountStats, FetchError> {
            use std::sync::atomic::Ordering;
            let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(cur, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.active.fetch_sub(1, Ordering::SeqCst);
            Ok(stats(None, &[], &[(2025, 200), (2026, 200)]))
        }

        async fn is_cached(&self, _account: &RiotId, _peak_seasons: &[u16], _game_seasons: &[u16]) -> bool {
            self.cached
        }
    }

    #[tokio::test]
    async fn concurrent_vet_roster_calls_are_serialized_and_rate_limited() {
        use std::sync::atomic::Ordering;
        let spy = Arc::new(ConcurrentSpySource {
            active: Default::default(),
            max_active: Default::default(),
            cached: false,
        });
        let vetter = RankVetter::new(spy.clone(), Duration::from_millis(40));
        let r = rules("Emerald 1");
        let p1 = vec![player(&["A#NA1"])];
        let p2 = vec![player(&["B#NA1"])];
        let start = Instant::now();
        let (a, b) = tokio::join!(vetter.vet_roster(&p1, &r), vetter.vet_roster(&p2, &r));
        a.unwrap();
        b.unwrap();
        assert_eq!(spy.max_active.load(Ordering::SeqCst), 1);
        assert!(start.elapsed() >= Duration::from_millis(70), "elapsed {:?}", start.elapsed());
    }
}
