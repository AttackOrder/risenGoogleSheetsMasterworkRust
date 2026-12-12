---
tags: [logic]
---
# Standings and Tiebreakers

Code: `discordBot/src/schedule/standings.rs`; applied to the sheet by `refresh_standings` in
`league.rs` ([[Season Progression]]).

## Order within a group
1. **Series wins** (more is better), then series losses (fewer is better).
2. **Head-to-head** among the tied teams only: series wins against each other.
3. **Game differential** over the whole season (games won − games lost).
4. Still tied: the **current order on the sheet** is kept. When the playoffs get seeded, these
   unresolved ties are listed in the log channel ([[reportmatch command]]).

Point 4 is how "an admin decides": the admin drags the rows into the order they choose on the
[[Teams and Standings Tab]]. Because the sort is stable, later re-sorts keep that order as long as
the teams stay tied. If the playoffs were already seeded, run [[seedplayoffs command]].

## When standings update
After every regular-season [[reportmatch command]], and when an admin runs [[standings command]]:
- W and L are recomputed from all scores on the [[Weekly Schedule Tab]] (so hand edits to scores
  are picked up);
- each group's rows are moved into standings order, keeping formatting and links.

## Example (from the tests)
A, B, C, D all play each other; A and B finish 2–1, C and D 1–2. B beat A, and D beat C, so the
order is B, A, D, C. Two teams with no games at all stay in sheet order and are flagged as an
unresolved tie.
