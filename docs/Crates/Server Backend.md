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
| `src/uc_scraper.rs` | `UcScraper`: runs `scraper/scrape_account.py` once per account and reads its JSON; one at a time with a pause between; 150 s limit, 24 h cache |
| `scraper/scrape_account.py` | the Python script that does the scraping; packages in `requirements.txt`, parser tests in `test_scrape_account.py` |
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
| `REGION` | `na` | region for League of Graphs and op.gg, and the one accepted in raw `input` |
| `VETTER` | `uc` | `uc` (or its old name `opgg`) checks players; `stub` approves everyone without a browser |
| `PYTHON_BIN` | (found automatically) | Python to run the script with |
| `SCRAPER_SCRIPT` | (found automatically) | path to `scrape_account.py` |
| `VET_CACHE_HOURS` | `24` | how long an account's data is reused |
| `VET_PLAYER_PAUSE_SECS` | `5` | shortest pause between two browser scrapes, across all requests |
| `VET_SPLIT_YEAR` | `2027` | rules for requests that don't send their own |
| `RUST_LOG` | `info` | log filter |

## Tests
`src/http.rs` has router tests: missing key → 401, raw French op.gg input vetted, wrong region
→ 400. `autovetter.rs` tests each vetting rule; `uc_scraper.rs` tests
reading the script's output, and `test_scrape_account.py` its page parsers. See [[Testing]].
