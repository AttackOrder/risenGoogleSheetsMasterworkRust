---
tags: [command, admin]
---
# /newseason

**Who:** admin. **Code:** `newseason` in `discordBot/src/commands/admin.rs`.

```text
/newseason season:Fall year:2026 tournament_name:Unstoppable rank_cap:Emerald 1
```

| Option | Required | Meaning |
|---|---|---|
| `season` | yes | e.g. Fall, Winter |
| `year` | yes | 2000–2100 |
| `tournament_name` | yes | e.g. Unstoppable, Mythical |
| `rank_cap` | yes | highest rank allowed when vetting: `Emerald 1`, `Master 399 LP`, `GM cutoff` or `none`. Anything else is refused before a sheet is made. The usual caps are listed in [[Autovetter]] |

## What it does
1. Builds the title from `title_pattern` ([[Configuration]]): "Fall 2026 Unstoppable".
2. Refuses if an active sheet already has that title.
3. Copies the template into the seasons folder (`shared_folder_id`), tagged as the tournament's season but
   **inactive** for now ([[Season Discovery and Metadata]]).
4. Creates the folder **"Fall 2026 Unstoppable Screenshots"** for [[reportmatch command]].
5. Saves the season's metadata in the sheet, writes the rank cap to a hidden **Bot Settings**
   tab, where vetting reads it ([[Autovetter]]; change it later with `/setrankcap`), and adds an
   empty [[Tiebreakers Tab]] (emptying one copied from the template).
6. Marks the new sheet active.
7. Only then marks any active season of the **same tournament** inactive (other tournaments are
   left alone). If that fails, the reply warns: both stay active, and the tournament
   name means the new (newest) season; the old one is still reachable by its full title. Moving the old sheet out of
   the seasons folder retires it.
8. Makes the sheet viewable by anyone with the link. If the Drive forbids that (some Shared Drives do), it warns
   you to share by hand; the season is still created.
9. Replies with the link and posts to the log channel.

If any of steps 4–6 fails, the half-made sheet is moved to the trash and the current season stays
as it was, so the command can simply be run again.

## Needs
`template_spreadsheet_id` set, from the [[Setup Template Command]].
