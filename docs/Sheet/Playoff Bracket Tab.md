---
tags: [sheet]
---
# Playoff Bracket Tab

Code: `discordBot/src/sheet/bracket.rs` (`BracketTab`). Logic: [[Playoffs and Seeding]].

## Layout
```text
         B               C                    D                 E
Row 2    Qualification   Quarterfinals (BO5)  Semifinals (BO5)  Finals (BO5)
Row 3    (merged)        November 7           November 14       November 21
Row 4    note text…
Row 5+                   match cells drawn as a bracket tree
         (black frame row at the bottom)
```
- The "Qualification" cell marks the header row; round columns start right of it.
- The note cell (under "Qualification") explains qualification, byes and side selection.
- The frame row is the first row that is black in the first round column **and** under
  "Qualification" (or across every round column). A streamed match highlighted black is
  only one cell, so it isn't mistaken for the frame.

## Drawing the bracket (`write_layout`)
Called by [[generatematches command]] for any bracket size:
1. Adds rows if the bracket is taller than the frame, adds/removes round columns.
2. Clears and recolours the round area (including text colours, text sizes under the headers and
   boxes drawn inside it, but not the black frame), stretches the note's merged cell down to the
   frame, then paints each real match cell blue.
3. Writes round names (e.g. `Quarterfinals (BO5)`, `Round of 12 (BO5)`), dates, and the note.
4. Writes every match cell.

The matches form a sideways **V** that narrows to the final, centred in the frame
(`bracket_shape` in `schedule/playoffs.rs`, `BracketTab::cells`):
```text
#4 vs #5
            #1 vs TBD
                         TBD vs TBD
            #2 vs TBD
#3 vs #6
```
- Up to 6 teams: straight sides, one empty row between steps.
- 7 or more: a tree, each match halfway between the two that feed it.
- First-round matches against a bye are not drawn; the seeded team appears directly in the next
  round, and the one match that feeds it goes on the outer side.

A bracket keeps the positions it was drawn with (they're saved with the season), so an existing
season only changes when [[generatematches command]] is run again.

## Cell text
| State | Example |
|---|---|
| before seeding | `#3 Seed vs #6 Seed`, `#1 Seed vs TBD` |
| seeded | `TF vs RFO`, `GGS vs TBD` |
| reported | `TF 3-2 RFO` (winner first) |

Results are read back by parsing `TAG n-n TAG` from each match cell, so an admin can correct a
result by editing the cell; the bot redraws everything from the cells on the next report
(`write_matches`).
