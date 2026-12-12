---
tags: [command, admin]
---
# /changecaptain

**Who:** admin. **Code:** `changecaptain` in `discordBot/src/commands/admin.rs`.

```text
/changecaptain tournament:Unstoppable team_tag:GGS captain:@newcaptain
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |
| `team_tag` | yes | the team's tag, any case |
| `captain` | yes | Discord user picker: @ someone in the server |

## What it does
1. Finds the team in that tournament's active season.
2. Writes the new captain's Discord username in the **Manager** cell and their Discord user ID in
   the hidden **Manager ID** cell ([[Teams and Standings Tab]]). The ID is what captain commands
   check, so the old captain loses access and the new one gets it at once
   ([[Bot Framework and Permissions]]).
3. Replies and posts "captain changed from @old to @new" to the log channel.

## Rules
- Bots can't be captains.
- Picking the current captain changes nothing.
- If the new captain already captains another team in the same season, it still goes ahead but
  warns: [[replacemember command]] and [[subin command]] can't tell their teams apart, so an
  admin has to make their roster changes with the `team` option.
- The sheet is locked while writing, like every roster change.
