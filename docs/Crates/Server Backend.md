---
tags: [crate]
---
# Server Backend (`risen-backend`)

Folder: `serverBackend/`. An [axum](https://docs.rs/axum) HTTP server that hosts the
[[Autovetter]]. The [[Discord Bot]] calls it for every vetting decision; other tools can too.

| File | Contents |
|---|---|
| `src/lib.rs` | exposes the modules (a library, so tests can drive the router) |
| `src/autovetter.rs` | the `Autovetter` trait, `RankVetter` with the rules (`judge`), and `StubAutovetter` |
| `src/opgg_page.rs` | reads op.gg's profile and champions pages from their text |
| `src/opgg_scraper.rs` | `OpggScraper`: Chromium over WebDriver, ad blocking, 24 h cache |
| `src/http.rs` | routes and `AppState` |
| `src/main.rs` | reads environment variables, starts the server |

## Routes
| Method | Path | Auth | What it does |
|---|---|---|---|
| GET | `/health` | none | returns `ok` |
| POST | `/vet` | `Authorization: Bearer <VET_API_KEY>` | vets a roster; body `VetRequest`, answer `VetResponse` |
| POST | `/riot/callback` | none | placeholder for Riot game results; only logs the body ([[Riot Tournament Codes]]) |

### `/vet` details
- Players without `accounts` must have `input`, which is parsed with [[op.gg Parsing]] for the
  configured region. A parse error returns **400** with the slot name and the reason.
- Missing slot names become `Player 1`, `Player 2`, …
- Wrong or missing key: **401**. Autovetter error: **502**.

Example body:
```json
{ "players": [
  { "slot": "Top", "input": "https://op.gg/fr/lol/summoners/na/Chosen-SKT" },
  { "slot": "Sub 1", "accounts": [{ "game_name": "SCK", "tag_line": "goat" }] }
]}
```

## Environment variables
| Variable | Default | Meaning |
|---|---|---|
| `BACKEND_BIND` | `0.0.0.0:8080` | listen address |
| `VET_API_KEY` | (required) | shared secret |
| `ALLOW_NO_AUTH` | unset | `true` lets it start without a key (local testing only) |
| `REGION` | `na` | op.gg region accepted in raw `input` |
| `VETTER` | `opgg` | `stub` approves everyone without a browser |
| `WEBDRIVER_URL` | `http://localhost:4444` | Selenium/Chromium for op.gg (`http://selenium:4444` in Docker) |
| `VET_CACHE_HOURS` | `24` | how long an account's op.gg data is reused |
| `VET_PLAYER_PAUSE_SECS` | `3` | pause between players that needed the browser |
| `VET_SPLIT_YEAR` | `2027` | rules for requests that don't send their own |
| `RUST_LOG` | `info` | log filter |

## Tests
`src/http.rs` has router tests: missing key → 401, raw French op.gg input vetted, wrong region
→ 400. `autovetter.rs` tests each vetting rule; `opgg_page.rs` tests the page readers on saved op.gg text. See [[Testing]].
