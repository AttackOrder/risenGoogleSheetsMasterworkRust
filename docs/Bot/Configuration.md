---
tags: [bot]
---
# Configuration

Code: `discordBot/src/config.rs`. Example file: `config.example.toml` at the repository root.

The bot reads a TOML file from `RISEN_CONFIG` (default `config.toml` in the working directory).
**Secrets never go in the file**; they come from environment variables:

| Variable | Used by | Meaning |
|---|---|---|
| `DISCORD_TOKEN` | bot | the Discord bot token |
| `VET_API_KEY` | bot and backend | shared secret for `POST /vet` |
| `RISEN_CONFIG` | bot | path to the config file |
| `RUST_LOG` | both | log filter, e.g. `info` or `debug` |

With Docker, put `DISCORD_TOKEN` and `VET_API_KEY` in `.env` ([[Docker and Deployment]]).

## Sections
### `[discord]`
| Key | Meaning |
|---|---|
| `guild_id` | the one server the bot serves; commands are registered there |
| `admin_role_id` | members with this role can use admin commands |
| `log_channel_id` | every roster change and report is posted here |

### `[google]`
| Key | Meaning |
|---|---|
| `auth` | `"oauth"` (recommended; set in `config.example.toml`) or `"service_account"` (optional, needs a Shared Drive; also used when `auth` is left out); see [[Google API Client]] |
| `service_account_key_path` | service account JSON key; default `secrets/service-account.json` |
| `oauth_client_path` | `oauth` mode: OAuth client JSON from Google Cloud; default `secrets/oauth-client.json` |
| `oauth_token_path` | `oauth` mode: sign-in saved by `risen-bot google-login`; default `secrets/oauth-token.json` |
| `shared_folder_id` | folder for season sheets and screenshot folders: any folder the account can edit (e.g. in its My Drive) for `oauth`, inside a Shared Drive for `service_account` |
| `template_spreadsheet_id` | printed by the [[Setup Template Command]]; empty until then |

### `[backend]`
| Key | Meaning |
|---|---|
| `url` | where the backend is: `http://backend:8080` in Docker, `http://localhost:8080` locally |

### `[league]` (all optional)
| Key | Default | Meaning |
|---|---|---|
| `region` | `na` | op.gg region accepted ([[op.gg Parsing]]) |
| `timezone` | `America/New_York` | time zone for match times |
| `match_time` | `20:00` | match start time, `HH:MM` |
| `title_pattern` | `{season} {year} {tournament}` | new sheet title ([[newseason command]]) |
| `roster_lock_hours` | `48` | see [[Roster Lock]] |
| `regular_best_of` | `3` | games in a regular-season series |
| `playoff_best_of` | `5` | games in a playoff series |

### `[schedule]` (optional)
| Key | Meaning |
|---|---|
| `disabled_holidays` | built-in holidays to ignore, by name |
| `[[schedule.blackouts]]` | extra no-match dates: `name`, `start`, optional inclusive `end` |

See [[Calendar and Holidays]] for the built-in list.

### `[vetting]` (optional)
Rules sent to the [[Autovetter]]. Defaults shown.
| Key | Meaning |
|---|---|
| `split_year` (2027) | split being vetted: peak rank from the year before, games from (year−2)+(year−1) or (year−1)+year |
| `min_total_games` (200) | solo queue games needed in two seasons combined |
| `min_season_games` (150) | solo queue games needed in one of them |
| `gm_cutoff_lp` (unset) | Master LP of the Grandmaster cutoff; sheets whose cap is `GM cutoff` allow up to one LP below it |
| `[vetting.rank_caps]` | **default** cap per tournament name, written into new sheets by `/newseason`, e.g. `Unstoppable = "Emerald 1"`, `Divine = "Master 399 LP"`, `Mythical = "GM cutoff"` |

Vetting reads each season's cap from its sheet (hidden Bot Settings tab), not from here; see
[[Autovetter]]. Writing `[vetting.rank_caps]` replaces the default list (Rampage, Unstoppable,
Dominate, Divine, Mythical), so list every tournament. A tournament not listed gets no cap, and
vetting refuses until an admin sets one with `/setrankcap` (`none` is allowed there).

## Validation at startup
The bot refuses to start if: the time zone is unknown, `match_time` isn't `HH:MM`, a best-of is
even, `disabled_holidays` names a holiday that doesn't exist (the error lists the valid names),
a rank cap isn't a rank (`"Emerald 1"`, `"Master 399 LP"`), `"GM cutoff"` or `"none"`, or
`split_year` isn't between 2001 and 2100.
