---
tags: [command, admin]
---
# /addteam

**Who:** admin. **Code:** `addteam` in `discordBot/src/commands/admin.rs`.

```text
/addteam team_name:SynGG Guo Next short_tag:GGS manager:@guo1 top:SCK#goat jungle:guo#1303
         mid:<op.gg link> bottom:laime#kitty support:DShott#NA1 sub1:<multi op.gg link>
```

| Option | Required | Meaning |
|---|---|---|
| `team_name` | yes | must be unique in the season |
| `short_tag` | yes | 1–6 letters/digits, stored uppercase, unique |
| `manager` | yes | Discord user picker; the manager is the team's captain |
| `top` `jungle` `mid` `bottom` `support` | yes | Riot ID or op.gg / multi-op.gg link ([[op.gg Parsing]]) |
| `sub1` … `sub5` | no | same formats |
| `group` | no | division letter, default `A`; a new letter creates that division |
| `tournament` | no | see [[Commands Overview]] |

## Flow
1. **Parse** every player. Any unreadable entry stops the command and lists the problems.
2. **Duplicate checks** against the season: tag, team name, any account (including alts) already
   on a team, or the same account listed twice in this roster.
3. **Vet** the whole roster in one request ([[Autovetter]]).
4. **Any denial**: nothing is added; you get a private reply with ✅/❌ and the reason for every
   player.
5. **All approved**:
   - finds or creates a free row in the group ([[Teams and Standings Tab]]);
   - writes name, tag, W/L 0–0, manager's username and hidden Discord ID;
   - writes each player (main account shown, multi-op.gg link for alts), coloured Rostered Player
     or Growth Clause;
   - writes the "op gg" multi-search of the starters;
   - adds a [[GC Tracker Tab]] row for each growth-clause player;
   - replies and posts to the log channel.

The sheet is locked for writing during step 5 and the tag is re-checked, so two admins adding
teams at once can't collide ([[Bot Framework and Permissions]]).
