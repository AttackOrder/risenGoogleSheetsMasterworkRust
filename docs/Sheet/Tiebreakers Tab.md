---
tags: [sheet]
---
# Tiebreakers Tab

Code: `discordBot/src/sheet/tiebreakers.rs`.

Holds the results of tiebreaker matches. It **stays empty unless tiebreakers are played**.

```text
Tiebreakers
Match         | Winner | Score | Loser | Reported  | Screenshot
Tiebreaker 1  |        |       |       |           |
Tiebreaker 2  | GGS    | 1-0   | TF    | 1/5/2027  | Screenshot (link)
Tiebreaker 3  |        |       |       |           |
```

- [[newseason command]] adds the tab to every new season. Sheets made before it existed get it the
  first time a tiebreaker is reported.
- `/reportmatch week:tiebreaker1` … `tiebreaker3` fills that row ([[reportmatch command]]). A
  tiebreaker is reported as 1-0 (one game) or as a regular-season series score.
- A row that's already filled can only be replaced by an admin.
- Values are written as plain text, so a score like `2-1` never becomes a date.
- The results don't change standings or seeds by themselves. If a tiebreaker decides seeding,
  reorder the tied teams on the [[Teams and Standings Tab]] and run [[seedplayoffs command]].
