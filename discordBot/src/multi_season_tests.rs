//! Several seasons running at the same time, each with a different number of teams, groups
//! and format: their schedules, a whole season played to a champion in each (interleaved week
//! by week), picking the season a command means, finding a captain's team across seasons, and
//! the per-sheet write locks. Everything here runs the same code the commands use, without
//! Discord or Google.

use crate::commands::{captain_team, SheetLocks};
use crate::config::ScheduleConfig;
use crate::google::drive::DriveFile;
use crate::schedule::calendar::Calendar;
use crate::schedule::pairing::{next_swiss_round, Pair};
use crate::schedule::plan::{plan_season, PlanRequest, SchedulePlan};
use crate::schedule::playoffs::{build_bracket, default_qualifiers, seed_teams, PlayoffMeta, PlayoffResult};
use crate::schedule::stage::Stage;
use crate::schedule::standings::{rank, SeriesResult, TeamStats};
use crate::schedule::Format;
use crate::season::{self, season_properties};
use crate::sheet::teams::{sample::teams_grid, TeamsTab};
use chrono::{Datelike, NaiveDate};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// One season: its tournament, a tag prefix, the size of each group, format and first match.
#[derive(Clone)]
struct Spec {
    tournament: String,
    prefix: String,
    groups: Vec<usize>,
    format: Format,
    start: (i32, u32, u32),
}

fn spec(tournament: &str, prefix: &str, groups: &[usize], format: Format, start: (i32, u32, u32)) -> Spec {
    Spec { tournament: tournament.into(), prefix: prefix.into(), groups: groups.to_vec(), format, start }
}

/// Seasons that run at once, covering 2 to 16 teams, odd and even counts, one or two groups of
/// equal or different sizes, round robin and Swiss, byes in the bracket and none.
fn seasons() -> Vec<Spec> {
    use Format::{RoundRobin as Rr, Swiss};
    vec![
        spec("Rampage", "R", &[2], Rr, (2026, 9, 12)),
        spec("Unstoppable", "U", &[6], Rr, (2026, 9, 12)),
        spec("Dominate", "D", &[7], Rr, (2026, 9, 13)),
        spec("Divine", "V", &[9], Swiss, (2026, 10, 1)),
        spec("Mythical", "M", &[5, 5], Rr, (2026, 10, 15)),
        spec("Ascend", "A", &[7, 6], Rr, (2026, 9, 16)),
        spec("Clash", "C", &[3, 3], Swiss, (2026, 11, 5)),
        spec("Summit", "S", &[5, 4], Swiss, (2026, 12, 2)),
        spec("Elite", "E", &[16], Swiss, (2027, 1, 9)),
    ]
}

/// Every team count from 2 to 20, in one group and (from 4 teams) split into two, in both
/// formats, with start dates spread over a year so every holiday gets crossed.
fn sweep() -> Vec<Spec> {
    let mut out = Vec::new();
    for n in 2..=20usize {
        for format in [Format::RoundRobin, Format::Swiss] {
            let f = if format == Format::Swiss { "sw" } else { "rr" };
            let start = (2026, 1 + (n as u32 * 5) % 12, 1 + (n as u32 * 3) % 28);
            out.push(spec(&format!("{f}{n}"), &format!("{f}{n}"), &[n], format, start));
            if n >= 4 {
                out.push(spec(&format!("{f}{n}x2"), &format!("{f}{n}x2"), &[n.div_ceil(2), n / 2], format, start));
            }
        }
    }
    out
}

fn calendar() -> Calendar {
    Calendar::from_config(&ScheduleConfig::default())
}

fn date((y, m, d): (i32, u32, u32)) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// Team tags `R01`, `R02`… dealt across the groups in turn (a group that's full is skipped), so
/// each group gets a mix of strong and weak teams. A lower number is a stronger team.
fn groups_of(spec: &Spec) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> =
        (0..spec.groups.len()).map(|g| (((b'A' + g as u8) as char).to_string(), Vec::new())).collect();
    let total: usize = spec.groups.iter().sum();
    let mut g = 0;
    for i in 1..=total {
        while groups[g].1.len() == spec.groups[g] {
            g = (g + 1) % groups.len();
        }
        groups[g].1.push(format!("{}-{i:02}", spec.prefix));
        g = (g + 1) % groups.len();
    }
    groups
}

fn strength(tag: &str) -> u32 {
    tag.rsplit('-').next().unwrap().parse().unwrap()
}

/// The stronger team always wins: (winner, loser).
fn play(a: &str, b: &str) -> (String, String) {
    if strength(a) < strength(b) {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn plan(spec: &Spec, cal: &Calendar) -> SchedulePlan {
    let groups = groups_of(spec);
    plan_season(
        &PlanRequest {
            groups: &groups,
            group_word: "Division",
            format: spec.format,
            swiss_rounds: None,
            playoff_teams: None,
            start: date(spec.start),
        },
        cal,
    )
    .unwrap_or_else(|e| panic!("{}: {e:#}", spec.tournament))
}

fn unordered(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}

#[test]
fn every_season_gets_a_valid_schedule() {
    let cal = calendar();
    for spec in seasons().iter().chain(&sweep()) {
        check_schedule(spec, &cal);
    }
}

fn check_schedule(spec: &Spec, cal: &Calendar) {
    {
        let name = &spec.tournament;
        let groups = groups_of(spec);
        let p = plan(spec, cal);
        let total: usize = spec.groups.iter().sum();

        // Match rows: each group gets n/2 rows, one block after the other.
        assert_eq!(p.rows, spec.groups.iter().map(|n| n / 2).sum::<usize>(), "{name}: rows");
        let mut next = 0;
        for (gr, (letter, tags)) in p.group_rows.iter().zip(&groups) {
            assert_eq!((&gr.letter, gr.offset, gr.count), (letter, next, tags.len() / 2), "{name}: group rows");
            next += gr.count;
        }

        // Weeks: a full round robin per group, or the Swiss round count (largest group).
        let largest = *spec.groups.iter().max().unwrap();
        let expected_weeks = match spec.format {
            Format::RoundRobin => spec.groups.iter().map(|&n| if n % 2 == 0 { n - 1 } else { n }).max().unwrap(),
            Format::Swiss => (usize::BITS - (largest - 1).leading_zeros()) as usize,
        };
        assert_eq!(p.weeks.len(), expected_weeks, "{name}: weeks");
        assert!(p.weeks.iter().all(|w| w.len() == p.rows), "{name}: every week has every row");

        for (w, week) in p.weeks.iter().enumerate() {
            let mut seen = HashSet::new();
            for (gr, (_, tags)) in p.group_rows.iter().zip(&groups) {
                for slot in &week[gr.offset..gr.offset + gr.count] {
                    let Some((a, b)) = slot else { continue };
                    assert!(tags.contains(a) && tags.contains(b), "{name} week {}: {a} v {b} outside its group", w + 1);
                    assert!(seen.insert(a.clone()) && seen.insert(b.clone()), "{name} week {}: a team plays twice", w + 1);
                }
            }
            match (spec.format, w) {
                // Swiss: week 1 is paired at once, later weeks when the week before is done.
                (Format::Swiss, 0) => assert_eq!(seen.len(), spec.groups.iter().map(|n| n / 2 * 2).sum::<usize>()),
                (Format::Swiss, _) => assert!(seen.is_empty(), "{name}: Swiss week {} paired too early", w + 1),
                _ => {}
            }
        }

        if spec.format == Format::RoundRobin {
            for (letter, tags) in &groups {
                let mut met = HashMap::new();
                let mut blue: HashMap<&str, i32> = HashMap::new();
                for (a, b) in p.weeks.iter().flatten().flatten().filter(|(a, _)| tags.contains(a)) {
                    *met.entry(unordered(a, b)).or_insert(0) += 1;
                    *blue.entry(a.as_str()).or_default() += 1;
                }
                let n = tags.len();
                assert_eq!(met.len(), n * (n - 1) / 2, "{name} {letter}: everyone meets everyone");
                assert!(met.values().all(|&c| c == 1), "{name} {letter}: no rematches");
                for t in tags {
                    let b = blue.get(t.as_str()).copied().unwrap_or(0);
                    let r = n as i32 - 1 - b;
                    assert!((b - r).abs() <= 1, "{name}: {t} has {b} blue and {r} red");
                }
            }
        }

        // Dates: weekly on the start's weekday, holidays skipped, playoffs after the season.
        assert_eq!(p.dates.len(), p.weeks.len(), "{name}: one date per week");
        assert!(p.dates[0] >= date(spec.start));
        for pair in p.dates.windows(2).chain(p.playoff_dates.windows(2)) {
            let gap = (pair[1] - pair[0]).num_days();
            assert!(gap > 0 && gap % 7 == 0, "{name}: {} then {}", pair[0], pair[1]);
        }
        for d in p.dates.iter().chain(&p.playoff_dates) {
            assert_eq!(d.weekday(), date(spec.start).weekday(), "{name}: {d}");
            assert_eq!(cal.blackout_for(*d), None, "{name}: plays on a holiday, {d}");
        }
        for (d, why) in p.skipped.iter().chain(&p.playoff_skipped) {
            assert_eq!(cal.blackout_for(*d).as_deref(), Some(why.as_str()), "{name}: skipped {d}");
        }
        assert!(p.playoff_dates[0] >= *p.dates.last().unwrap() + chrono::Duration::days(7));

        // Playoffs: the default size for the team count, one date per bracket round.
        assert_eq!(p.qualifiers, default_qualifiers(total), "{name}: playoff teams");
        assert_eq!(p.playoff_dates.len(), p.bracket_size().trailing_zeros() as usize, "{name}: playoff dates");
    }
}

#[test]
fn bad_requests_are_refused() {
    let cal = calendar();
    let request = |groups: &[(String, Vec<String>)], playoff_teams: Option<usize>| {
        plan_season(
            &PlanRequest {
                groups,
                group_word: "Group",
                format: Format::RoundRobin,
                swiss_rounds: None,
                playoff_teams,
                start: date((2026, 9, 12)),
            },
            &cal,
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    };
    let tags = |n: usize, p: &str| (1..=n).map(|i| format!("{p}{i}")).collect::<Vec<_>>();
    assert_eq!(request(&[], None), Err("no teams are registered yet".into()));
    let lonely = [("A".to_string(), tags(4, "X")), ("B".to_string(), tags(1, "Y"))];
    assert_eq!(request(&lonely, None), Err("Group B needs at least two teams".into()));
    let six = [("A".to_string(), tags(6, "X"))];
    let too_many = Err("playoff teams must be between 2 and the number of teams (6)".to_string());
    assert_eq!(request(&six, Some(7)), too_many);
    assert_eq!(request(&six, Some(1)), too_many);
    assert_eq!(request(&six, Some(6)), Ok(()));
    assert_eq!(request(&six, Some(2)), Ok(()));
}

/// A season being played: its schedule so far and its results.
struct Running<'a> {
    spec: &'a Spec,
    groups: Vec<(String, Vec<String>)>,
    plan: SchedulePlan,
    results: Vec<SeriesResult>,
}

fn standings(groups: &[(String, Vec<String>)], results: &[SeriesResult]) -> Vec<Vec<TeamStats>> {
    groups.iter().map(|(_, tags)| rank(tags, results).order).collect()
}

#[test]
fn seasons_play_out_side_by_side_to_a_champion() {
    run_side_by_side(&seasons());
}

#[test]
fn every_team_count_from_2_to_20_plays_out() {
    run_side_by_side(&sweep());
}

fn run_side_by_side(specs: &[Spec]) {
    let cal = calendar();
    let mut seasons: Vec<Running> = specs
        .iter()
        .map(|spec| Running { spec, groups: groups_of(spec), plan: plan(spec, &cal), results: Vec::new() })
        .collect();

    // Week by week, every season that still has a week plays it, the way reports arrive.
    let longest = seasons.iter().map(|s| s.plan.weeks.len()).max().unwrap();
    for w in 0..longest {
        for s in seasons.iter_mut().filter(|s| w < s.plan.weeks.len()) {
            if s.spec.format == Format::Swiss && w > 0 {
                // The bot pairs the next round once the week before is fully reported.
                let earlier: Vec<Vec<Pair>> =
                    s.plan.weeks[..w].iter().map(|wk| wk.iter().flatten().cloned().collect()).collect();
                let order = standings(&s.groups, &s.results);
                for ((gr, (_, tags)), ranked) in s.plan.group_rows.clone().iter().zip(&s.groups).zip(&order) {
                    let ranked: Vec<String> = ranked.iter().map(|t| t.tag.clone()).collect();
                    let pairs = next_swiss_round(&ranked, &earlier, w);
                    assert_eq!(pairs.len(), tags.len() / 2, "{}: Swiss week {}", s.spec.tournament, w + 1);
                    for (i, pair) in pairs.into_iter().enumerate() {
                        s.plan.weeks[w][gr.offset + i] = Some(pair);
                    }
                }
            }
            for (row, slot) in s.plan.weeks[w].iter().enumerate() {
                let Some((a, b)) = slot else { continue };
                let (winner, loser) = play(a, b);
                s.results.push(SeriesResult { winner, loser, winner_games: 2, loser_games: ((w + row) % 2) as u32 });
            }
        }
    }

    let mut every_tag = HashSet::new();
    for s in &seasons {
        let name = &s.spec.tournament;
        // No team from one season shows up in another's results.
        for r in &s.results {
            let own = |t: &str| t.rsplit_once('-').map(|(p, _)| p) == Some(s.spec.prefix.as_str());
            assert!(own(&r.winner) && own(&r.loser), "{name}: {r:?}");
        }
        for (_, tags) in &s.groups {
            for t in tags {
                assert!(every_tag.insert(t.clone()), "{t} is in two seasons");
            }
        }

        // Standings: W/L add up, and the strongest team of each group finishes first.
        let table = standings(&s.groups, &s.results);
        for ((_, tags), order) in s.groups.iter().zip(&table) {
            for t in order {
                let played = s.results.iter().filter(|r| r.winner == t.tag || r.loser == t.tag).count() as u32;
                assert_eq!(t.wins + t.losses, played, "{name}: {}", t.tag);
                if s.spec.format == Format::RoundRobin {
                    assert_eq!(played as usize, tags.len() - 1, "{name}: {} plays everyone once", t.tag);
                }
            }
            let strongest = tags.iter().min_by_key(|t| strength(t)).unwrap();
            assert_eq!(&order[0].tag, strongest, "{name}: group winner");
            if s.spec.format == Format::RoundRobin {
                let mut by_strength = tags.clone();
                by_strength.sort_by_key(|t| strength(t));
                let ranked: Vec<&String> = order.iter().map(|t| &t.tag).collect();
                assert_eq!(ranked, by_strength.iter().collect::<Vec<_>>(), "{name}: final standings");
            }
        }
        if s.spec.format == Format::Swiss && s.spec.groups.iter().all(|&m| s.plan.swiss_rounds < m) {
            // Every group has more teams than there are rounds: nobody meets the same team twice.
            let mut met = HashSet::new();
            for r in &s.results {
                assert!(met.insert(unordered(&r.winner, &r.loser)), "{name}: rematch {} v {}", r.winner, r.loser);
            }
        }

        // Seeding and the bracket.
        let q = s.plan.qualifiers;
        let mut bracket = build_bracket(q, 5, &s.plan.playoff_dates, |r, j| (j, r));
        bracket.seeds = seed_teams(&table, q);
        assert_eq!(bracket.seeds.len(), q, "{name}: seeds");
        assert_eq!(bracket.seeds.iter().collect::<HashSet<_>>().len(), q, "{name}: a team seeded twice");
        if s.groups.len() > 1 {
            // Group winners are seeded first.
            let winners: HashSet<&String> = table.iter().map(|g| &g[0].tag).collect();
            assert!(bracket.seeds[..s.groups.len()].iter().all(|t| winners.contains(t)), "{name}: {:?}", bracket.seeds);
        }
        check_round_names(name, &bracket);
        let champion = play_bracket(name, &mut bracket);
        let best_qualifier = bracket.seeds.iter().min_by_key(|t| strength(t)).unwrap();
        assert_eq!(&champion, best_qualifier, "{name}: champion");
        assert_eq!(strength(&champion), 1, "{name}: the strongest team qualified and won");
    }
}

/// Every round's name, typed as the `week` option of /reportmatch, finds that round.
fn check_round_names(name: &str, bracket: &PlayoffMeta) {
    let names: Vec<String> =
        bracket.rounds.iter().map(|r| r.name.split(" (").next().unwrap().to_string()).collect();
    assert_eq!(names.last().map(String::as_str), Some("Finals"), "{name}");
    for (i, round) in names.iter().enumerate() {
        let Some(Stage::Playoff(wanted)) = Stage::parse(round) else { panic!("{name}: `{round}` doesn't parse") };
        assert_eq!(wanted.round_index(&names, bracket.bracket_size), Some(i), "{name}: `{round}`");
    }
    // The bracket's size also names its first round ("round of 16" for a 12-team first round).
    if bracket.bracket_size >= 16 {
        let Some(Stage::Playoff(wanted)) = Stage::parse(&format!("round of {}", bracket.bracket_size)) else {
            panic!()
        };
        assert_eq!(wanted.round_index(&names, bracket.bracket_size), Some(0), "{name}: round of size");
    }
}

/// Reports every playoff match in round order; returns the champion.
fn play_bracket(name: &str, bracket: &mut PlayoffMeta) -> String {
    let mut results: HashMap<String, PlayoffResult> = HashMap::new();
    let byes = bracket.bracket_size - bracket.qualifiers;
    let first_round: Vec<_> = bracket.matches.iter().filter(|m| m.round == 0).collect();
    assert_eq!(first_round.iter().filter(|m| bracket.is_bye_match(m)).count(), byes, "{name}: byes");
    // The top seeds have the byes: they wait in round 2.
    for seed in 1..=byes {
        let tag = &bracket.seeds[seed - 1];
        let (m, _) = bracket.next_match_for(tag, &results).unwrap();
        assert_eq!(m.round, 1, "{name}: #{seed} {tag} has a bye");
    }
    let mut played = 0;
    for round in 0..bracket.rounds.len() {
        let matches: Vec<_> = bracket.matches.iter().filter(|m| m.round == round && !bracket.is_bye_match(m)).cloned().collect();
        for m in matches {
            let (a, b) = bracket.sides(&m, &results);
            let (Some(a), Some(b)) = (a.team(), b.team()) else { panic!("{name}: {} isn't ready: {a:?} v {b:?}", m.id) };
            let (winner, loser) = play(a, b);
            // Both teams' next match is this one (the roster lock looks this up).
            for t in [&winner, &loser] {
                assert_eq!(bracket.next_match_for(t, &results).map(|(n, _)| n.id.clone()), Some(m.id.clone()), "{name}: {t}");
            }
            results.insert(m.id.clone(), PlayoffResult { winner: winner.clone(), loser, winner_games: 3, loser_games: 1 });
            played += 1;
        }
    }
    assert_eq!(played, bracket.qualifiers - 1, "{name}: one match per eliminated team");
    let last = bracket.final_match().unwrap();
    let champion = results[&last.id].winner.clone();
    assert!(bracket.next_match_for(&champion, &results).is_none(), "{name}: nothing after the final");
    champion
}

fn season_file(id: &str, tournament: &str, title: &str) -> DriveFile {
    DriveFile {
        id: id.into(),
        name: title.into(),
        web_view_link: None,
        app_properties: season_properties(tournament, true),
    }
}

#[test]
fn the_tournament_option_picks_the_right_season() {
    // Newest first, as Drive lists them.
    let files = vec![
        season_file("m", "Mythical", "Winter 2027 Mythical"),
        season_file("u", "Unstoppable", "Winter 2027 Unstoppable"),
        season_file("r", "Rampage", "Fall 2026 Rampage"),
    ];
    let pick = |t: &str| season::pick(&files, t).map(|f| f.id.clone()).map_err(|e| e.to_string());
    assert_eq!(pick("Mythical"), Ok("m".into()));
    assert_eq!(pick(" unstoppable "), Ok("u".into()));
    assert_eq!(pick("fall 2026 rampage"), Ok("r".into()));
    // An unknown tournament lists what is running.
    let unknown = pick("Divine").unwrap_err();
    assert!(unknown.starts_with("no active season for tournament `Divine`"), "{unknown}");
    assert!(unknown.contains("Winter 2027 Mythical (tournament: `mythical`)"), "{unknown}");

    // Even with one season running, the tournament has to match it.
    assert_eq!(season::pick(&files[1..2], "Unstoppable").unwrap().id, "u");
    assert!(season::pick(&files[1..2], "Mythical").is_err());
    assert!(season::pick(&[], "Unstoppable").unwrap_err().to_string().contains("no active season"));

    // A failed /newseason can leave two seasons of one tournament active: the newer one wins.
    let two = vec![
        season_file("new", "Unstoppable", "Spring 2027 Unstoppable"),
        season_file("old", "Unstoppable", "Winter 2027 Unstoppable"),
    ];
    assert_eq!(season::pick(&two, "Unstoppable").unwrap().id, "new");
    assert_eq!(season::pick(&two, "Winter 2027 Unstoppable").unwrap().id, "old");
}

#[test]
fn captains_are_found_in_their_own_season() {
    // Three seasons of different sizes. User 42 captains a team in two of them, user 7 in one.
    let teams = |spec: &Spec, captains: &[(usize, u64)]| -> Vec<(&'static str, Vec<(String, u64)>)> {
        let letters = ["A", "B"];
        groups_of(spec)
            .into_iter()
            .enumerate()
            .map(|(g, (_, tags))| {
                let rows = tags
                    .into_iter()
                    .map(|t| {
                        let n = strength(&t) as usize;
                        let id = captains.iter().find(|(i, _)| *i == n).map(|(_, u)| *u).unwrap_or(1000 + n as u64);
                        (t, id)
                    })
                    .collect();
                (letters[g], rows)
            })
            .collect()
    };
    let all = seasons();
    let spec = |t: &str| all.iter().find(|s| s.tournament == t).unwrap();
    let sheets = [
        ("r", "Fall 2026 Rampage", spec("Rampage"), vec![(2, 7)]),
        ("u", "Winter 2027 Unstoppable", spec("Unstoppable"), vec![(4, 42)]),
        ("a", "Winter 2027 Ascend", spec("Ascend"), vec![(13, 42)]),
    ];
    let seasons: Vec<(DriveFile, TeamsTab)> = sheets
        .iter()
        .map(|(id, title, spec, captains)| {
            let tab = TeamsTab::parse(&teams_grid(&teams(spec, captains)), "na").unwrap();
            // The tab reads back with the season's own size and groups.
            assert_eq!(tab.teams.len(), spec.groups.iter().sum::<usize>(), "{title}");
            let sizes: Vec<usize> = tab.active_groups().iter().map(|g| tab.teams_in_group(&g.letter).len()).collect();
            assert_eq!(sizes, spec.groups, "{title}");
            (season_file(id, &spec.tournament, title), tab)
        })
        .collect();

    let (file, _, team) = captain_team(seasons.clone(), 7).unwrap();
    assert_eq!((file.id.as_str(), team.tag.as_str()), ("r", "R-02"));

    // More than one match is refused with a pointer to an admin. (Captain commands always pass
    // the tournament, so in practice that's two teams in one tournament's season.)
    let both = captain_team(seasons.clone(), 42).unwrap_err().to_string();
    assert!(both.contains("U-04 (Winter 2027 Unstoppable), A-13 (Winter 2027 Ascend)"), "{both}");
    assert!(both.contains("An admin can make the change for you with the `team` option"), "{both}");

    // With the tournament option, only that tournament's season is searched.
    let ascend: Vec<_> = seasons.iter().filter(|(f, _)| season::matches_tournament(f, "ascend")).cloned().collect();
    let (file, _, team) = captain_team(ascend, 42).unwrap();
    assert_eq!((file.id.as_str(), team.tag.as_str(), team.group.as_str()), ("a", "A-13", "A"));

    let nobody = captain_team(seasons, 999).unwrap_err().to_string();
    assert_eq!(nobody, "you are not the captain of a team in that tournament's active season");
}

#[tokio::test]
async fn sheet_locks_are_per_sheet() {
    let locks = SheetLocks::default();
    let wait = Duration::from_millis(100);
    let unstoppable = locks.lock("unstoppable-sheet").await;
    // Another season's sheet can be edited meanwhile…
    let mythical = tokio::time::timeout(wait, locks.lock("mythical-sheet")).await;
    assert!(mythical.is_ok(), "a different sheet must not wait");
    // …but a second edit of the same sheet waits until the first is done.
    assert!(tokio::time::timeout(wait, locks.lock("unstoppable-sheet")).await.is_err(), "same sheet must wait");
    drop(unstoppable);
    assert!(tokio::time::timeout(wait, locks.lock("unstoppable-sheet")).await.is_ok());
}
