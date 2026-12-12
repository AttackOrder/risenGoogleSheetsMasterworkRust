---
tags: [command, admin]
---
# /generatecodes

**Who:** admin. **Code:** `generatecodes` in `discordBot/src/commands/admin.rs`.

```text
/generatecodes tournament:Unstoppable
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |

## Flow
1. Picks the **nearest match date from today on** (today counts, in the league's time zone),
   whether it's a regular-season week or a playoff round.
2. Collects that date's matches:
   - regular week: every pairing on the [[Weekly Schedule Tab]] (refused if the week isn't paired
     yet, e.g. a future Swiss round);
   - playoff round: every match whose two teams are known; matches still waiting on a result are
     listed as skipped.
3. Asks the code provider for **one code per possible game**: 3 per best-of-three, 5 per
   best-of-five ([[Riot Tournament Codes]]).
4. Replaces the [[Tournament Codes Tab]] with those rows.
5. Replies with counts and posts to the log channel.

> [!warning]
> Codes are placeholders until the Riot API is connected.
