---
tags: [logic]
---
# Playoffs and Seeding

Code: `discordBot/src/schedule/playoffs.rs`. Drawn on the [[Playoff Bracket Tab]].

Playoffs are **single elimination**, every round **best of five** (`playoff_best_of`), one round
per week after the regular season, skipping blackouts ([[Calendar and Holidays]]).

## How many teams qualify
Default, by total team count (an admin can override with `playoff_teams` on
[[generatematches command]]):

| Teams | Qualify | Byes |
|---|---|---|
| ≤ 5 | 4 | 0 |
| 6–9 | 6 | top 2 |
| 10–12 | 8 | 0 |
| 13+ | 12 | top 4 |

The bracket size is the next power of two; the extra slots are byes for the top seeds.

## Bracket shape
`seed_order` places seeds so #1 and #2 can only meet in the final. For 8 slots the first round is
1v8, 4v5, 2v7, 3v6, then 1 meets the 4/5 winner and 2 meets the 3/6 winner. For 6 teams, #1 and #2
have byes, giving quarterfinals 4v5 and 3v6, exactly like Fall 2026 Unstoppable.

Round names come from the number of matches: Finals, Semifinals, Quarterfinals, otherwise
"Round of N" (e.g. "Round of 12" for 12 qualifiers).

## Seeding
`seed_teams` runs when the regular season is complete ([[Season Progression]]) or via
[[seedplayoffs command]]:
- **One group**: the top N in standings order.
- **Several groups**: all group winners first, then all runners-up, and so on. Within each tier,
  better record seeds higher (wins, losses, game differential, then group letter). With the
  Mythical standings this gives the same quarterfinals as the real sheet: group runners-up play
  the other group's third place.

## Data kept in the sheet (`PlayoffMeta`)
Qualifier count, bracket size, best-of, rounds (name + date), every match (id like `R1M0`, its two
inputs: a seed number or the winner of an earlier match, and its cell), and the seeds once known.
See [[Season Discovery and Metadata]].

## Working out the current bracket
Results are parsed from the match cells (`TF 3-2 RFO`). From the seeds and results the code works
out each side of every match:
- a team, once known;
- a pending label (`#3 Seed` before seeding, `TBD` until the feeder match is played);
- a bye, which passes the other team straight through.

Helpers: `next_match_for(team)` (a team's next unplayed match, used by [[Roster Lock]] and to
announce who a winner plays next), `final_match()` (to announce the champion). [[reportmatch command]]
finds the reported match by round and teams.
