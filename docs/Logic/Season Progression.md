---
tags: [logic]
---
# Season Progression

Code: `discordBot/src/league.rs`. What happens automatically after results come in.

```mermaid
flowchart TD
    R[Regular-season /reportmatch] --> S[Write scores]
    S --> T[refresh_standings: W/L + reorder rows]
    T --> C{Every paired match reported?}
    C -- no --> N[Nothing more]
    C -- yes --> F{Swiss with an unpaired week left?}
    F -- yes --> P[Pair next Swiss round]
    F -- no --> Q[seed_playoffs: fill bracket]
    PR[Playoff /reportmatch] --> W[Write result, redraw bracket]
    W --> X{Final?}
    X -- yes --> CH[Announce champion]
    X -- no --> NX[Announce winner's next match]
```

## `refresh_standings`
Reads the Teams and Schedule tabs, ranks each group ([[Standings and Tiebreakers]]), writes W/L
and moves rows into order. Returns the records that changed, scores that couldn't be counted, and
ties the tiebreakers couldn't settle, which are reported in the log channel when playoffs get
seeded. [[standings command]] runs only this step.

## `advance_regular_season`
Runs after each regular-season report, unless playoffs are already seeded:
- If any paired match is still unreported, nothing happens.
- **Swiss** with weeks still unpaired: pairs the next week (`next_swiss_round` in `pairing.rs`), per group, from
  the current standings, avoiding rematches and giving byes fairly ([[Pairings]]).
- Otherwise the regular season is over: `seed_playoffs`.

## `seed_playoffs`
Reads each group's standings in **current sheet order** (so an admin's manual tie-break order is
respected), computes seeds ([[Playoffs and Seeding]]), saves them in the sheet's metadata, and
redraws all bracket cells with team tags.

## Playoff reports
Handled in [[reportmatch command]]: the result is written to the bracket cell, every cell is
redrawn (so winners move into their next match), and the log says who advances, or announces the
champion after the final.

## `match_start`
Converts a match date to a UTC time using `timezone` and `match_time` from the
[[Configuration]]; used by [[Roster Lock]].
