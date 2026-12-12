---
tags: [bot, setup]
---
# Setup Template Command

Code: `discordBot/src/setup.rs`. Run once:

```text
risen-bot setup-template <source_spreadsheet_id>
```

Usually the source is Fall 2026 Unstoppable (`1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI`).
Step-by-step use is in the [[Setup Guide]].

## What it does
1. Copies the source sheet into the configured folder as **"TEMPLATE - Season Sheet"**.
2. **Teams and Standings**: keeps only the first group, clears every team row (values and
   links), resets player cells to the "Rostered Player" colour, adds a **hidden "Manager ID"
   column** after "op gg", clears the "Playoffs begin" date. In the footer it clears every
   **free-text note** (e.g. "Matches @ 8PM ET"), keeping only the labels "Discord:", "Rules:",
   "Playoffs begin", the three legend labels, and the Discord and rules links next to them.
3. **Weekly Schedule**: clears dates, teams and scores (keeps the "Week N" headers) and resets
   team cells to the normal light green (removes "streamed" black and "backup" grey
   highlights). The **note rows** under the matches are removed; the first one is kept, empty
   and black, as the bottom frame.
4. **Playoff Bracket**: empties everything between the round headers and the black frame
   (results, `TBD`s, stray notes, highlights, merges), the round dates, and the
   qualification note. Round headers stay; [[generatematches command]] redraws the rest.
5. **TOURNAMENT CODES**: leaves only the "Codes" title and the "Matchup | Game 1…" header.
6. **GC Tracker**: clears it and writes the header `Player | Peak Rank | Team | Tag | Added`.
7. **Tiebreakers** (if the source sheet has the tab): empties the result rows; the labels stay.
8. **Every tab**: removes Google cell notes (the corner triangles) and stray text in A1.
9. Prints the new id to put in `config.toml` as `template_spreadsheet_id`.

Formatting, colours, the legend, and the Discord and rules links stay. Add any notes you want
every season to have by editing the template afterwards; each new season copies whatever it
contains. Notes written by the bot (the bracket's qualification note) come back when
[[generatematches command]] runs.

Related: [[Season Sheet Layout]], [[Teams and Standings Tab]], [[GC Tracker Tab]].
