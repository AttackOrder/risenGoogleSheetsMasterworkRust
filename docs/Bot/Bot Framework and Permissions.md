---
tags: [bot]
---
# Bot Framework and Permissions

Code: `discordBot/src/commands/mod.rs`.

## Startup (`run_bot`)
1. Builds the shared `Data` (below).
2. Creates a poise framework with all commands ([[Commands Overview]]).
3. On ready, **registers the slash commands in the configured server** (`register_in_guild`),
   so changes show up immediately instead of after Discord's global-command delay.
4. Uses only non-privileged gateway intents.

## Shared state: `Data`
| Field | Meaning |
|---|---|
| `cfg` | [[Configuration]] |
| `google` | [[Google API Client]] |
| `vetter` | client for the backend's `/vet` ([[Autovetter]]) |
| `codes` | the tournament code provider ([[Riot Tournament Codes]]) |
| `calendar` | holidays and blackouts ([[Calendar and Holidays]]) |
| `tz`, `match_time` | parsed from the config |
| per-sheet locks, cooldowns | see below |

### Per-sheet locks
`Data::lock(spreadsheet_id)` hands out one async mutex per spreadsheet. Every command that
writes to a sheet holds it while writing, so two commands never interleave edits on the same
sheet. Slow steps (vetting, uploads) happen before taking the lock where possible, and the sheet
is re-read after taking it.

## Who may do what
- **Admin**: has the role `admin_role_id` (`is_admin` / `require_admin`).
- **Captain**: their Discord ID is in a team's hidden "Manager ID" cell
  ([[Teams and Standings Tab]]).

`resolve_team(tournament, team)` finds the team a captain command acts on:
- with `team` given: admins only, that team in the resolved season;
- otherwise: searches the named tournament's active season for teams whose Manager ID is the
  caller. None → error; more than one (two teams in one season) → error saying an admin can act
  for them with `team`.

### Cooldown
Anyone without the admin role waits **5 seconds** between commands (`USER_COOLDOWN`). It's per
Discord user and shared by all commands, and starts when a command is accepted. Trying too early
gets a private "slow down: you can use another command in N seconds" and doesn't restart the wait.
Admins have no cooldown. `check_cooldown` runs before every command.

## Replies and logging
- Every command defers with an **ephemeral** (private) reply first, because sheet work can take
  longer than Discord's 3-second limit.
- `reply` sends private messages, split under Discord's 2,000-character limit.
- `log` posts to the log channel; failures there are logged but don't fail the command.
- Errors are caught centrally (`on_error`) and shown privately as `❌ <reason>`.
- `verdict_lines` formats autovetter results as one line per player: ✅/❌/🔍, slot, account,
  alt count, growth clause marker, reason, then any notes.
