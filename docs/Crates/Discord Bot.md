---
tags: [crate]
---
# Discord Bot (`risen-bot`)

Folder: `discordBot/`. The main program: Discord slash commands built with
[poise](https://docs.rs/poise) (on serenity), plus all Google Sheets and Drive work and the
scheduling logic.

## Running it
```text
risen-bot                                  run the bot
risen-bot setup-template <spreadsheet_id>  make the blank template (once)
risen-bot google-login [port]              sign a Google account in once (auth = "oauth")
```
All three read `config.toml` (path in `RISEN_CONFIG`); see [[Configuration]].
`setup-template` is described in [[Setup Template Command]], `google-login` in
[[Google API Client]].

## Modules
| Module | What it does | Note |
|---|---|---|
| `config` | config file + secrets | [[Configuration]] |
| `google` | service-account or OAuth sign-in, Drive v3, Sheets v4, retries | [[Google API Client]] |
| `season` | find active seasons, store bookkeeping in the sheet | [[Season Discovery and Metadata]] |
| `sheet` | read/write each tab | [[Season Sheet Layout]] |
| `schedule` | pure logic with no I/O: dates, pairings, standings, brackets | [[Calendar and Holidays]], [[Pairings]], [[Standings and Tiebreakers]], [[Playoffs and Seeding]] |
| `league` | season operations that combine the above | [[Season Progression]], [[Roster Lock]] |
| `commands` | framework, shared state, helpers, the commands | [[Bot Framework and Permissions]], [[Commands Overview]] |
| `vetter_client` | `POST /vet` to the backend, one request at a time | [[Autovetter]] |
| `riot_codes` | tournament code provider (placeholder) | [[Riot Tournament Codes]] |
| `setup` | the `setup-template` subcommand | [[Setup Template Command]] |

The `schedule` module has no I/O, which is why most of the logic is unit-tested ([[Testing]]).

## Main dependencies
`poise 0.6`, `tokio`, `reqwest` (rustls), `jsonwebtoken 9` (service-account JWT), `chrono` +
`chrono-tz`, `toml`, `serde`, `regex`, `rand`.
