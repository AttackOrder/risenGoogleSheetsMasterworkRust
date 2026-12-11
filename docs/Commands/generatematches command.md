---
tags: [command, admin]
---
# /generatematches

**Who:** admin. **Code:** `generatematches` in `discordBot/src/commands/admin.rs`.

```text
/generatematches start_day:12 start_month:9
/generatematches start_day:15 start_month:10 format:Swiss swiss_rounds:4 playoff_teams:8
```

| Option | Required | Meaning |
|---|---|---|
| `start_day`, `start_month` | yes | first match date; the year is the season's year |
| `format` | no | Round robin (default) or Swiss ([[Pairings]]) |
| `swiss_rounds` | no | Swiss only; default ceil(log₂(teams)) |
| `playoff_teams` | no | override the default playoff size ([[Playoffs and Seeding]]) |
| `overwrite` | no | `True` to replace a schedule that already has results |
| `tournament` | no | see [[Commands Overview]] |

Matches are on the **weekday of the start date** (e.g. Saturdays for Sept 12, 2026), at
`match_time` ([[Configuration]]).

## Flow
1. Refuses if any score is already on the schedule, unless `overwrite: True`.
2. Deletes empty team rows on the Teams tab, then reads the groups. Every group needs at least two
   teams.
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
   ([[Season Discovery and Metadata]]).
9. Replies with a summary: weeks and dates, playoff rounds and dates, and every skipped date with
   its reason.

Swiss weeks after the first stay empty until they're paired automatically ([[Season Progression]]).
