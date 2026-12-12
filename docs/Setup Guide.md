---
tags: [setup]
---
# Setup Guide

From nothing to a running bot and a first season. Allow about an hour, most of it in the Google
and Discord consoles.

## What you need
- A Google account for the bot. A **dedicated free Gmail account** is best (e.g. a league bot
  account), because the bot gets full access to its Drive. The bot signs in as this account and
  keeps the season sheets in its **My Drive** (15 GB free).
- A Discord server where you can add bots and create a role and a channel.
- Either **Docker** (Docker Desktop on Windows or macOS, Docker Engine on Linux) or **Rust**
  (<https://rustup.rs>).
- This repository on the machine that will run the bot. Windows, macOS (Intel or Apple Silicon,
  e.g. a Mac mini) and Linux all work; see [[#Running on a Mac mini]].

Commands are given for **Windows** (PowerShell) and **macOS / Linux** (Terminal). Docker
commands are the same everywhere.

A Shared Drive is **not** needed. If your league has Google Workspace and would rather the bot
sign in as a *service account*, see [[#Optional: Shared Drive with a service account]] at the
end.

## Overview
```mermaid
flowchart LR
    G[1. Google Cloud<br/>OAuth client] --> D[2. Drive folder]
    D --> C[3. Discord<br/>application]
    C --> F[4. Config files]
    F --> L[5. Sign in<br/>to Google]
    L --> T[6. Make template]
    T --> R[7. Run]
    R --> S[8. First season]
```

## 1. Google Cloud project and OAuth client
It's free: Google charges nothing for OAuth clients or for the Drive and Sheets APIs at this
volume. Do this while signed in to the bot's Google account (or any account; the bot's account
is chosen at sign-in in step 5).

1. Open <https://console.cloud.google.com/>, create a project (e.g. "risen-league-bot"), and
   enable **Google Sheets API** and **Google Drive API** (**APIs & Services → Library**).
2. **APIs & Services → OAuth consent screen** (also called **Google Auth Platform**):
   - User type / audience **External**; fill in an app name (e.g. "Risen League Bot") and your
     email for the support and developer contact fields.
   - Scopes: you can skip adding them here; the bot asks for them when it signs in.
   - **Publish the app** (**Audience → Publish app**, status "In production"). In "Testing"
     status Google cancels the sign-in after **7 days** and the bot stops working. Publishing
     doesn't need Google's review for your own use; you'll see a "Google hasn't verified this
     app" warning at sign-in, which you can pass with **Advanced → Go to … (unsafe)**.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID → Desktop app** →
   **Create** → **Download JSON**. Google generates this file; don't write it yourself. Move it
   into the repository's `secrets` folder as `oauth-client.json`:
   Windows:
   ```powershell
   mkdir -Force secrets
   Move-Item -Force "$HOME\Downloads\client_secret_*.json" secrets\oauth-client.json
   ```
   macOS / Linux:
   ```bash
   mkdir -p secrets
   mv ~/Downloads/client_secret_*.json secrets/oauth-client.json
   ```
   `secrets/` is in `.gitignore`; never share or commit what's in it.

Why OAuth: see [[Google API Client]] and [[Design Decisions]].

## 2. Drive folder
1. In the bot account's Google Drive, create a folder for season sheets (e.g. "Risen Seasons").
2. Copy its id: the last part of its URL, `https://drive.google.com/drive/folders/<this part>`.

Each season's sheet and its screenshots folder go here. `/newseason` makes each sheet viewable by
anyone with the link.

## 3. Discord application
1. <https://discord.com/developers/applications> → **New Application** → open **Bot** →
   **Reset Token** and copy it. This is `DISCORD_TOKEN`. No privileged intents are needed.
2. **OAuth2 → URL Generator**: tick scopes `bot` and `applications.commands`, and bot permissions
   **View Channels** and **Send Messages**. Open the generated URL and add the bot to your server.
3. In the server, create (or pick) an **admin role** and a **log channel**. Make sure the bot can
   view and post in the log channel.
4. In Discord: **User Settings → Advanced → Developer Mode** on. Then right-click → **Copy ID**
   on the server, the admin role and the log channel.
5. Optional: **Server Settings → Integrations → (the bot)** to hide admin commands from
   non-admins. The bot checks the admin role regardless ([[Bot Framework and Permissions]]).

## 4. Config files
In the repository folder. Windows:
```powershell
copy config.example.toml config.toml
copy .env.example .env
```
macOS / Linux:
```bash
cp config.example.toml config.toml
cp .env.example .env
```
(On a Mac, Finder hides files starting with a dot such as `.env`; press **Cmd+Shift+.** to show
them, or edit it with `open -e .env`.)

**`config.toml`** (all keys explained in [[Configuration]]):
```toml
[discord]
guild_id = 123456789012345678        # server id
admin_role_id = 123456789012345678
log_channel_id = 123456789012345678

[google]
auth = "oauth"
shared_folder_id = "<the folder id from step 2>"
template_spreadsheet_id = ""         # filled in after step 6

[backend]
url = "http://backend:8080"          # with Docker; "http://localhost:8080" without
```
Also add this season's major events as blackouts ([[Calendar and Holidays]]).

**`.env`**:
```text
DISCORD_TOKEN=<token from step 3>
VET_API_KEY=<any long random string>
```
Generate a random key. Windows:
```powershell
-join ((48..57)+(65..90)+(97..122) | Get-Random -Count 40 | ForEach-Object {[char]$_})
```
macOS / Linux:
```bash
openssl rand -hex 20
```

## 5. Sign in to Google (once)
With Docker, build first, then run the sign-in:
```bash
docker compose build
docker compose run --rm -p 8085:8085 bot risen-bot google-login
```
Without Docker: `cargo run --release -p risen-bot -- google-login`.

It prints a Google link. Open it **on the same computer**, sign in with the bot's account, pass
the "unverified app" warning, and allow access. The browser then shows "Signed in" and the
command saves `secrets/oauth-token.json`. If port 8085 is taken, use another, e.g.
`-p 8090:8090 … google-login 8090`.

The saved sign-in is a secret: it's in `secrets/`, which git ignores. To revoke it, remove
"Risen League Bot" at <https://myaccount.google.com/permissions>, then run `google-login` again.

## 6. Make the template (once)
Copies Fall 2026 Unstoppable into the seasons folder and empties it, keeping all formatting
([[Setup Template Command]]). The example sheet is viewable by link, so the bot's account can
copy it; if that fails, share the sheet with the bot's account.

With Docker:
```bash
docker compose run --rm bot risen-bot setup-template 1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI
```
Without Docker:
```bash
cargo run --release -p risen-bot -- setup-template 1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI
```
It first prints `Signed in as Google account …`, then a line like
`template_spreadsheet_id = "1AbC…"`. Paste that into `config.toml`.

Open the template and check it looks right. Edit the rules link, notes or legend colours there
whenever you like; every new season copies it.

## 7. Run
### With Docker
```bash
docker compose up -d
docker compose logs -f bot
```
The log shows `logged in as … commands registered in guild …`. More in
[[Docker and Deployment]].

### Without Docker (Windows, macOS or Linux)
Set `[backend] url = "http://localhost:8080"`. The backend needs a browser over WebDriver for
vetting; the easiest is still the Chromium container:
```bash
docker run -d -p 4444:4444 --shm-size 2g selenium/standalone-chromium
```
(or set `VETTER=stub` to approve everyone while testing). Then use two terminals. Windows:
```powershell
$env:VET_API_KEY = "<same key>"; cargo run --release -p risen-backend
```
```powershell
$env:DISCORD_TOKEN = "<token>"; $env:VET_API_KEY = "<same key>"; cargo run --release -p risen-bot
```
macOS / Linux:
```bash
VET_API_KEY="<same key>" cargo run --release -p risen-backend
```
```bash
DISCORD_TOKEN="<token>" VET_API_KEY="<same key>" cargo run --release -p risen-bot
```

### Check it works
- Type `/` in your server: the bot's commands should be listed.
- Test the autovetter directly (takes 10–30 seconds). Windows:
```powershell
$body = '{"players":[{"slot":"Top","input":"https://op.gg/fr/lol/summoners/na/Chosen-SKT"}]}'
Invoke-RestMethod -Method Post -Uri http://localhost:8080/vet -ContentType 'application/json' `
  -Headers @{ Authorization = "Bearer <same key>" } -Body $body
```
macOS / Linux:
```bash
curl -X POST http://localhost:8080/vet -H 'Content-Type: application/json' \
  -H 'Authorization: Bearer <same key>' \
  -d '{"players":[{"slot":"Top","input":"https://op.gg/fr/lol/summoners/na/Chosen-SKT"}]}'
```

### Running on a Mac mini
Everything runs on Apple Silicon (M-series) and Intel Macs: the bot's image builds for the Mac's
own chip, and the browser image (`selenium/standalone-chromium`) is made for both. For a bot
that stays up:
- **Docker Desktop** → Settings → General → **Start Docker Desktop when you sign in**. The
  containers restart on their own (`restart: unless-stopped`).
- Docker Desktop runs inside a user session, so turn on **automatic login** for that user
  (System Settings → Users & Groups), or keep the user logged in.
- System Settings → Energy (or Energy Saver): **Prevent automatic sleeping when the display is
  off**, and **Start up automatically after a power failure**.
- Docker Desktop → Settings → Resources: at least **4 GB** of memory (the browser alone uses up
  to 2 GB).

## 8. First season
1. `/newseason season:Fall year:2026 tournament_name:Unstoppable` ([[newseason command]])
   Tournaments without a default in `[vetting.rank_caps]` need `rank_cap:` (or `/setrankcap tournament:… cap:…`
   later; `none` for no cap) before anyone can be vetted.
2. `/addteam tournament:Unstoppable …` for each team; `group:B` for a second division
   ([[addteam command]]), then
   `/vet tournament:Unstoppable` to vet the purple names ([[vet command]])
3. `/generatematches tournament:Unstoppable start_day:12 start_month:9` (add `format:Swiss` for
   Swiss)
   ([[generatematches command]])
4. Each week: `/generatecodes tournament:Unstoppable` ([[generatecodes command]]); captains
   `/reportmatch tournament:Unstoppable …` after playing
   ([[reportmatch command]])
5. The bracket fills itself after the last regular-season result. If the log reports an
   unbreakable tie, reorder those rows on the Teams tab and run `/seedplayoffs tournament:Unstoppable`
   ([[seedplayoffs command]]).

Try it on a throwaway season first (e.g. `tournament_name:Test rank_cap:none`) to see every step
on a real sheet.

Problems? See [[Troubleshooting]].

## Optional: Shared Drive with a service account
Use this **instead of steps 1, 2 and 5** if your league has Google Workspace with a **Shared
Drive** and you'd rather no person's account is involved: a service account never needs a
browser sign-in and nothing expires. Service accounts have no Drive storage of their own, so the
bot can then only create sheets inside a Shared Drive ([[Design Decisions]]). You need
**Manager** access to the Shared Drive, or someone who has it.

### Service account key
1. Open <https://console.cloud.google.com/>, create a project (e.g. "risen-league-bot") and
   enable **Google Sheets API** and **Google Drive API** (**APIs & Services → Library**). No
   OAuth consent screen or client is needed.
2. **IAM & Admin → Service Accounts → Create service account**. Give it a name; it needs no roles.
3. Open the new account → **Keys → Add key → Create new key → JSON → Create**. Your browser
   downloads a file named after your project id, like `risen-league-bot-1a2b3c4d5e6f.json`.
   **This file is the key**:
   Google generates it, you don't write it yourself, and it can only be downloaded once.
4. In the repository folder, create a `secrets` folder and **move the downloaded file into it,
   renamed to `service-account.json`**:
   Windows:
   ```powershell
   mkdir -Force secrets
   Move-Item -Force "$HOME\Downloads\risen-league-bot-*.json" secrets\service-account.json
   ```
   macOS / Linux:
   ```bash
   mkdir -p secrets
   mv ~/Downloads/risen-league-bot-*.json secrets/service-account.json
   ```
   (Change `risen-league-bot-*` to your project id if it differs.)
   Don't create an empty `service-account.json` and paste into it by hand; an empty or partial
   file fails with `parsing service account key JSON … EOF while parsing`.
5. Check the file. It should be about 2 KB and start like this:
   ```json
   {
     "type": "service_account",
     "project_id": "risen-league-bot",
     "private_key_id": "…",
     "private_key": "-----BEGIN PRIVATE KEY-----\n…",
     "client_email": "risen-bot@risen-league-bot.iam.gserviceaccount.com",
   ```
   It is in `.gitignore`; never share or commit it. If you lose it, delete the key on the
   **Keys** tab and create a new one.
6. Copy the account's email, e.g. `risen-bot@risen-league-bot.iam.gserviceaccount.com`.
   You need it below.

> [!warning] "Create new key" is blocked
> If the button is greyed out or fails with `iam.disableServiceAccountKeyCreation`, your Google
> organization forbids key downloads. An organization admin must allow it for this project under
> **IAM & Admin → Organization Policies → Disable service account key creation**.

### Shared Drive access
1. A Manager of the Shared Drive opens it → **Manage members** → adds the service account's email
   as **Content manager**. (Adding it to just the season folder also works, with the same role.)
2. **If adding it fails**, the Workspace may block people outside the organization; service
   accounts count as outside. A Workspace admin can allow it in the Shared Drive's settings
   ("Allow people outside … to access files") or in the Admin console's Drive sharing settings.
3. Copy the season folder's id: the last part of its URL,
   `https://drive.google.com/drive/folders/<this part>`.
4. `/newseason` tries to make each sheet viewable by anyone with the link. If the Shared Drive
   forbids link sharing, the bot tells you and you share the sheet by hand.

### Config
In step 4, use these `[google]` keys instead:
```toml
[google]
auth = "service_account"
service_account_key_path = "secrets/service-account.json"
shared_folder_id = "<the season folder in the Shared Drive>"
template_spreadsheet_id = ""
```
Skip step 5. In step 6 the bot prints `Signed in as service account …`.
