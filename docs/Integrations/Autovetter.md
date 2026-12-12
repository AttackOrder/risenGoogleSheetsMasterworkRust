---
tags: [integration]
---
# Autovetter

Decides whether each player is eligible. Lives in the [[Server Backend]]
(`serverBackend/src/autovetter.rs`); the [[Discord Bot]] calls it through `vetter_client.rs`.
Solo queue only: ranks come from **League of Graphs**, this season's peak also from **op.gg**, and
game counts from **op.gg**. The Rust code doesn't scrape; it runs a Python script
(`serverBackend/scraper/scrape_account.py`) that drives the browser.

## The rules
The bot sends the rules with every request: the season's rank cap from its sheet, the rest from
`[vetting]` in `config.toml` ([[Configuration]]). With `split_year = 2027`:

1. **Rank.** Each account's counted rank is the highest of its **2025 peak**, **2026 peak** and
   **current rank**. The account with the highest counted rank is the player's **highest account**
   (ties go to the account listed first). Its rank must be **at or below the tournament's cap**,
   or the player is denied.
2. **Games.** On the highest account only: **200 solo queue games in 2025+2026**,
   with **150 in one of those two seasons**. If another of the player's
   accounts has more games, the reply says so; those games still don't count.
3. **Not found.** An account the sites don't know is denied ("check the Riot ID").
4. **Couldn't check.** A bot check, timeout or unexpected page puts the player on
   **manual review** (🔍): nothing changes, and the log channel says which player and why.

### Rank caps
Each season sheet stores its own cap in a hidden **Bot Settings** tab (`Rank cap` row), and
vetting reads it from there; the sheet's name and tournament name don't matter.
- `/newseason` writes the cap from its required `rank_cap` option.
- `/setrankcap tournament:<name> cap:<cap>` changes it later (logged). Admins can also unhide the tab and edit it.
- Values: a rank (`Emerald 1`, `Master 399 LP`), `GM cutoff` (uses `gm_cutoff_lp` from config) or `none`.
- Vetting **refuses** when the cap is empty or missing (e.g. a sheet made before this existed),
  unreadable, or `GM cutoff` while `gm_cutoff_lp` isn't set. The error says to run `/setrankcap`.
  Players are never approved on rank just because nobody set a cap.

The league's usual caps, for filling in `rank_cap` (the bot doesn't apply them by itself):

| Tournament | Cap (highest allowed) |
|---|---|
| Rampage | Platinum 1 |
| Unstoppable | Emerald 1 |
| Dominate | Diamond 1 |
| Divine | Master 399 LP |
| Mythical | below the Grandmaster cutoff (`gm_cutoff_lp`, set by hand) |

Only an explicit `none` vets without a cap: the reply and the log channel say so (⚠️), and
`/checkgrowth` refuses to run.

### Where the numbers come from
- **Peaks and current rank:** League of Graphs, for the two seasons before `split_year`.
- **This season's peak, again:** op.gg's "Top tier", because League of Graphs can miss a short peak.
  The higher of the two counts, and the result names its source: "2026 peak (op.gg)". It's ignored
  if its season isn't one being checked, or (with a warning in the backend's log) isn't on the page.
- **Games:** op.gg's Champions page filtered to Ranked Solo/Duo, one season at a time (splits of a
  season are added together).

## Overrides
After an admin has checked a held or denied player by hand, they can make the change anyway with
`override: True` on [[replacemember command]] or [[subin command]]. For a team added with
[[addteam command]], recolour the name by hand instead (e.g. to Rostered Player).
Vetting is skipped and the log channel records who used the override.

## Growth clause
A player who was approved but has since climbed above the cap is a growth-clause player.
`/checkgrowth` (admin) re-checks rostered players' ranks (no game counts) and, for each one now
above the cap who isn't in the GC Tracker yet, colours their cell **Growth Clause** and adds a
[[GC Tracker Tab]] row. Results go to the log channel team by team. Use `team:` to check one team.
A cell whose player changed while the check ran is left alone (the log says so).

## Speed
- One browser at a time; each account opens a fresh browser session (about 45 seconds per
  account).
- At least 5 seconds' pause between two scrapes (`VET_PLAYER_PAUSE_SECS`), also across requests.
- The bot sends vetting requests **one at a time, in order**, whichever command they come from
  (`VetterClient` in `vetter_client.rs`).
- Results are cached per account for 24 hours (`VET_CACHE_HOURS`), so a retry is quick.
- `/replacemember` and `/subin` reply "⏳ Checking N players…" first, with how many requests are
  ahead in the queue.
- A request waits up to 14 minutes. It's retried once, after 3 seconds, if the backend is busy or
  unreachable, but not if it times out, so a stuck one doesn't hold up the queue twice.

The script uses SeleniumBase's UC mode, which hides that the browser is automated and tries to get
past bot checks. A player who can't be checked goes to manual review rather than being denied.

## Backend settings
| Variable | Default | |
|---|---|---|
| `VETTER` | `uc` | `uc` (or its old name `opgg`) checks players; `stub` approves everyone without a browser (testing) |
| `PYTHON_BIN`, `SCRAPER_SCRIPT` | (found automatically) | the Python to use and the path to `scrape_account.py` |
| `REGION` | `na` | region for League of Graphs and op.gg |
| `VET_CACHE_HOURS` | `24` | how long an account's data is reused |
| `VET_PLAYER_PAUSE_SECS` | `5` | shortest pause between two scrapes |
| `VET_SPLIT_YEAR` | `2027` | rules for requests that don't send their own |

## What a verdict carries
| Field | Used for |
|---|---|
| `status` | `approved`, `denied` or `manual_review`; the roster's status is the worst of its players' |
| `reason` | shown to admins and captains, and in the log channel |
| `notes` | extra lines, e.g. an alt with more games |
| `peak_rank` | the counted rank; written to the [[GC Tracker Tab]] |
| `growth_clause` | only in re-checks: the player is now above the cap |

Types are defined in the [[Shared Crate]] (`shared/src/vetting.rs`, ranks in `shared/src/rank.rs`).
The rule logic is the pure function `judge` in `autovetter.rs`, with tests for each rule; the
page reading and the browser are in `scrape_account.py`, which `uc_scraper.rs` runs.

## Where it's called
| Command | Vets | Denied | Manual review |
|---|---|---|---|
| [[vet command]] (after [[addteam command]]) | every purple name (red ones too with `failed:True`), one player per request | name turns red, reason in its cell note | keeps its colour; listed in the log channel |
| [[replacemember command]] | the new player | roster unchanged; private reply | roster unchanged; log channel told |
| [[subin command]] | the new player | roster unchanged; private reply | roster unchanged; log channel told |
| `/checkgrowth` | rostered players (rank only; purple and red names skipped) | n/a | listed in the log channel |

## Calling it directly
`POST /vet` with `Authorization: Bearer <VET_API_KEY>`. Players may be sent as raw `input` (op.gg
links or Riot IDs), which the backend parses with [[op.gg Parsing]]. `rules` is optional; without
it the backend uses `VET_SPLIT_YEAR` with no rank cap. Example in the [[Setup Guide]].
