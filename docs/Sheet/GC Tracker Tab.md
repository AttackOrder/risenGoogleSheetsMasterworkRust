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
Whenever the [[Autovetter]] returns `growth_clause: true` for a player who is then added by
[[addteam command]], [[replacemember command]] or [[subin command]]. The row uses the player's
main account, the vetter's `peak_rank` (may be blank), the team, and today's date. That player's
cell on the Teams tab also gets the "Growth Clause" colour ([[Teams and Standings Tab]]).

Rows are never removed automatically.
