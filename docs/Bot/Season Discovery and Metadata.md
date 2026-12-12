---
tags: [bot, google]
---
# Season Discovery and Metadata

Code: `discordBot/src/season.rs`.

## Finding active seasons
When [[newseason command]] copies the template, it sets Drive **`appProperties`** on the new file:

| Property | Value |
|---|---|
| `risenKind` | `season` |
| `risenActive` | `true` / `false` |
| `risenTournament` | tournament name, lowercased (e.g. `unstoppable`) |

`active_season_files` lists spreadsheets in the shared folder with `risenKind=season` and
`risenActive=true`. Starting a new season of a tournament sets the previous one to
`risenActive=false`, so there is one active season per tournament, but several tournaments can
be active at once.

`resolve(tournament)` picks the season a command works on:
- with a tournament name or a sheet's full title: that season (the newest, if a failed
  `/newseason` left two of the same tournament active);
- without: the only active season, or an error listing them if there are several.

`appProperties` are only visible to the Google Cloud app that set them (the bot), so people
editing the Drive don't see or disturb them.

## Bookkeeping inside the sheet: `SeasonMeta`
Stored as JSON in spreadsheet-level developer metadata under the key `risenSeason`:

| Field | Set by | Meaning |
|---|---|---|
| `tournament`, `season`, `year` | /newseason | identity |
| `screenshots_folder_id` | /newseason | where /reportmatch uploads screenshots |
| `format` | /generatematches | round robin or Swiss |
| `swiss_rounds` | /generatematches | Swiss round count |
| `match_dates` | /generatematches | one date per regular-season week |
| `match_rows` | /generatematches | match rows per week on the schedule tab |
| `group_rows` | /generatematches | each group's first row and match count within a week |
| `playoff_teams_override` | /generatematches | admin's playoff size, if given |
| `playoff` | /generatematches, seeding | bracket structure, round names and dates, seeds ([[Playoffs and Seeding]]) |

Scores and results are **not** stored here; they're always read from the cells. The metadata only
holds structure the cells can't express.
