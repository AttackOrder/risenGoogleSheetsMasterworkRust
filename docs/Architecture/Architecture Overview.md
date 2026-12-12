---
tags: [architecture]
---
# Architecture Overview

The project is a Cargo workspace (root `Cargo.toml`) with three crates:

| Folder | Crate | Kind | Role |
|---|---|---|---|
| `discordBot/` | `risen-bot` | binary | [[Discord Bot]]: slash commands, Google Sheets/Drive, scheduling |
| `serverBackend/` | `risen-backend` | library + binary | [[Server Backend]]: HTTP API in front of the [[Autovetter]] |
| `shared/` | `risen-shared` | library | [[Shared Crate]]: [[op.gg Parsing]] and the autovetter's request/response types |

```mermaid
flowchart LR
    U[Admins and captains] -- slash commands --> B[risen-bot]
    B -- POST /vet --> V[risen-backend]
    V --> A[Autovetter<br/>rank and game rules]
    A --> C[scrape_account.py<br/>browser] --> O[op.gg, League of Graphs]
    B -- Sheets v4 --> S[(Season sheet)]
    B -- Drive v3 --> D[(Drive seasons folder<br/>sheets + screenshots)]
    B -- messages --> L[Log channel]
    R[Riot tournament API] -. later: game results .-> V
    B -. later: codes .-> R
```

## Who talks to what
- Only the bot talks to Discord and Google. It signs in to Google as a **service account** or,
  with `auth = "oauth"`, as a regular Google account (see [[Google API Client]]).
- The backend does not touch Google. It answers `POST /vet` and will later receive Riot's game
  result callbacks (see [[Riot Tournament Codes]]).
- Bot and backend share a secret (`VET_API_KEY`) sent as a bearer token.

## Where state lives
**The sheet is the source of truth** ([[Design Decisions]]). There is no database:
- rosters, W/L, scores and bracket results are read from the sheet's cells each time;
- the bot's own bookkeeping (format, match dates, bracket structure, seeds) is stored *inside the
  sheet* as developer metadata (see [[Season Discovery and Metadata]]);
- which sheets are active seasons is recorded as Drive `appProperties` on the files.

## A typical request: `/addteam`
```mermaid
sequenceDiagram
    participant Admin
    participant Bot as risen-bot
    participant Back as risen-backend
    participant Sheet as Season sheet
    Admin->>Bot: /addteam …
    Bot->>Bot: parse every player (op.gg links, Riot IDs)
    Bot->>Sheet: read Teams tab (duplicates?)
    Bot->>Sheet: write team row, players purple (not vetted yet)
    Bot-->>Admin: confirmation
    Admin->>Bot: /vet
    Bot->>Back: POST /vet (one player at a time)
    Back-->>Bot: verdicts
    Bot->>Sheet: passed → Rostered Player colour, failed → red + reason note
    Bot->>Bot: post results to log channel
```

See [[addteam command]] and [[reportmatch command]] for the two biggest flows.

## Bot source map (`discordBot/src/`)
| File / folder | Note |
|---|---|
| `main.rs` | entry point; `setup-template` ([[Setup Template Command]]) and `google-login` ([[Google API Client]]) subcommands |
| `config.rs` | [[Configuration]] |
| `google/` | [[Google API Client]] |
| `season.rs` | [[Season Discovery and Metadata]] |
| `sheet/` | [[Season Sheet Layout]] and one note per tab |
| `schedule/` | [[Calendar and Holidays]], [[Pairings]], [[Standings and Tiebreakers]], [[Playoffs and Seeding]] |
| `league.rs` | [[Season Progression]], [[Roster Lock]] |
| `commands/` | [[Bot Framework and Permissions]], [[Commands Overview]] |
| `vetter_client.rs` | calling the backend ([[Autovetter]]) |
| `riot_codes.rs` | [[Riot Tournament Codes]] |
| `setup.rs` | [[Setup Template Command]] |
