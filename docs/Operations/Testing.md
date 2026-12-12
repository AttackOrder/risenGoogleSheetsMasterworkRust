---
tags: [operations]
---
# Testing

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

Unit tests cover everything that doesn't need Discord or Google (92 tests):

| Area | File | What's checked |
|---|---|---|
| Riot IDs | `shared/src/riot_id.rs` | spaces around `#`, Unicode names/tags, missing tags, comparison key |
| [[op.gg Parsing]] | `shared/src/opgg.rs` | profile and multi-search links, French/Portuguese links, old subdomain links, lobby pastes, wrong region, legacy links, junk, link building round-trip |
| [[Server Backend]] | `serverBackend/src/http.rs` | missing key → 401, raw input vetted, wrong region → 400 |
| [[Calendar and Holidays]] | `schedule/calendar.rs` | Easter dates; Fall 2026 Unstoppable and Mythical dates reproduced exactly; New Year; disabled holidays and blackouts |
| [[Pairings]] | `schedule/pairing.rs` | round robin complete, no rematches, blue/red within one for 2–14 teams; Swiss round counts, byes, rematch avoidance |
| [[Standings and Tiebreakers]] | `schedule/standings.rs` | wins → head-to-head → game diff; unresolved ties keep sheet order |
| [[Playoffs and Seeding]] | `schedule/playoffs.rs` | qualifier table, seed order, the Fall 2026 6-team bracket, 12-team names and byes, Mythical group seeding, result parsing |
| Sheet parsing | `sheet/teams.rs`, `schedule_tab.rs`, `bracket.rs` | template layouts parsed from sample grids (columns, groups, legend, links, week blocks, bracket positions); row reordering |
| A1 helpers | `google/sheets.rs` | column letters and ranges |
| Retries | `google/sheets.rs` | which `batchUpdate` requests are safe to send twice |
| `/reportmatch` | `schedule/stage.rs`, `commands/captain.rs` | the `week` option (numbers, playoff rounds incl. `round of 12`, tiebreakers); possible series scores |
| Tiebreakers, rank caps | `sheet/tiebreakers.rs`, `sheet/settings.rs` | the tab's layout and what's cleared; reading and writing caps |
| [[Autovetter]] | `serverBackend/src/autovetter.rs`, `uc_scraper.rs` | each rule, growth-clause re-checks, op.gg's peak; one scrape at a time; reading the Python script's output. The script's page parsers: `python -m unittest` in `serverBackend/scraper` |
| `/vet` | `sheet/teams.rs`, `vetter_client.rs` | which names are picked, with and without `failed`; tags in any case; requests sent one at a time, and retried except after a timeout |
| `/standings` | `league.rs` | records, order and changes from hand-typed scores; scores that can't count are listed |
| **Seasons running at once** | `multi_season_tests.rs` | see below |

### Seasons running at once (`discordBot/src/multi_season_tests.rs`)
Nine seasons of 2 to 16 teams (one or two groups, round robin and Swiss), plus a sweep of every
team count from 2 to 20 in one group and split in two, both formats (70 more seasons), all
through the same code `/generatematches`, `/reportmatch` and seeding use:
- **Schedules** (`schedule/plan.rs`): group rows, week count, no team twice in a week, every
  round-robin pair exactly once with blue/red within one, Swiss week 1 only, weekly dates on the
  start's weekday that skip holidays, playoff dates after the season, default playoff size, and
  bad requests (a one-team group, a playoff size above the team count) refused.
- **Seasons played side by side**, week by week, with the stronger team always winning: Swiss
  rounds paired from the standings (no rematches when the group has more teams than rounds),
  W/L adding up, final standings in strength order, group winners seeded first, every bracket
  round found by its name as typed in `/reportmatch`, byes for the top seeds, each match being
  both teams' next match (what the [[Roster Lock]] reads), and the strongest team as champion.
- **Picking a season** from the `tournament` option (name, title, none, unknown, two active of
  one tournament) and **who may change a team's roster** (its captain,
  who may have several teams, or an admin).
- **Write locks** are per sheet: another season's sheet can be edited while one is locked.

### Five whole seasons on real sheets (`discordBot/tests/full_season.rs`)
```powershell
cargo test -p risen-bot --test full_season five_tournaments -- --ignored --nocapture
```
Plays five invented tournaments (6, 9, 2×6, 14 and 18 teams, round robin and Swiss) from an empty
sheet to a champion and checks the sheet after every step. It only runs when asked for, because it
uses the Google sign-in in `config.toml` and creates **five new sheets named "TEST …"** in the
seasons folder on every run; move them to the trash afterwards. They are inactive, so a running bot
ignores them. It takes about 13 minutes (Google's request limits) and needs Chrome or Edge.
Set `SEASON_ONLY` to a tournament's name, e.g. `Starfall`, to play just that one.

Screenshots of every phase go to `target/season-screenshots/` (open `index.html`). The commands'
steps are repeated in the test, so Discord handling, vetting and screenshot uploads aren't covered.

## Not covered by tests
Anything that talks to Discord or Google: slash command handling, Drive copies and uploads, and the
sheet edits themselves (inserting rows/columns, copying formatting, drawing the bracket). Check
these on a **test season** before a real one:
1. `/newseason … tournament_name:Test rank_cap:none`
2. add 6–8 teams with fake Riot IDs, then `/vet` them (run the backend with `VETTER=stub` so they're
   approved; every command takes `tournament:Test`); `/replacemember` and `/subin` also take `override: True`
3. `/generatematches`, `/generatecodes`
4. report every match, including a correction by an admin; type one score by hand and run `/standings`
5. check standings order, bracket seeding and advancement, roster lock behaviour
