---
tags: [sheet]
---
# Season Sheet Layout

Code: `discordBot/src/sheet/`. Every season sheet is a copy of the template (see
[[Setup Template Command]]) and has the seven tabs below (one hidden). Tab names must stay exactly as below.

| Tab | Note | Written by |
|---|---|---|
| Teams and Standings | [[Teams and Standings Tab]] | /addteam, /changecaptain, /replacemember, /subin, /reportmatch (W/L, order) |
| Weekly Schedule | [[Weekly Schedule Tab]] | /generatematches, /reportmatch, Swiss pairing |
| Playoff Bracket | [[Playoff Bracket Tab]] | /generatematches, seeding, playoff reports |
| TOURNAMENT CODES | [[Tournament Codes Tab]] | /generatecodes |
| GC Tracker | [[GC Tracker Tab]] | /addteam, /replacemember, /subin (growth-clause players) |
| Tiebreakers | [[Tiebreakers Tab]]; empty unless tiebreakers are played | /newseason (adds it), /reportmatch week:tiebreaker1–3 |
| Bot Settings (hidden) | `Rank cap` row read by vetting ([[Autovetter]]); created if missing | /newseason, /setrankcap |

## How the bot finds things
The code locates the layout by **labels**, not fixed addresses:

| Looks for | To find |
|---|---|
| a header cell "Top" | the Teams header row and all its columns |
| "Division A" / "Group B" rows | group blocks |
| a black cell in column A | end of the team area |
| "Rostered Player", "Growth Clause", "New Player" | legend colours to paint player cells |
| "Playoffs begin" | the cell under it gets the playoff start date |
| "Week 1", "Week 2", … | week blocks on the schedule |
| "Qualification" | bracket header row; rounds start in the next column |

So moving the footer, renaming a group, or changing legend colours in the template works without
code changes. Renaming tabs or those labels does not.

## Reading and writing
- Reads use `sheet_grid` (text + link + background colour), see [[Google API Client]].
- Structural changes (insert/delete rows and columns, copy formatting, merges, row moves) go in
  one `batchUpdate` so they apply atomically.
- Values are written with `values_write` (RAW for text, USER_ENTERED for numbers and dates).
