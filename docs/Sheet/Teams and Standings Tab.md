---
tags: [sheet]
---
# Teams and Standings Tab

Code: `discordBot/src/sheet/teams.rs` (`TeamsTab`).

## Layout (from the Unstoppable template)
```text
Row 1   |       | ABRV. | W | L | Manager | Top | Jungle | Mid | ADC | Support | Sub 1…Sub 5 | op gg | Manager ID (hidden)
Row 3   | Division A
Row 4+  | team rows…
        | (black separator row)
Footer  | Discord: …  | Playoffs begin | Rostered Player | Growth Clause | New Player | …
        | Rules: …    | 11/7/2026      | (notes)
```
- Column A is the team name. Other columns are found by header text; accepted aliases include
  `ABRV`/`Tag`, `ADC`/`Bot`/`Bottom`, `Support`/`Supp`, `Manager`/`Captain`, `op gg`/`opgg`.
- A group block starts with a row like `Division A`, `Group B` or `/ Group A`. More groups can be
  added below the first; the word (Division/Group) is kept from the sheet.
- The team area ends at the black separator row or the "Discord:" row.

## Player cells
- The cell shows the player's **first account** (`Name#Tag`).
- If the player has alts, the cell **links to a multi-op.gg search** of all their accounts.
  When reading, the bot gets the full account list back from that link.
- Background colour comes from the footer legend:
  - **purple**: added by [[addteam command]], not vetted yet ([[vet command]] checks these)
  - **red**: failed vetting; the cell note says why
  - **Rostered Player**: vetted original roster
  - **New Player**: added later by [[replacemember command]] or [[subin command]]
  - **Growth Clause**: `/checkgrowth` found the player above the cap ([[Autovetter]])
  - Purple and red come from optional "Pending Vetting" / "Failed Vetting" legend cells, else
    light purple 2 and light red 1

## Other columns
- **op gg**: a multi-search link of the five starters' main accounts, rewritten whenever a
  starter changes.
- **Manager**: the manager's Discord username. **Manager ID** (hidden): their Discord user ID,
  which is how captains are recognised ([[Bot Framework and Permissions]]). Both are written by
  [[addteam command]] and changed with [[changecaptain command]].
- **W / L**: series wins and losses, recomputed from the schedule after each report and by
  [[standings command]]. Anything typed here by hand is overwritten.

## Operations
| Function | What it does |
|---|---|
| `ensure_free_row(group)` | makes sure the group has an empty row: inserts one after the group with the group's first team row's formatting (inserted rows don't inherit borders), or creates the group (copies the first group's header row and a team row's formatting) |
| `free_row(group)` | first empty row of a group |
| `new_team_requests` | writes a whole team row |
| `player_cell_request` | writes one player cell (text, link, colour) |
| `opgg_request` | rewrites the op gg link |
| `manager_requests` | writes a new manager's name and Discord ID ([[changecaptain command]]) |
| `standings_requests` | writes W/L, then **moves rows** so each group is in standings order ([[Standings and Tiebreakers]]); rows keep their formatting and links |
| `delete_empty_rows_requests` | removes empty team rows (used by [[generatematches command]]) |
| `who_has(account)` | which team and slot already has an account (duplicate checks) |

Admins can reorder rows by hand; the bot's seeding uses the current row order
([[seedplayoffs command]]).
