---
tags: [command, admin]
---
# /addteam

**Who:** admin. **Code:** `addteam` in `discordBot/src/commands/admin.rs`.

```text
/addteam tournament:Unstoppable team_name:SynGG Guo Next short_tag:GGS manager:@guo1
         top:SCK#goat jungle:guo#1303 mid:<op.gg link> bottom:laime#kitty support:DShott#NA1
         sub1:<multi op.gg link>
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title (`Fall 2026 Unstoppable`), so a team never lands in the wrong season ([[Commands Overview]]) |
| `team_name` | yes | must be unique in the season |
| `short_tag` | yes | 1–6 letters/digits, stored uppercase, unique |
| `manager` | yes | Discord user picker; the manager is the team's captain |
| `top` `jungle` `mid` `bottom` `support` | yes | na.op.gg link, multi.op.gg link (the player's main and alts) or Riot ID ([[op.gg Parsing]]) |
| `sub1` … `sub5` | no | same formats |
| `group` | no | division letter, default `A`; a new letter creates that division |

## Flow
1. **Parse** every player. Any unreadable entry stops the command and lists the problems.
2. **Duplicate checks** against the season: tag, team name, any account (including alts) already
   on a team, or the same account listed twice in this roster.
3. **Adds the team without vetting**:
   - finds or creates a free row in the group ([[Teams and Standings Tab]]);
   - writes name, tag, W/L 0–0, manager's username and hidden Discord ID;
   - writes each player (main account shown, multi-op.gg link for alts), coloured **purple**
     (not vetted yet);
   - writes the "op gg" multi-search of the starters;
   - replies and posts to the log channel.
4. Vet the purple names later with [[vet command]]: passing names get the Rostered Player colour,
   failing ones turn red.

## /addteammulti
Same as `/addteam`, but the whole roster comes from **one multi op.gg link**:

```text
/addteammulti tournament:Unstoppable team_name:SynGG Guo Next short_tag:GGS manager:@guo1
              roster:<multi op.gg link>
```

The link's accounts fill the slots **in order**: Top, Jungle, Mid, Bottom, Support, then Sub 1–5.
It needs 5 to 10 accounts, each one player (no alts; use `/addteam` for players with alts).
`tournament` (required) and `group` work as above. Single na.op.gg links or Riot IDs, one per player in that order, also work.

The sheet is locked for writing during step 3 and the tag is re-checked, so two admins adding
teams at once can't collide ([[Bot Framework and Permissions]]).
