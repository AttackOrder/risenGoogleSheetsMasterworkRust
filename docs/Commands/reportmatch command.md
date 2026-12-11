---
tags: [command, captain]
---
# /reportmatch

**Who:** the captain of either team, or an admin. **Code:** `reportmatch` in
`discordBot/src/commands/captain.rs`.

```text
/reportmatch screenshot:<image> winning_team_tag:GGS losing_team_tag:TF
             winning_team_record:2 losing_team_record:1
```

| Option | Required | Meaning |
|---|---|---|
| `screenshot` | yes | an image of the result |
| `winning_team_tag` / `losing_team_tag` | yes | team tags |
| `winning_team_record` / `losing_team_record` | yes | **games won in the series**, e.g. 2 and 1 |
| `tournament` | no | see [[Commands Overview]] |

## Flow
```mermaid
flowchart TD
    A[Check: two different teams, image attached] --> B[Caller is a captain of either team, or admin]
    B --> C{Unplayed playoff match between them?}
    C -- yes --> P[Playoff, best of 5]
    C -- no --> D[Regular season, best of 3]
    P --> E[Validate score: winner has exactly 3, loser at most 2]
    D --> E2[Validate score: winner has exactly 2, loser at most 1]
    E --> U[Upload screenshot]
    E2 --> U
    U --> W{Which?}
    W -- playoff --> WB[Write result in bracket, redraw]
    W -- regular --> WS[Write scores, refresh standings, advance season]
    WB --> L[Reply + log channel with screenshot link]
    WS --> L
```

## Finding the match
- **Playoffs** (once seeded): the unplayed bracket match with both teams in it.
- **Regular season**: the earliest week with this pairing that has no scores yet. Scores go in the
  right columns whichever side the winner was on ([[Weekly Schedule Tab]]).

## Already reported
A second report of the same match is **refused**, unless it comes from an admin, in which case it
**replaces** the result (the latest matching match, for corrections).

## Screenshot
Uploaded to the season's "<title> Screenshots" folder on the Shared Drive, named like
`Week 3 - GGS 2-1 TF.png` or `Semifinals - GGS 3-0 CBT.png`. The link is posted in the log channel.

## Afterwards
- Regular season: W/L and row order update ([[Standings and Tiebreakers]]); the next Swiss round
  may be paired, or the playoffs seeded when the last match is in ([[Season Progression]]).
  Unbreakable ties are flagged with a pointer to [[seedplayoffs command]].
- Playoffs: the winner moves into their next match (reply says against whom and when), or the
  champion is announced after the final. Reporting also lifts that team's [[Roster Lock]].
