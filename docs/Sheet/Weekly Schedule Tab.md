---
tags: [sheet]
---
# Weekly Schedule Tab

Code: `discordBot/src/sheet/schedule_tab.rs` (`ScheduleTab`).

## Layout
```text
        B      C   D   E       F(black)  G ...
Row 2   Week 1 (merged B:E)              Week 2
Row 3   September 12 (merged)            September 19
Row 4   RFO    0   2   RWZ               RFO  …
Row 5   CBT    2   0   RIBS              …
…
Notes   "Matches that are highlighted in black will be streamed…"
```
Each week is a block of 4 columns (left team, left score, right score, right team) followed by a
black spacer column; blocks repeat every 5 columns from column B. **The team on the left has
blue side in game 1.**

With groups, each week lists Group A's matches first, then Group B's, in the same column (as on
the Mythical sheet). Where each group's rows start is stored in `group_rows`
([[Season Discovery and Metadata]]).

## Parsing
- The header row is the first row containing `Week N` cells; each such cell starts a block.
- Match rows run from two rows below the header until the first note sentence or a row that
  is black across the whole week block (the bottom frame; a streamed match is black only in
  its team cells, so it doesn't end them), or exactly
  `match_rows` rows if the bot recorded that number.
- A match is a **pairing** when both team cells are filled, and **reported** when both scores are
  numbers. Its result is whoever has more games.
- After typing scores by hand, run [[standings command]] to update the teams' records.

## Generating (`write_plan`)
Used by [[generatematches command]]:
1. Inserts or deletes **match rows** (new rows copy the formatting of the row above).
2. Adds or removes **week blocks**: new columns get week 1's formatting copied across, and the
   week and date cells are merged.
3. Makes every week look alike:
   - every week block gets **Week 1's column widths** (copying formatting doesn't copy widths);
   - every match row gets the **first match row's height**;
   - every match cell gets the sheet's **usual colours with black text**: team cells the most
     common team-cell colour, score cells the most common score-cell colour (black is ignored,
     and ties go to the lighter colour). Highlights left in the template (black = streamed,
     grey = backup, white text) don't carry over. Borders, alignment and bold are kept.
4. Writes "Week N", dates (e.g. `September 12`), team tags; clears scores.

Streamed (black) and backup (grey) highlights are set by hand after generating; regenerating
with `overwrite` resets them.

Other writes:
- `write_scores`: one match's two scores ([[reportmatch command]]).
- `write_pairings`: a later Swiss round into an existing week ([[Season Progression]]).

Highlighting streamed or backup matches (black/grey) is still done by hand.
