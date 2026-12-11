---
tags: [logic]
---
# Roster Lock

Code: `roster_lock` in `discordBot/src/league.rs`.

**Only during playoffs.** A team's roster is locked from `roster_lock_hours` (default **48**)
before its next playoff match until **that match is reported**.

While locked, [[replacemember command]] and [[subin command]] are refused with a message naming
the opponent, the round and the date. **Admins are exempt**, including when they use the `team`
option. [[addteam command]] is never locked.

## How it's decided
1. If playoffs aren't seeded yet, nothing is locked.
2. Find the team's next unreported playoff match (`next_match_for`, see [[Playoffs and Seeding]]).
   A team that has been eliminated, or whose next match isn't set, is not locked.
3. Match start = the round's date at `match_time` in `timezone` ([[Configuration]]).
4. Locked if now is after match start − `roster_lock_hours`. A match that is past its start time
   but not reported stays locked.

Example: semifinal on Saturday Nov 14 at 8 PM ET → the roster locks Thursday Nov 12 at 8 PM ET and
unlocks once the semifinal result is reported.
