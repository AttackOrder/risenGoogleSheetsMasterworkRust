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
| `/generatematches` | Admin | [[generatematches command]] |
| `/generatecodes` | Admin | [[generatecodes command]] |
| `/seedplayoffs` | Admin | [[seedplayoffs command]] |
| `/replacemember` | Captain (admin with `team`) | [[replacemember command]] |
| `/subin` | Captain (admin with `team`) | [[subin command]] |
| `/reportmatch` | Either team's captain, or admin | [[reportmatch command]] |

## The `tournament` option
Every command that works on a season has an optional `tournament` option (e.g. `Unstoppable`).
Leave it out when only one tournament is running, or when you captain teams in only one. See
[[Season Discovery and Metadata]].

## A season, start to finish
1. [[newseason command]]
2. [[addteam command]] for each team
3. [[generatematches command]]
4. Each week: [[generatecodes command]]; captains play and [[reportmatch command]]
5. Rosters change any time with [[replacemember command]] / [[subin command]], except during the
   playoff [[Roster Lock]]
6. The last regular-season report seeds the bracket ([[Season Progression]]); settle ties with
   [[seedplayoffs command]]
7. Playoff reports advance winners until the final
