---
tags: [integration]
---
# Autovetter

Decides whether each player is eligible. Lives in the [[Server Backend]]
(`serverBackend/src/autovetter.rs`); the [[Discord Bot]] calls it through `vetter_client.rs`.
It reads **op.gg only** (solo queue), in a Chromium browser driven over WebDriver: the
`selenium` service in `docker-compose.yml` ([[Docker and Deployment]]).

## The rules
The bot sends the rules with every request: the season's rank cap from its sheet, the rest from
`[vetting]` in `config.toml` ([[Configuration]]). With `split_year = 2027`:

1. **Rank.** Each account's counted rank is its **2026 peak** or its **current rank**, whichever
   is higher. The account with the highest counted rank is the player's **highest account**
   (ties go to the account listed first). Its rank must be **at or below the tournament's cap**,
   or the player is denied.
2. **Games.** On the highest account only: **200 solo queue games in 2025+2026 or in
   2026+2027**, with **150 in one of those two seasons**. If another of the player's
   accounts has more games, the reply says so; those games still don't count.
3. **Not found.** An account op.gg doesn't know is denied ("check the Riot ID").
4. **Couldn't check.** A bot check, timeout or unexpected page puts the player on
   **manual review** (🔍): nothing changes, and the log channel says which player and why.

### Rank caps
Each season sheet stores its own cap in a hidden **Bot Settings** tab (`Rank cap` row), and
vetting reads it from there; the sheet's name and tournament name don't matter.
- `/newseason` writes the cap: its `rank_cap` option, or else the tournament's default from
  `[vetting.rank_caps]` in `config.toml`, or else leaves it empty (the reply says so).
- `/setrankcap tournament:<name> cap:<cap>` changes it later (logged). Admins can also unhide the tab and edit it.
- Values: a rank (`Emerald 1`, `Master 399 LP`), `GM cutoff` (uses `gm_cutoff_lp` from config) or `none`.
- Vetting **refuses** when the cap is empty or missing (e.g. a sheet made before this existed),
  unreadable, or `GM cutoff` while `gm_cutoff_lp` isn't set. The error says to run `/setrankcap`.
  Players are never approved on rank just because nobody set a cap.

Defaults in `config.toml`:

| Tournament | Cap (highest allowed) |
|---|---|
| Rampage | Platinum 1 |
| Unstoppable | Emerald 1 |
| Dominate | Diamond 1 |
| Divine | Master 399 LP |
| Mythical | below the Grandmaster cutoff (`gm_cutoff_lp`, set by hand) |

Only an explicit `none` vets without a cap: the reply and the log channel say so (⚠️), and
`/checkgrowth` refuses to run.

### Where the ranks come from
- **Peak:** while 2026 is op.gg's current season, its "Top tier" for the season. After op.gg
  rolls over to 2027, the 2026 row of the past-seasons table; op.gg may show the season's final
  rank there rather than its peak, so the reply calls it "op.gg's 2026 season rank".
- The current season is read from the profile's "S2026 play style" line. If op.gg shows a peak
  but no such line, the vetter can't tell which season the peak is from, so the player goes to
  **manual review** instead of being judged on the current rank alone.
- **Games:** the Champions page filtered to Ranked Solo/Duo, one season at a time (splits of a
  season are added together). A season op.gg doesn't list yet counts as 0.
- Before reading, the vetter presses op.gg's **Update** button when it's available.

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
- One browser at a time; each account opens a fresh browser session (about 10–30 seconds per
  account).
- 3 seconds' pause between players that needed the browser (`VET_PLAYER_PAUSE_SECS`).
- Results are cached per account for 24 hours (`VET_CACHE_HOURS`), so a retry is quick.
- The bot posts "⏳ Checking N players…" before it starts, and waits up to 14 minutes.

The browser is an ordinary automated Chromium; nothing hides that it's automated. Ad and tracker
domains are blocked so pages load faster. If op.gg starts showing bot checks, players go to
manual review rather than being denied.

## Backend settings
| Variable | Default | |
|---|---|---|
| `VETTER` | `opgg` | `stub` approves everyone without a browser (testing) |
| `WEBDRIVER_URL` | `http://localhost:4444` | the Selenium server; `http://selenium:4444` in Docker |
| `REGION` | `na` | op.gg region |
| `VET_CACHE_HOURS` | `24` | |
| `VET_PLAYER_PAUSE_SECS` | `3` | |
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
op.gg page reading is in `opgg_page.rs` (tested on saved page text) and the browser in
`opgg_scraper.rs`.

## Where it's called
| Command | Vets | Denied | Manual review |
|---|---|---|---|
| [[vet command]] (after [[addteam command]]) | every purple name, one team per request | name turns red, reason in its cell note | stays purple; listed in the log channel |
| [[replacemember command]] | the new player | roster unchanged; private reply | roster unchanged; log channel told |
| [[subin command]] | the new player | roster unchanged; private reply | roster unchanged; log channel told |
| `/checkgrowth` | rostered players (rank only; purple and red names skipped) | n/a | listed in the log channel |

## Calling it directly
`POST /vet` with `Authorization: Bearer <VET_API_KEY>`. Players may be sent as raw `input` (op.gg
links or Riot IDs), which the backend parses with [[op.gg Parsing]]. `rules` is optional; without
it the backend uses `VET_SPLIT_YEAR` with no rank cap. Example in the [[Setup Guide]].
