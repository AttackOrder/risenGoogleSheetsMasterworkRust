---
tags: [sheet]
---
# GC Tracker Tab

Code: `append_gc_row` in `discordBot/src/sheet/mod.rs`. Tab name: `GC Tracker`.

Tracks players who are eligible only under the **growth clause**.

## Layout
The [[Setup Template Command]] replaces the old free-form tab with a table:

| Player | Peak Rank | Team | Tag | Added |
|---|---|---|---|---|
| Nibbled#YUK | E4 83LP | Paradox Pandas | PP | 9/1/2026 |

## When rows are added
When `/checkgrowth` finds a rostered player now above the season's rank cap who isn't in the
tracker yet ([[Autovetter]]). Vetting a new player never adds a row: a player over the cap is
denied. The row uses the player's main account, the vetter's `peak_rank` (may be blank), the
team, and today's date. That player's cell on the Teams tab also gets the "Growth Clause" colour
([[Teams and Standings Tab]]).

Rows are never removed automatically.
