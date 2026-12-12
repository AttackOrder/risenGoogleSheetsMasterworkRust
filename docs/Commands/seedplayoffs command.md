---
tags: [command, admin]
---
# /seedplayoffs

**Who:** admin. **Code:** `seedplayoffs` in `discordBot/src/commands/admin.rs`.

```text
/seedplayoffs tournament:Unstoppable
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |

Re-seeds the playoff bracket from the **current row order** of each group on the
[[Teams and Standings Tab]].

## When to use it
Seeding happens automatically when the last regular-season result is reported
([[Season Progression]]). If the tiebreakers couldn't separate some teams, the log channel says
so ([[Standings and Tiebreakers]]). To decide the tie:
1. drag those teams' rows into the order you choose;
2. run `/seedplayoffs`.

It can also seed early, for example if an admin wants to fill the bracket before the last results.

## Rules
- Needs a bracket from [[generatematches command]].
- Refused once any playoff result is in; edit the bracket cells by hand then.
- Seeding rules: [[Playoffs and Seeding]].
