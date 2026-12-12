---
tags: [operations]
---
# Testing

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

Unit tests cover everything that doesn't need Discord or Google (39 tests):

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

## Not covered by tests
Anything that talks to Discord or Google: slash command handling, Drive copies and uploads, and the
sheet edits themselves (inserting rows/columns, copying formatting, drawing the bracket). Check
these on a **test season** before a real one:
1. `/newseason … tournament_name:Test`
2. add 6–8 teams with fake Riot IDs (run the backend with `VETTER=stub` so they're approved, or
   use `override: True`)
3. `/generatematches`, `/generatecodes`
4. report every match, including a correction by an admin
5. check standings order, bracket seeding and advancement, roster lock behaviour
