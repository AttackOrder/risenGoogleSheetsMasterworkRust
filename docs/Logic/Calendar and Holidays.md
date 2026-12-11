---
tags: [logic]
---
# Calendar and Holidays

Code: `discordBot/src/schedule/calendar.rs`.

Matches are weekly, on the weekday of the start date given to [[generatematches command]]. Any
week whose match date falls in a blackout is **skipped**, and later weeks move back a week. The
same rule applies to playoff rounds, which start the week after the last regular-season week.

## Built-in holiday windows (US)
| Name | Window |
|---|---|
| New Year | Dec 31 – Jan 1 |
| Easter | Good Friday – Easter Sunday |
| Memorial Day | Saturday – Monday of Memorial Day weekend |
| Independence Day | Jul 3 – Jul 5 |
| Labor Day | Saturday – Monday of Labor Day weekend |
| Halloween | Oct 31 |
| Thanksgiving | Wednesday – Sunday of Thanksgiving week |
| Christmas | Dec 23 – Dec 26 |

Easter uses the standard Gregorian calculation. Windows that cross New Year are handled.

## Configuring
In `config.toml` ([[Configuration]]):
```toml
[schedule]
disabled_holidays = ["Halloween"]   # names from the table above

[[schedule.blackouts]]              # major events, e.g. Worlds or MSI finals
name = "Worlds Final"
start = 2027-11-06
end = 2027-11-07                    # optional, inclusive
```
Event dates change every year, so update the blackouts each season.

## Checked against the real sheets
The tests reproduce the Fall 2026 sheets exactly:
- **Unstoppable** (Saturdays from Sept 12): weeks Sept 12 – Oct 24; playoffs skip Halloween
  (Oct 31) → Nov 7, 14, 21.
- **Mythical** (Thursdays from Oct 15): weeks Oct 15 – Nov 12; playoffs skip Thanksgiving
  (Nov 26) → Nov 19, Dec 3, Dec 10.

`weekly_dates(start, count)` returns the dates plus the skipped dates and reasons, which
`/generatematches` reports back to the admin.
