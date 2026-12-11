---
tags: [setup]
---
# Setup Guide

From nothing to a running bot and a first season. Allow about an hour, most of it in the Google
and Discord consoles.

## What you need
- A Google account that can create a Google Cloud project.
- **Manager** access to the organization's Shared Drive, or someone who has it.
- A Discord server where you can add bots and create a role and a channel.
- Either **Docker** (Docker Desktop on Windows) or **Rust** (<https://rustup.rs>).
- This repository on the machine that will run the bot.

## Overview
```mermaid
flowchart LR
    G[1. Google Cloud<br/>service account] --> D[2. Shared Drive<br/>access]
    D --> C[3. Discord<br/>application]
    C --> F[4. Config files]
    F --> T[5. Make template]
    T --> R[6. Run]
    R --> S[7. First season]
```

## 1. Google Cloud service account
1. Open <https://console.cloud.google.com/> and create a project (e.g. "risen-league-bot").
2. **APIs & Services → Library**: enable **Google Sheets API** and **Google Drive API**.
3. **IAM & Admin → Service Accounts → Create service account**. Give it a name; it needs no roles.
4. Open the new account → **Keys → Add key → Create new key → JSON**. A file downloads.
5. In the repository folder, create a `secrets` folder and save the file as
   `secrets/service-account.json`. It is in `.gitignore`; never share or commit it.
6. Copy the account's email, e.g. `risen-bot@risen-league-bot.iam.gserviceaccount.com`.
   You need it in the next step.

Why a service account: see [[Google API Client]].

## 2. Shared Drive access
Service accounts have no Drive storage of their own, so the bot can only create sheets inside a
**Shared Drive** ([[Design Decisions]]).

1. A Manager of the Shared Drive opens it → **Manage members** → adds the service account's email
   as **Content manager**. (Adding it to just the season folder also works, with the same role.)
2. **If adding it fails**, the Workspace may block people outside the organization; service
   accounts count as outside. A Workspace admin can allow it in the Shared Drive's settings
   ("Allow people outside … to access files") or in the Admin console's Drive sharing settings.
3. Copy the season folder's id: the last part of its URL,
   `https://drive.google.com/drive/folders/<this part>`.
4. `/newseason` tries to make each sheet viewable by anyone with the link. If the Shared Drive
   forbids link sharing, the bot tells you and you share the sheet by hand.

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
In the repository folder:
```powershell
copy config.example.toml config.toml
copy .env.example .env
```

**`config.toml`** (all keys explained in [[Configuration]]):
```toml
[discord]
guild_id = 123456789012345678        # server id
admin_role_id = 123456789012345678
log_channel_id = 123456789012345678

[google]
service_account_key_path = "secrets/service-account.json"
shared_folder_id = "11gT-zxBjDzfUR4G4acZIHZ7bRlNSqRwv"
template_spreadsheet_id = ""         # filled in after step 5

[backend]
url = "http://backend:8080"          # with Docker; "http://localhost:8080" without
```
Also add this season's major events as blackouts ([[Calendar and Holidays]]).

**`.env`**:
```text
DISCORD_TOKEN=<token from step 3>
VET_API_KEY=<any long random string>
```
Generate a random key in PowerShell:
```powershell
-join ((48..57)+(65..90)+(97..122) | Get-Random -Count 40 | ForEach-Object {[char]$_})
```

## 5. Make the template (once)
Copies Fall 2026 Unstoppable into the Shared Drive folder and empties it, keeping all formatting
([[Setup Template Command]]). The example sheet is viewable by link, so the service account can
copy it; if that fails, share the sheet with the service account's email.

With Docker:
```powershell
docker compose build
docker compose run --rm bot risen-bot setup-template 1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI
```
Without Docker:
```powershell
cargo run --release -p risen-bot -- setup-template 1moSQMCLilfnTEE6kP5p_ZFf7UeLpYh7Y-TyP3PtRKMI
```
It prints a line like `template_spreadsheet_id = "1AbC…"`. Paste it into `config.toml`.

Open the template and check it looks right. Edit the rules link, notes or legend colours there
whenever you like; every new season copies it.

## 6. Run
### With Docker
```powershell
docker compose up -d
docker compose logs -f bot
```
The log shows `logged in as … commands registered in guild …`. More in
[[Docker and Deployment]].

### Without Docker (Windows or Linux)
Set `[backend] url = "http://localhost:8080"`, then use two terminals:
```powershell
$env:VET_API_KEY = "<same key>"; cargo run --release -p risen-backend
```
```powershell
$env:DISCORD_TOKEN = "<token>"; $env:VET_API_KEY = "<same key>"; cargo run --release -p risen-bot
```

### Check it works
- Type `/` in your server: the bot's commands should be listed.
- Test the autovetter directly:
```powershell
$body = '{"players":[{"slot":"Top","input":"https://op.gg/fr/lol/summoners/na/Chosen-SKT"}]}'
Invoke-RestMethod -Method Post -Uri http://localhost:8080/vet -ContentType 'application/json' `
  -Headers @{ Authorization = "Bearer <same key>" } -Body $body
```

## 7. First season
1. `/newseason season:Fall year:2026 tournament_name:Unstoppable` ([[newseason command]])
2. `/addteam …` for each team; `group:B` for a second division ([[addteam command]])
3. `/generatematches start_day:12 start_month:9` (add `format:Swiss` for Swiss)
   ([[generatematches command]])
4. Each week: `/generatecodes` ([[generatecodes command]]); captains `/reportmatch` after playing
   ([[reportmatch command]])
5. The bracket fills itself after the last regular-season result. If the log reports an
   unbreakable tie, reorder those rows on the Teams tab and run `/seedplayoffs`
   ([[seedplayoffs command]]).

Try it on a throwaway season first (e.g. `tournament_name:Test`) to see every step on a real sheet.

Problems? See [[Troubleshooting]].
