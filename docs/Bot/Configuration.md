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
| `auth` | `"service_account"` (default) or `"oauth"`; see [[Google API Client]] |
| `service_account_key_path` | service account JSON key; default `secrets/service-account.json` |
| `oauth_client_path` | `oauth` mode: OAuth client JSON from Google Cloud; default `secrets/oauth-client.json` |
| `oauth_token_path` | `oauth` mode: sign-in saved by `risen-bot google-login`; default `secrets/oauth-token.json` |
| `shared_folder_id` | folder for season sheets and screenshot folders: inside a Shared Drive for `service_account`, any folder the account can edit for `oauth` |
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

## Validation at startup
The bot refuses to start if: the time zone is unknown, `match_time` isn't `HH:MM`, a best-of is
even, or `disabled_holidays` names a holiday that doesn't exist (the error lists the valid names).
