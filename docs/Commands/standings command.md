---
tags: [command, admin]
---
# /standings

**Who:** admin. **Code:** `standings` in `discordBot/src/commands/admin.rs`; `refresh_standings`
in `discordBot/src/league.rs`.

```text
/standings tournament:Unstoppable
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |

Use it after typing or fixing scores by hand on the [[Weekly Schedule Tab]].

## What it does
1. Recounts every team's W and L from all the scores on the schedule and writes them on the
   [[Teams and Standings Tab]].
2. Moves each group's rows into standings order ([[Standings and Tiebreakers]]).
3. Replies, and posts to the log channel, with each record that changed ("GGS 1-2 → 2-2").

It also lists scores it couldn't count, with the week and teams: only one side filled in, a level
score, text such as `FF`, a missing team, or a tag that isn't on the Teams tab.

## Rules
- The schedule always wins: a W or L typed straight into the Teams tab is overwritten.
- It doesn't pair the next Swiss week or seed the playoffs; a regular-season [[reportmatch command]]
  does that ([[Season Progression]]). If the last scores of the season were typed by hand, run
  [[seedplayoffs command]] afterwards.
- If the playoffs are already seeded, the seeds stay as they are and the reply says so.
