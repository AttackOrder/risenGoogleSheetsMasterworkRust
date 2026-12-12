---
tags: [command, admin]
---
# /newseason

**Who:** admin. **Code:** `newseason` in `discordBot/src/commands/admin.rs`.

```text
/newseason season:Fall year:2026 tournament_name:Unstoppable
```

| Option | Required | Meaning |
|---|---|---|
| `season` | yes | e.g. Fall, Winter |
| `year` | yes | 2000–2100; also the year used for match dates |
| `tournament_name` | yes | e.g. Unstoppable, Mythical |
| `rank_cap` | no | cap for vetting: `Emerald 1`, `Master 399 LP`, `GM cutoff` or `none`; default from `[vetting.rank_caps]` for this tournament name, else `none` |

## What it does
1. Builds the title from `title_pattern` ([[Configuration]]): "Fall 2026 Unstoppable".
2. Refuses if an active sheet already has that title.
3. Marks any active season of the **same tournament** as inactive (other tournaments are left
   alone).
4. Copies the template into the Shared Drive folder and tags it as the tournament's active season
   ([[Season Discovery and Metadata]]).
5. Creates the folder **"Fall 2026 Unstoppable Screenshots"** for [[reportmatch command]].
6. Saves the season's metadata in the sheet, and writes the rank cap to a hidden **Bot Settings**
   tab, where vetting reads it ([[Autovetter]]). Change it later with `/setrankcap`.
7. Makes the sheet viewable by anyone with the link. If the Shared Drive forbids that, it warns
   you to share by hand; the season is still created.
8. Replies with the link and posts to the log channel.

## Needs
`template_spreadsheet_id` set, from the [[Setup Template Command]].
