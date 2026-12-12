---
tags: [command, captain]
---
# /replacemember

**Who:** that team's captain, or an admin. **Code:** `replacemember` / `replace_slot`
in `discordBot/src/commands/captain.rs`.

```text
/replacemember tournament:Unstoppable team_tag:GGS player_role:Mid new_player:https://op.gg/lol/summoners/na/Chosen-SKT
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |
| `team_tag` | yes | the team's tag; you must be its captain, or an admin |
| `player_role` | yes | Top, Jungle, Mid, Bottom or Support |
| `new_player` | yes | na.op.gg link, multi.op.gg link (the player's main and alts) or Riot ID ([[op.gg Parsing]]) |
| `override` | no | admins only: `True` skips vetting (after checking a held or denied player by hand); the log says so |

## Flow
1. Parses the new player and finds the team, checking you may change it ([[Bot Framework and Permissions]]).
2. Refuses if the team is under the playoff [[Roster Lock]] (admins exempt).
3. Duplicate check:
   - already in that same role → refused;
   - **on your own bench** → allowed: they move up and their sub slot is emptied;
   - on any other team or slot → refused.
4. Vets the new player ([[Autovetter]]). Denied → private reply, roster unchanged. Manual
   review → roster unchanged and the log channel is told; an admin can then make the change with
   `override: True` (logged).
5. Vetting takes minutes, so the duplicate check (step 3) runs again on a fresh copy of the
   roster before anything is written. If the roster changed meanwhile so the move is no longer
   allowed, nothing is written and the reply says why.
6. Approved:
   - the old player is **removed** and the new one written in the role, coloured **New Player**;
     any vetting note on the cell is cleared;
   - the team's "op gg" starters link is rewritten;
   - you get a reply and the log channel gets "GGS Mid: `old` replaced by `new`".

See also [[subin command]].
