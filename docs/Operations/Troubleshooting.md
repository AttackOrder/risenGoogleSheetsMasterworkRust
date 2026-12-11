---
tags: [operations]
---
# Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| Bot exits: `reading config file config.toml` | config missing or wrong path | copy `config.example.toml`; set `RISEN_CONFIG` ([[Configuration]]) |
| `DISCORD_TOKEN environment variable is not set` | `.env` missing or not loaded | fill `.env`; with plain `cargo run`, set it in the terminal |
| Slash commands don't appear | wrong `guild_id`, or bot added without `applications.commands` | check the id; re-invite with both scopes ([[Setup Guide]]) |
| `this command is for admins only` | caller lacks `admin_role_id` | give the role, or check the id |
| `you are not the captain of a team in any active season` | Manager ID doesn't match | the team was added with a different manager; re-add or edit the hidden Manager ID cell |
| `Google API error (403) … storage quota` | sheet created outside a Shared Drive | use a Shared Drive folder ([[Design Decisions]]) |
| `Google API error (404)` on copy | service account can't see the template or folder | add it as Content manager on the Shared Drive; share the template with it |
| Can't add the service account to the Shared Drive | Workspace blocks outside members | ask the Workspace admin to allow it ([[Setup Guide]]) |
| `Could not make the sheet viewable by anyone with the link` | Shared Drive forbids link sharing | share by hand; the season still works |
| `could not reach the autovetter` | backend not running or wrong `[backend] url` | start the backend; in Docker use `http://backend:8080` |
| `the autovetter returned 401` | different `VET_API_KEY` in bot and backend | use the same key in both |
| `the Teams tab has no header row` / `no Week 1 cell` / `no Qualification header` | tab renamed or labels changed | restore names/labels ([[Season Sheet Layout]]) |
| `there is no active season` | no `/newseason` yet, or sheet created by hand | sheets must be made with [[newseason command]] |
| `more than one tournament is running` | several active seasons | add the `tournament` option |
| `the schedule already has results` | regenerating mid-season | add `overwrite: True` ([[generatematches command]]) |
| Rosters refused during playoffs | [[Roster Lock]] | report the match, or have an admin make the change |
| Wrong score reported | captain mistake | an admin runs [[reportmatch command]] again, or edits the cells |
| Google errors 429 in the log | rate limit | retried automatically; if persistent, slow down bulk commands |

Logs: `docker compose logs -f bot` / `backend`, or the terminal when running with `cargo`. Set
`RUST_LOG=debug` for more detail.
