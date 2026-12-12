---
tags: [command]
---
# Commands Overview

Code: `discordBot/src/commands/admin.rs` and `captain.rs`. All replies are private (ephemeral);
roster changes, reports and season events are also posted to the log channel.
How permissions work: [[Bot Framework and Permissions]].

| Command | Who | Note |
|---|---|---|
| `/newseason` | Admin | [[newseason command]] |
| `/addteam` | Admin | [[addteam command]] |
| `/addteammulti` | Admin | [[addteam command]] from one multi op.gg link |
| `/changecaptain` | Admin | [[changecaptain command]] |
| `/vet` | Admin | [[vet command]] |
| `/generatematches` | Admin | [[generatematches command]] |
| `/generatecodes` | Admin | [[generatecodes command]] |
| `/standings` | Admin | [[standings command]] |
| `/seedplayoffs` | Admin | [[seedplayoffs command]] |
| `/checkgrowth` | Admin | re-checks ranks for the growth clause ([[Autovetter]]) |
| `/setrankcap` | Admin | changes the season's rank cap, stored in its sheet ([[Autovetter]]) |
| `/replacemember` | That team's captain, or admin | [[replacemember command]] |
| `/subin` | That team's captain, or admin | [[subin command]] |
| `/reportmatch` | Either team's captain, or admin | [[reportmatch command]] |

Non-admins wait 5 seconds between commands ([[Bot Framework and Permissions]]).

## The `tournament` option
Every command that works on a season takes a **required** `tournament` option, always the first
one, so nothing is ever done to the wrong season. Type either the tournament name
(`Unstoppable`) or the sheet's full title (`Fall 2026 Unstoppable`); case and extra spaces don't
matter. It must match an active season even when only one is running. (`/newseason` takes
`tournament_name` instead, since it creates the season.) See [[Season Discovery and Metadata]].

## A season, start to finish
1. [[newseason command]]
2. [[addteam command]] for each team, then [[vet command]] to vet the purple names
3. [[generatematches command]]
4. Each week: [[generatecodes command]]; captains play and [[reportmatch command]]
5. Rosters change any time with [[replacemember command]] / [[subin command]], except during the
   playoff [[Roster Lock]]
6. The last regular-season report seeds the bracket ([[Season Progression]]); settle ties with
   [[seedplayoffs command]]
7. Playoff reports advance winners until the final
