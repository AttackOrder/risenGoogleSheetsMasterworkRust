---
tags: [command, captain]
---
# /reportmatch

**Who:** the captain of either team, or an admin. **Code:** `reportmatch` in
`discordBot/src/commands/captain.rs`.

```text
/reportmatch tournament:Unstoppable week:3 screenshot:<image> winning_team_tag:GGS losing_team_tag:TF
             winning_team_record:2 losing_team_record:1
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |
| `week` | yes | `1`, `2`… (or `week 3`), `quarterfinals`, `semifinals`, `finals`, `round of N` (the bracket's own name, e.g. `round of 12`, or its size, `round of 16`), or `tiebreaker1`–`tiebreaker3`. Also accepted: `qf`, `semis`, `final`, `tiebreaker 2`, `tb2`; any case |
| `screenshot` | yes | an image of the result |
| `winning_team_tag` / `losing_team_tag` | yes | team tags |
| `winning_team_record` / `losing_team_record` | yes | **games won in the series**, e.g. 2 and 1 |

## Flow
```mermaid
flowchart TD
    A[Check: week understood, two different teams, image attached] --> B[Caller is a captain of either team, or admin]
    B --> W{week}
    W -- number --> D[Their match in that week]
    W -- playoff round --> P[Their match in that round]
    W -- tiebreaker N --> T[Row N of the Tiebreakers tab]
    D --> E2[Score: winner exactly 2, loser at most 1 in a best of 3]
    P --> E[Score: winner exactly 3, loser at most 2 in a best of 5]
    T --> E3[Score: 1-0, or a regular-season score]
    E2 --> U[Upload screenshot]
    E --> U
    E3 --> U
    U --> X{Write}
    X -- week --> WS[Write scores, refresh standings, advance season]
    X -- playoff --> WB[Write result in bracket, redraw]
    X -- tiebreaker --> WT[Write winner, score, loser, date, screenshot link]
    WS --> L[Reply + log channel with screenshot link]
    WB --> L
    WT --> L
```
Every check happens before the screenshot is uploaded, so a rejected report changes nothing and
the reply says why. Problems with the result itself (unknown week, wrong teams for that week or
round, impossible score, already reported) start with "Result not recorded".

Series lengths come from `regular_best_of` (default 3) and `playoff_best_of` (default 5) in the
[[Configuration]].

## Finding the match
- **Week N**: the match between the two teams in that week. If they don't play that week, the
  reply says which week they do play. Scores go in the right columns whichever side the winner
  was on ([[Weekly Schedule Tab]]).
- **Playoff round**: needs the playoffs seeded. The match in that round with both teams in it; if
  the bracket has no such round, the reply lists its rounds.
- **Tiebreaker N**: row N of the [[Tiebreakers Tab]] (added to the sheet if it's missing).
  Tiebreaker results don't reseed the playoffs: if one decides seeding, an admin reorders the tied
  teams on the Teams tab and runs [[seedplayoffs command]]. The reply says so.

## Already reported
A second report of the same match (or tiebreaker) is **refused**, unless it comes from an admin, in
which case it **replaces** the result, for corrections.

## Screenshot
Uploaded to the season's "<title> Screenshots" folder in the seasons folder, named like
`Week 3 - GGS 2-1 TF.png`, `Semifinals - GGS 3-0 CBT.png` or `Tiebreaker 1 - GGS 1-0 TF.png`. The link is posted in the log channel.

## Afterwards
- Regular season: W/L and row order update ([[Standings and Tiebreakers]]); the next Swiss round
  may be paired, or the playoffs seeded when the last match is in ([[Season Progression]]).
  Unbreakable ties are flagged with a pointer to [[seedplayoffs command]].
- Playoffs: the winner moves into their next match (reply says against whom and when), or the
  champion is announced after the final. Reporting also lifts that team's [[Roster Lock]].
