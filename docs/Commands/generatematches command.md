---
tags: [command, admin]
---
# /generatematches

**Who:** admin. **Code:** `generatematches` in `discordBot/src/commands/admin.rs`; the
schedule is worked out by `plan_season` in `discordBot/src/schedule/plan.rs`.

```text
/generatematches tournament:Unstoppable start_day:12 start_month:9
/generatematches tournament:Unstoppable start_day:5 start_month:1 start_year:2027
/generatematches tournament:Unstoppable start_day:15 start_month:10 format:Swiss swiss_rounds:4 playoff_teams:8
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |
| `start_day`, `start_month` | yes | first match date |
| `start_year` | no | year of the first match; default: whichever year puts that date nearest to today (a December start in December is this year, a January start in December is next year) |
| `format` | no | Round robin (default) or Swiss ([[Pairings]]) |
| `swiss_rounds` | no | Swiss only; default ceil(log₂(teams)), counting the largest group's teams |
| `playoff_teams` | no | override the default playoff size ([[Playoffs and Seeding]]) |
| `overwrite` | no | `True` to replace a schedule that already has results |

Matches are on the **weekday of the start date** (e.g. Saturdays for Sept 12, 2026), at
`match_time` ([[Configuration]]).

## Flow
1. Refuses if any score is already on the schedule, unless `overwrite: True`.
2. Reads the groups and checks everything before touching the sheet: every group needs at least
   two teams, and the playoff size must be between 2 and the number of teams. A rejected run
   changes nothing. Then it deletes empty team rows on the Teams tab.
3. **Pairings**, per group: full round robin with balanced blue side, or Swiss week 1 only
   ([[Pairings]]).
4. **Dates**: weekly from the start date, skipping holidays and blackouts
   ([[Calendar and Holidays]]).
5. **Weekly Schedule**: resized to the needed weeks and match rows, then filled
   ([[Weekly Schedule Tab]]).
6. **Playoff Bracket**: drawn empty for the playoff size, with round names, dates (weekly after
   the regular season, also skipping blackouts) and a note about qualification, byes and side
   selection ([[Playoff Bracket Tab]]).
7. Writes the first playoff date under "Playoffs begin" on the Teams tab.
8. Saves format, dates, row layout and bracket structure in the sheet
   ([[Season Discovery and Metadata]]). The schedule part is saved right after step 5, so the
   sheet and the saved season data agree even if the bracket step fails.
9. Replies with a summary: weeks and dates (with the year), playoff rounds and dates, and every
   skipped date with its reason. It warns when the first week is in the past.

Swiss weeks after the first stay empty until they're paired automatically ([[Season Progression]]).
