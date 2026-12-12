# Risen League Bot

A Discord bot and server backend, written in Rust, that run League of Legends seasons on
Google Sheets. Sheets are laid out like **Fall 2026 Unstoppable**: rosters and standings,
a weekly schedule, a playoff bracket, tournament codes and a growth-clause tracker.

| Folder | Crate | What it is |
|---|---|---|
| `discordBot/` | `risen-bot` | Slash commands, Google Sheets/Drive, scheduling |
| `serverBackend/` | `risen-backend` | HTTP server hosting the autovetter (`POST /vet`) |
| `shared/` | `risen-shared` | op.gg link parsing and autovetter request/response types |
| `docs/` | | Obsidian vault documenting every part of the project |

`/vet` sends the purple (not yet vetted) names `/addteam` writes to the backend's autovetter,
and `/replacemember` and `/subin` vet the new player before changing a roster. The autovetter checks solo queue
ranks (League of Graphs, and op.gg for this season's peak) and game counts (op.gg) with a Python script the backend runs; see [docs/Integrations/Autovetter.md](docs/Integrations/Autovetter.md).
Each season's rank cap is stored in its sheet (hidden Bot Settings tab), set when
you run `/newseason`; the game minimums are under `[vetting]` in `config.toml`.
Tournament codes are **placeholders** until the Riot API is connected (`discordBot/src/riot_codes.rs`).
Everything still to do is listed in **[docs/TODO.md](docs/TODO.md)**.

## Commands

Admin commands need the role set in `config.toml`. Every command that acts on a season takes a
required `tournament` option first (the tournament name, e.g. `Unstoppable`, or the full season
title). Non-admins wait 5 seconds between commands.

| Command | Who | What it does |
|---|---|---|
| `/newseason season year tournament_name rank_cap` | Admin | Copies the template into the seasons folder as e.g. "Fall 2026 Unstoppable", tries to share it view-only by link (warns if the Drive forbids it), makes a screenshots folder, and writes the rank cap (`Emerald 1`, `Master 399 LP`, `GM cutoff`, `none`) to a hidden Bot Settings tab that vetting reads |
| `/setrankcap tournament cap` | Admin | Changes the season's rank cap (`Emerald 1`, `Master 399 LP`, `GM cutoff`, `none`) |
| `/checkgrowth tournament [team]` | Admin | Re-checks rostered players' ranks; anyone now above the cap is marked growth clause |
| `/addteam tournament team_name short_tag manager top jungle mid bottom support [sub1–sub5] [group]` | Admin | Parses every player (Riot IDs, op.gg or multi-op.gg links, any op.gg language) and adds the team; its players are purple until vetted |
| `/addteammulti tournament team_name short_tag manager roster [group]` | Admin | Same as `/addteam` from one multi op.gg link: its accounts fill Top, Jungle, Mid, Bottom, Support, then Sub 1–5, in order |
| `/changecaptain tournament team_tag captain` | Admin | Makes the @-mentioned member the team's captain: writes their name and Discord ID on the Teams tab, so captain commands follow at once |
| `/vet tournament [team] [failed]` | Admin | Vets every purple name on the roster list (`failed:True` also retries red ones): passing names get the normal colour, failing ones turn red (reason in the cell note), names that couldn't be checked keep their colour |
| `/replacemember tournament team_tag player_role new_player [override]` | That team's captain or admin | Vets the new player, then replaces that starter. A player already on the team's bench moves up |
| `/subin tournament team_tag sub_slot new_player [override]` | That team's captain or admin | Vets the new player, then fills or overwrites that sub slot and says who was replaced |
| `/reportmatch tournament week screenshot winning_team_tag losing_team_tag winning_team_record losing_team_record` | Either captain or admin | `week` is a week number, a playoff round (`round of 12`, `quarterfinals`, `semifinals`, `finals`) or `tiebreaker1`–`3`. Uploads the screenshot to the season's folder, writes the score (tiebreakers go to the Tiebreakers tab), updates W/L and standings, pairs the next Swiss round, seeds playoffs when the regular season ends, and advances bracket winners |
| `/generatematches tournament start_day start_month [start_year] [format] [swiss_rounds] [playoff_teams] [overwrite]` | Admin | Round robin (per group) or Swiss, weekly from the start date, skipping holidays and blackout dates; blue side balanced; empty bracket slots drawn with dates |
| `/generatecodes tournament` | Admin | Codes for every match on the next match date (today counts): one per possible game (3 for Bo3, 5 for Bo5), written to TOURNAMENT CODES |
| `/standings tournament` | Admin | Recounts every team's W/L from the scores on the weekly schedule and re-sorts the standings; use it after editing scores by hand |
| `/seedplayoffs tournament` | Admin | Re-seeds the bracket from the Teams tab's current row order, after an admin settles a tie by moving rows |

`[override]` (skip vetting after checking a player by hand) is for admins. Captains are found by their Discord ID, which is
stored in a hidden "Manager ID" column.

## How it behaves

- **The sheet is the source of truth.** Rosters, scores and results are read from the sheet
  each time, so manual edits are respected. The bot's own bookkeeping (format, dates, bracket
  structure) is stored inside the sheet as developer metadata.
- **Standings** count series wins, then head-to-head among tied teams, then game differential.
  Ties that remain keep their order on the sheet; when the playoffs get seeded, the bot lists them
  in the log channel so an admin can reorder the rows and run `/seedplayoffs`.
- **Playoffs** are single elimination, best of five. Default size: ≤5 teams → top 4,
  6–9 → top 6 (top 2 get byes), 10–12 → top 8, 13+ → top 12 (top 4 get byes). With groups,
  group winners are seeded first, then runners-up, and so on.
- **Roster lock**: during playoffs, `/replacemember` and `/subin` are refused from 48 hours
  before a team's match until that match is reported. Admins are exempt.
- **Holidays skipped**: the days around New Year, Easter, Memorial Day, Independence Day, Labor Day,
  Halloween, Thanksgiving and Christmas, plus any `[[schedule.blackouts]]` in the config. For
  Fall 2026 this gives exactly the dates on the Unstoppable and Mythical sheets.
- **Swiss**: week 1 pairs the top half against the bottom half in registration order. Later
  rounds pair teams with similar records and avoid rematches. A bye gives no win or loss.
- Every roster change and match report is posted to the log channel.

## Quick start

See the **[Setup Guide](docs/Setup%20Guide.md)** for the full Google Cloud and Discord setup.
The bot signs in to Google with **OAuth** as a regular Google account (ideally a dedicated free
Gmail account) and keeps the season sheets in that account's **My Drive**; no Google Workspace
or Shared Drive is needed. It runs on Windows, macOS (Intel or Apple Silicon, e.g. a Mac mini)
and Linux. In short:

1. Google Cloud: enable the Sheets and Drive APIs, publish the OAuth consent screen, then
   Credentials → OAuth client ID → Desktop app → Download JSON.
2. Config files and the OAuth client file. Windows (PowerShell):
   ```powershell
   copy config.example.toml config.toml
   copy .env.example .env
   mkdir -Force secrets; Move-Item "$HOME\Downloads\client_secret_*.json" secrets\oauth-client.json
   ```
   macOS / Linux (Terminal):
   ```bash
   cp config.example.toml config.toml
   cp .env.example .env
   mkdir -p secrets && mv ~/Downloads/client_secret_*.json secrets/oauth-client.json
   ```
   Fill in `config.toml` (Discord IDs, `shared_folder_id` = a My Drive folder, `auth = "oauth"`)
   and `.env` (`DISCORD_TOKEN`, `VET_API_KEY`).
3. Build, sign in once as the bot's Google account, make the template, and start:
   ```bash
   docker compose build
   docker compose run --rm -p 8085:8085 bot risen-bot google-login
   docker compose run --rm bot risen-bot setup-template 1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI
   # paste the printed template id into config.toml, then:
   docker compose up -d
   ```

On a Mac mini that should stay up, set Docker Desktop to start at sign-in and stop the Mac from
sleeping; see "Running on a Mac mini" in the guide.

**Optional:** with Google Workspace, the bot can instead sign in as a **service account**
(`auth = "service_account"`), which needs no browser sign-in but can only create sheets in a
**Shared Drive**. See "Optional: Shared Drive with a service account" in the guide.

## Documentation

`docs/` is an [Obsidian](https://obsidian.md) vault: open the folder as a vault and start at
`Home.md`. It has one note per part of the project (crates, sheet tabs, scheduling logic,
integrations, each command) plus the setup guide and a [TODO list](docs/TODO.md). The notes are plain Markdown, so they also read
fine on GitHub, apart from the `[[wiki links]]`.

## Development

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

Swapping in the real pieces later:
- **Autovetter**: checks League of Graphs and op.gg by default; `VETTER=stub` on the backend approves everyone (testing without a browser).
- **Riot tournament codes**: implement `CodeProvider` in `discordBot/src/riot_codes.rs` (the steps are in its doc comment) and use it in `discordBot/src/commands/mod.rs`.
- **Riot result callback**: `POST /riot/callback` on the backend currently only logs the body.
