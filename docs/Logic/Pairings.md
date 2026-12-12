---
tags: [logic]
---
# Pairings

Code: `discordBot/src/schedule/pairing.rs`. A pairing `(left, right)` means **left has blue side
in game 1**. With groups, each group is paired separately.

## Round robin
`round_robin(teams)` uses the circle method: every team plays every other team once.
- Even count *n*: *n − 1* weeks, everyone plays every week.
- Odd count: *n* weeks, one team sits out each week.

### Blue-side balance
`balance_round_robin` guarantees every team's blue and red counts differ by **at most one**. It
treats the season as a graph (teams = points, matches = lines), walks an Euler circuit through
it, and gives blue side to the team the walk leaves from. With an even number of teams, temporary
extra lines first make every team's line count even, which is what makes the guarantee hold.

## Swiss
Chosen with `format: Swiss` on [[generatematches command]].
- **Rounds**: `swiss_rounds` option, or by default ceil(log₂(teams)), e.g. 3 for 8 teams,
  4 for 9–16. With groups, the largest group sets the count, and every group plays that many.
- **Week 1** (`swiss_first_round`): the top half plays the bottom half in sheet order
  (registration order): 1 v 5, 2 v 6, 3 v 7, 4 v 8. With an odd count the last team sits out.
- **Later weeks** (`swiss_pairings`): teams are ranked by standings and paired with the next
  team they haven't played yet, searching with backtracking to avoid any rematch. If no
  rematch-free pairing exists, adjacent teams are paired.
- **Byes** (odd count): the lowest-ranked team that hasn't had a bye sits out. A bye gives no win
  or loss.
- **Sides** (`balance_sides`): the team that has had blue side less often goes left.

Later rounds are paired automatically when the previous week is fully reported; see
[[Season Progression]].

Tests check round robin completeness, no rematches and side balance for 2–14 teams, plus Swiss
byes and rematch avoidance ([[Testing]]).
