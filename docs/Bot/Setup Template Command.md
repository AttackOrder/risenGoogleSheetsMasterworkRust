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
1. Copies the source sheet into the shared folder as **"TEMPLATE - Season Sheet"**.
2. **Teams and Standings**: keeps only the first group, clears every team row (values and
   links), resets player cells to the "Rostered Player" colour, adds a **hidden "Manager ID"
   column** after "op gg", clears the "Playoffs begin" date.
3. **Weekly Schedule**: clears dates, teams and scores (keeps the "Week N" headers) and resets
   team cells to the normal light green (removes "streamed" black highlights).
4. **Playoff Bracket**: clears match cells and dates, unmerges them, resets colours.
5. **TOURNAMENT CODES**: leaves only the "Codes" title and the "Matchup | Game 1…" header.
6. **GC Tracker**: clears it and writes the header `Player | Peak Rank | Team | Tag | Added`.
7. Prints the new id to put in `config.toml` as `template_spreadsheet_id`.

Everything else (formatting, conditional colours, the notes, the legend, the rules link) stays.
You can edit the template afterwards; each new season copies whatever it contains.

Related: [[Season Sheet Layout]], [[Teams and Standings Tab]], [[GC Tracker Tab]].
