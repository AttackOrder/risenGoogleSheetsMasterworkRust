//! Five invented tournaments (6 to 18 teams) played from an empty sheet to a champion **on real
//! Google Sheets**, with a screenshot after every phase.
//!
//! ```text
//! cargo test -p risen-bot --test full_season -- --ignored --nocapture
//! ```
//! It is ignored by default because it signs in with `config.toml`, needs Chrome or Edge, and
//! leaves five new sheets, named "TEST …", in the seasons folder. Nothing deletes them: move them
//! to the trash when you are done. `SEASON_ONLY=Starfall` plays just one tournament.
//!
//! The sheets are marked inactive, so a running bot never lists them or takes commands for them.
//! Screenshots and an `index.html` go to `target/season-screenshots/`.
//!
//! The commands themselves need Discord, so the steps of /newseason, /addteam, /generatematches
//! and /reportmatch are repeated here using the functions those commands call. The bot's modules
//! are included by path, which leaves `src/` as it is.

// Only part of the bot is used here.
#![allow(dead_code)]

#[path = "../src/commands/mod.rs"]
mod commands;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/google/mod.rs"]
mod google;
#[path = "../src/league.rs"]
mod league;
#[path = "../src/riot_codes.rs"]
mod riot_codes;
#[path = "../src/schedule/mod.rs"]
mod schedule;
#[path = "../src/season.rs"]
mod season;
#[path = "../src/sheet/mod.rs"]
mod sheet;
#[path = "../src/vetter_client.rs"]
mod vetter_client;

#[path = "full_season/pace.rs"]
mod pace;
#[path = "full_season/screenshots.rs"]
mod screenshots;

use commands::Data;
use league::{date_label, Progress};
use pace::Pace;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use risen_shared::RiotId;
use schedule::plan::{plan_season, PlanRequest};
use schedule::playoffs::{build_bracket, PlayoffResult};
use schedule::Format;
use screenshots::Album;
use season::{Season, SeasonMeta};
use sheet::bracket::{BracketTab, TAB as BRACKET};
use sheet::schedule_tab::{ScheduleTab, WeekPlan, TAB as SCHEDULE};
use sheet::settings::{write_rank_cap, CapSetting};
use sheet::teams::{NewTeam, TeamsTab, TAB as TEAMS};
use std::collections::{HashMap, HashSet};

/// Same seed, same teams and results.
const SEED: u64 = 2027;

struct Tournament {
    name: &'static str,
    /// Teams in each group.
    groups: &'static [usize],
    format: Format,
    start: (i32, u32, u32),
}

/// 6 to 18 teams, odd and even, one group and two, round robin and Swiss.
const TOURNAMENTS: [Tournament; 5] = [
    Tournament { name: "Starfall", groups: &[6], format: Format::RoundRobin, start: (2027, 1, 9) },
    Tournament { name: "Ironclad", groups: &[9], format: Format::RoundRobin, start: (2027, 1, 10) },
    Tournament { name: "Duskwatch", groups: &[6, 6], format: Format::RoundRobin, start: (2027, 1, 13) },
    Tournament { name: "Stormcrown", groups: &[14], format: Format::Swiss, start: (2027, 1, 16) },
    Tournament { name: "Emberforge", groups: &[18], format: Format::Swiss, start: (2027, 1, 17) },
];

struct Team {
    name: String,
    tag: String,
    group: String,
    strength: f64,
    /// Accounts in each of the ten slots.
    players: Vec<Vec<RiotId>>,
}

/// One tournament being played, with the test's own record of results to check the sheet against.
struct Run {
    tournament: &'static Tournament,
    season: Season,
    teams: Vec<Team>,
    /// Series wins and losses.
    record: HashMap<String, (u32, u32)>,
    /// Pairs that have met in the regular season.
    met: HashSet<(String, String)>,
    matches: usize,
    champion: Option<String>,
    album: Album,
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "creates real Google Sheets"]
async fn five_tournaments_play_a_complete_season() {
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).unwrap();
    let cfg = config::Config::load().unwrap();
    let google = google::GoogleClient::new(&cfg.google).unwrap();
    let data = Data::new(cfg, google).unwrap();
    let pace = Pace::default();
    let mut rng = StdRng::seed_from_u64(SEED);

    let only = std::env::var("SEASON_ONLY").ok();
    let mut teams = make_teams(&mut rng);
    let mut runs = Vec::new();
    for (i, t) in TOURNAMENTS.iter().enumerate() {
        let teams = std::mem::take(&mut teams[i]);
        if only.as_deref().is_none_or(|o| o.eq_ignore_ascii_case(t.name)) {
            runs.push(new_season(&data, &pace, i + 1, t, teams).await);
        }
    }
    assert!(!runs.is_empty(), "SEASON_ONLY names no tournament");

    for run in &mut runs {
        add_teams(&data, &pace, run).await;
    }
    for run in &mut runs {
        generate_matches(&data, &pace, run).await;
    }
    // Week by week, every season that still has a week plays it.
    let weeks = |r: &Run| r.season.meta.match_dates.len();
    for week in 0..runs.iter().map(weeks).max().unwrap() {
        for run in runs.iter_mut().filter(|r| week < weeks(r)) {
            play_week(&data, &pace, &mut rng, run, week).await;
        }
    }
    let rounds = |r: &Run| r.season.meta.playoff.as_ref().unwrap().rounds.len();
    for round in 0..runs.iter().map(rounds).max().unwrap() {
        for run in runs.iter_mut().filter(|r| round < rounds(r)) {
            play_round(&data, &pace, &mut rng, run, round).await;
        }
    }

    println!();
    for r in &runs {
        let champion = r.champion.as_ref().expect("every season has a champion");
        let name = &r.teams.iter().find(|t| &t.tag == champion).unwrap().name;
        println!(
            "{}: {} teams, {} matches, {} screenshots, champions {name} ({champion})\n   {}",
            r.season.title,
            r.teams.len(),
            r.matches,
            r.album.shots.len(),
            r.season.url
        );
    }
    let albums: Vec<(&str, &str, &Album)> =
        runs.iter().map(|r| (r.season.title.as_str(), r.season.url.as_str(), &r.album)).collect();
    println!("\nScreenshots: {}", screenshots::write_index(&albums).display());
}

/// Like /newseason, except that the sheet stays inactive and isn't shared.
async fn new_season(data: &Data, pace: &Pace, number: usize, t: &'static Tournament, teams: Vec<Team>) -> Run {
    let cfg = &data.cfg;
    let title = format!("TEST {}", cfg.season_title("Winter", 2027, t.name));
    let props = season::season_properties(&format!("TEST {}", t.name), false);
    let file = data
        .google
        .drive_copy(&cfg.google.template_spreadsheet_id, &title, &cfg.google.shared_folder_id, &props)
        .await
        .unwrap();
    let url = file.web_view_link.clone().unwrap_or_else(|| season::spreadsheet_url(&file.id));
    println!("created {title}: {url}");
    let season = Season {
        spreadsheet_id: file.id.clone(),
        title,
        url,
        meta: SeasonMeta { tournament: t.name.into(), season: "Winter".into(), year: 2027, ..Default::default() },
    };
    pace.take(4, 6).await;
    season.save_meta(&data.google).await.unwrap();
    write_rank_cap(&data.google, &file.id, CapSetting::parse("Emerald 1").unwrap()).await.unwrap();
    sheet::tiebreakers::reset_tab(&data.google, &file.id).await.unwrap();

    let album = Album::new(&cfg.google, &format!("{number} {}", t.name));
    let record = teams.iter().map(|t| (t.tag.clone(), (0, 0))).collect();
    let mut run =
        Run { tournament: t, season, teams, record, met: HashSet::new(), matches: 0, champion: None, album };
    shoot(&mut run, "Season created", &[TEAMS, SCHEDULE, BRACKET]).await;
    run
}

/// Like /addteam for every team.
async fn add_teams(data: &Data, pace: &Pace, run: &mut Run) {
    let id = run.season.spreadsheet_id.clone();
    let region = &data.cfg.league.region;
    for (i, team) in run.teams.iter().enumerate() {
        pace.take(2, 2).await;
        let mut tab = TeamsTab::load(&data.google, &id, region).await.unwrap();
        if tab.ensure_free_row(&data.google, &id, &team.group).await.unwrap() {
            tab = TeamsTab::load(&data.google, &id, region).await.unwrap();
        }
        let row = tab.free_row(&team.group).unwrap();
        let new = NewTeam {
            name: team.name.clone(),
            tag: team.tag.clone(),
            manager: format!("captain_{}", team.tag.to_lowercase()),
            manager_id: i as u64 + 1,
            players: team.players.clone(),
        };
        data.google.batch_update(&id, tab.new_team_requests(row, &new, region)).await.unwrap();
    }

    pace.take(1, 0).await;
    let tab = TeamsTab::load(&data.google, &id, region).await.unwrap();
    assert_eq!(tab.teams.len(), run.teams.len(), "{}: teams on the sheet", run.season.title);
    for team in &run.teams {
        let row = tab.find_tag(&team.tag).unwrap_or_else(|| panic!("{} is missing", team.tag));
        assert_eq!((&row.name, &row.group), (&team.name, &team.group));
        let on_sheet: Vec<_> = row.players.iter().map(|p| p.accounts.clone()).collect();
        assert_eq!(on_sheet, team.players, "{}: roster", team.tag);
    }
    shoot(run, "Teams registered", &[TEAMS]).await;
}

/// Like /generatematches with the default number of rounds and playoff teams.
async fn generate_matches(data: &Data, pace: &Pace, run: &mut Run) {
    let id = run.season.spreadsheet_id.clone();
    let (region, title) = (&data.cfg.league.region, run.season.title.clone());
    pace.take(6, 11).await;
    let schedule = ScheduleTab::load(&data.google, &id, None).await.unwrap();
    let teams = TeamsTab::load(&data.google, &id, region).await.unwrap();
    let groups: Vec<(String, Vec<String>)> = teams
        .active_groups()
        .iter()
        .map(|g| (g.letter.clone(), teams.teams_in_group(&g.letter).iter().map(|t| t.tag.clone()).collect()))
        .collect();
    let (y, m, d) = run.tournament.start;
    let plan = plan_season(
        &PlanRequest {
            groups: &groups,
            group_word: &teams.group_word,
            format: run.tournament.format,
            swiss_rounds: None,
            playoff_teams: None,
            start: chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap(),
        },
        &data.calendar,
    )
    .unwrap();
    let bracket = BracketTab::load(&data.google, &id).await.unwrap();
    let cells = bracket.cells(plan.qualifiers);
    let playoff =
        build_bracket(plan.qualifiers, data.cfg.league.playoff_best_of, &plan.playoff_dates, |r, j| cells[r][j]);

    data.google.batch_update(&id, teams.delete_empty_rows_requests()).await.unwrap();
    let teams = TeamsTab::load(&data.google, &id, region).await.unwrap();
    let weeks: Vec<WeekPlan> = plan
        .weeks
        .iter()
        .zip(&plan.dates)
        .map(|(matches, d)| WeekPlan { date_text: date_label(*d), matches: matches.clone() })
        .collect();
    schedule.write_plan(&data.google, &id, &weeks, plan.rows).await.unwrap();
    let note = format!("Top {} teams qualify for playoffs.", plan.qualifiers);
    bracket.write_layout(&data.google, &id, &playoff, &note).await.unwrap();
    let (row, col) = teams.playoffs_begin.expect("the template has a `Playoffs begin` cell");
    let begins = google::sheets::a1(TEAMS, row, col);
    let date = plan.playoff_dates[0].format("%-m/%-d/%Y").to_string();
    data.google.values_write(&id, vec![(begins.clone(), vec![vec![date.clone().into()]])], true).await.unwrap();

    let meta = &mut run.season.meta;
    meta.format = Some(run.tournament.format);
    meta.swiss_rounds = (run.tournament.format == Format::Swiss).then_some(plan.swiss_rounds);
    meta.match_dates = plan.dates.clone();
    meta.match_rows = Some(plan.rows);
    meta.group_rows = plan.group_rows.clone();
    meta.playoff = Some(playoff);
    run.season.save_meta(&data.google).await.unwrap();

    // What the sheet now holds is the plan.
    pace.take(2, 0).await;
    let on_sheet = data.google.values_get(&id, &begins).await.unwrap();
    assert!(on_sheet.iter().flatten().any(|v| !v.is_empty()), "{title}: no playoff date, expected {date}");
    let written = ScheduleTab::load(&data.google, &id, Some(plan.rows)).await.unwrap();
    assert_eq!(written.weeks.len(), plan.weeks.len(), "{title}: weeks on the sheet");
    for (w, (on_sheet, planned)) in written.weeks.iter().zip(&plan.weeks).enumerate() {
        for (m, p) in on_sheet.matches.iter().zip(planned) {
            let (a, b) = p.clone().unwrap_or_default();
            assert_eq!((&m.left, &m.right), (&a, &b), "{title}: week {}", w + 1);
            assert!(!m.is_reported(), "{title}: week {} starts without scores", w + 1);
        }
    }
    shoot(run, "Schedule generated", &[SCHEDULE, BRACKET]).await;
}

/// Reports every match of a week, then updates the standings and moves the season on with the
/// functions /reportmatch uses (once a week here, after every match there).
async fn play_week(data: &Data, pace: &Pace, rng: &mut StdRng, run: &mut Run, week: usize) {
    let id = run.season.spreadsheet_id.clone();
    let label = format!("{} week {}", run.season.title, week + 1);
    pace.take(1, 0).await;
    let schedule = ScheduleTab::load(&data.google, &id, run.season.meta.match_rows).await.unwrap();
    let mut matches: Vec<_> = schedule.weeks[week].matches.iter().filter(|m| m.is_pairing()).collect();
    let expected: usize = run.tournament.groups.iter().map(|n| n / 2).sum();
    assert_eq!(matches.len(), expected, "{label}: everyone plays, bar one team of an odd group");
    matches.shuffle(rng);

    let mut playing = HashSet::new();
    for m in matches {
        assert!(playing.insert(&m.left) && playing.insert(&m.right), "{label}: a team plays twice");
        let mut pair = [m.left.clone(), m.right.clone()];
        pair.sort();
        let [a, b] = pair;
        assert!(run.met.insert((a, b)), "{label}: {} and {} have met before", m.left, m.right);

        let (left, right) = play_series(rng, run, &m.left, &m.right, data.cfg.league.regular_best_of);
        pace.take(0, 1).await;
        ScheduleTab::write_scores(&data.google, &id, m, left, right).await.unwrap();
        let (winner, loser) = if left > right { (&m.left, &m.right) } else { (&m.right, &m.left) };
        run.record.get_mut(winner).unwrap().0 += 1;
        run.record.get_mut(loser).unwrap().1 += 1;
        run.matches += 1;
    }

    pace.take(7, 5).await;
    let standings = league::refresh_standings(data, &run.season).await.unwrap();
    assert!(standings.skipped.is_empty(), "{label}: {:?}", standings.skipped);
    let last = week + 1 == run.season.meta.match_dates.len();
    let swiss = run.tournament.format == Format::Swiss;
    match league::advance_regular_season(data, &mut run.season).await.unwrap() {
        Progress::PlayoffsSeeded { .. } => assert!(last, "{label}: playoffs seeded too early"),
        Progress::SwissRoundPaired { week: next, .. } => {
            assert!(!last && swiss && next == week + 2, "{label}: paired week {next}")
        }
        Progress::Nothing => assert!(!last && !swiss, "{label}: the season didn't move on"),
    }

    // The sheet's records are the ones played, and each group is in order of wins.
    pace.take(1, 0).await;
    let tab = TeamsTab::load(&data.google, &id, &data.cfg.league.region).await.unwrap();
    for t in &tab.teams {
        let (wins, losses) = run.record[&t.tag];
        assert_eq!((t.wins, t.losses), (Some(wins), Some(losses)), "{label}: {}", t.tag);
    }
    for g in tab.active_groups() {
        let ordered = tab.teams_in_group(&g.letter).is_sorted_by(|a, b| a.wins >= b.wins);
        assert!(ordered, "{label}: group {} isn't in order of wins", g.letter);
    }
    let date = date_label(run.season.meta.match_dates[week]);
    shoot(run, &format!("Week {} ({date})", week + 1), &[TEAMS, SCHEDULE]).await;

    if last {
        let playoff = run.season.meta.playoff.as_ref().unwrap();
        check_seeds(&label, &tab, &playoff.seeds, playoff.qualifiers);
        for tie in &standings.ties {
            println!("{label}: the tiebreakers can't separate {}; seeded in sheet order", tie.join("/"));
        }
        shoot(run, "Playoffs seeded", &[TEAMS, BRACKET]).await;
    }
}

/// With one group the seeds are its top teams in order; with more, each group's best come first.
fn check_seeds(label: &str, tab: &TeamsTab, seeds: &[String], qualifiers: usize) {
    assert_eq!(seeds.iter().collect::<HashSet<_>>().len(), qualifiers, "{label}: seeds {seeds:?}");
    let groups: Vec<Vec<&String>> =
        tab.active_groups().iter().map(|g| tab.teams_in_group(&g.letter).iter().map(|t| &t.tag).collect()).collect();
    for (place, tier) in seeds.chunks(groups.len()).enumerate() {
        let expected: HashSet<&String> = groups.iter().filter_map(|g| g.get(place).copied()).collect();
        assert!(tier.iter().all(|t| expected.contains(t)), "{label}: place {} holds {tier:?}", place + 1);
    }
}

/// Reports every match of a playoff round, like /reportmatch does.
async fn play_round(data: &Data, pace: &Pace, rng: &mut StdRng, run: &mut Run, round: usize) {
    let id = run.season.spreadsheet_id.clone();
    let playoff = run.season.meta.playoff.clone().unwrap();
    let name = playoff.rounds[round].name.split(" (").next().unwrap().to_string();
    let label = format!("{} {name}", run.season.title);
    pace.take(1, 0).await;
    let bracket = BracketTab::load(&data.google, &id).await.unwrap();
    let mut results = bracket.results(&playoff);
    for m in playoff.matches.iter().filter(|m| m.round == round && !playoff.is_bye_match(m)) {
        let (a, b) = playoff.sides(m, &results);
        let (Some(a), Some(b)) = (a.team(), b.team()) else { panic!("{label}: {a:?} v {b:?} isn't decided") };
        let (a_games, b_games) = play_series(rng, run, a, b, playoff.best_of);
        let (winner, loser) = if a_games > b_games { (a, b) } else { (b, a) };
        let result = PlayoffResult {
            winner: winner.into(),
            loser: loser.into(),
            winner_games: a_games.max(b_games),
            loser_games: a_games.min(b_games),
        };
        results.insert(m.id.clone(), result);
        pace.take(0, 1).await;
        bracket.write_matches(&data.google, &id, &playoff, &results).await.unwrap();
        run.matches += 1;
    }

    pace.take(1, 0).await;
    let on_sheet = BracketTab::load(&data.google, &id).await.unwrap().results(&playoff);
    assert_eq!(on_sheet, results, "{label}: results on the sheet");
    let mut phase = format!("{name} ({})", date_label(playoff.rounds[round].date));
    if round + 1 == playoff.rounds.len() {
        assert_eq!(on_sheet.len(), playoff.qualifiers - 1, "{label}: one match per eliminated team");
        let champion = on_sheet[&playoff.final_match().unwrap().id].winner.clone();
        phase.push_str(&format!(" - {champion} are the champions"));
        run.champion = Some(champion);
    }
    shoot(run, &phase, &[BRACKET]).await;
}

/// Games won by `a` and `b`. The stronger team is likelier to win each game.
fn play_series(rng: &mut StdRng, run: &Run, a: &str, b: &str, best_of: u32) -> (u32, u32) {
    let strength = |tag: &str| run.teams.iter().find(|t| t.tag == tag).unwrap().strength;
    let chance = strength(a) / (strength(a) + strength(b));
    let (mut won, mut lost) = (0, 0);
    while won.max(lost) <= best_of / 2 {
        if rng.gen_bool(chance) {
            won += 1;
        } else {
            lost += 1;
        }
    }
    (won, lost)
}

async fn shoot(run: &mut Run, phase: &str, tabs: &[&str]) {
    let season = &run.season;
    let shot = run.album.shoot(&season.spreadsheet_id, &season.title, phase, tabs).await;
    shot.unwrap_or_else(|e| panic!("{}, {phase}: {e:#}", season.title));
    println!("{}: {phase}", season.title);
}

/// Every tournament's teams: made-up names, tags, players and strengths.
fn make_teams(rng: &mut StdRng) -> Vec<Vec<Team>> {
    // The first two letters of each word make the tag, so they all differ.
    const FIRST: [&str; 10] =
        ["Amber", "Cobalt", "Drifting", "Frozen", "Gilded", "Hollow", "Lunar", "Quiet", "Savage", "Velvet"];
    const SECOND: [&str; 10] =
        ["Badgers", "Comets", "Falcons", "Golems", "Herons", "Lanterns", "Moths", "Otters", "Ravens", "Wolves"];
    const SYLLABLES: [&str; 12] = ["ba", "dri", "fen", "ko", "lum", "mi", "nox", "ra", "sol", "tav", "ve", "zu"];

    let mut names: Vec<(&str, &str)> = FIRST.iter().flat_map(|a| SECOND.iter().map(move |b| (*a, *b))).collect();
    names.shuffle(rng);
    let mut names = names.into_iter();
    let mut player = 0;
    let mut account = |rng: &mut StdRng| {
        player += 1;
        let name: String = (0..3).map(|_| *SYLLABLES.choose(rng).unwrap()).collect();
        RiotId::parse(&format!("{name}{player}#TEST")).unwrap()
    };

    let mut tournaments = Vec::new();
    for t in &TOURNAMENTS {
        let mut teams = Vec::new();
        for (g, &size) in t.groups.iter().enumerate() {
            for _ in 0..size {
                let (first, second) = names.next().unwrap();
                let subs = rng.gen_range(0..=3);
                let mut players: Vec<Vec<RiotId>> = (0..5 + subs).map(|_| vec![account(rng)]).collect();
                // Some top laners have a second account, which makes the cell a link.
                if rng.gen_bool(0.3) {
                    players[0].push(account(rng));
                }
                players.resize(10, Vec::new());
                teams.push(Team {
                    name: format!("{first} {second}"),
                    tag: format!("{}{}", &first[..2], &second[..2]).to_uppercase(),
                    group: ((b'A' + g as u8) as char).to_string(),
                    strength: rng.gen_range(1.0..4.0),
                    players,
                });
            }
        }
        tournaments.push(teams);
    }
    tournaments
}
