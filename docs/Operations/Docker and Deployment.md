---
tags: [operations]
---
# Docker and Deployment

Files at the repository root: `Dockerfile`, `docker-compose.yml`, `.dockerignore`, `.env.example`.

## The image
One image, `risen-league:latest`, contains both programs:
- built in `rust:1-bookworm` with `cargo build --release --locked`;
- runs on `debian:bookworm-slim` as an unprivileged user, with CA certificates for HTTPS;
- default command `risen-bot`; working directory `/app`; `RISEN_CONFIG=/app/config.toml`.

It's a Linux image. On Windows it runs under **Docker Desktop** with the WSL 2 backend, on macOS
under **Docker Desktop** (Intel or Apple Silicon, e.g. a Mac mini), and natively on Linux. It
builds for the machine's own chip. For a Mac mini that stays up (start at sign-in, no sleep),
see "Running on a Mac mini" in the [[Setup Guide]].

## docker-compose services
| Service | Command | Needs |
|---|---|---|
| `backend` | `risen-backend` | `VET_API_KEY` from `.env`; port 8080 published; vetting settings ([[Autovetter]]) |
| `selenium` | `selenium/standalone-chromium` | Chromium for the autovetter, one session at a time; made for Intel/AMD and ARM (`standalone-chrome` has no ARM build, so it fails on Apple Silicon); uncomment port 7900 to watch it in a browser (password `secret`) |
| `bot` | `risen-bot` | `DISCORD_TOKEN`, `VET_API_KEY`; mounts `config.toml` read-only and `secrets/` writable (so `google-login` can save its sign-in) |

The bot reaches the backend at `http://backend:8080` inside the compose network. Publishing port
8080 is only needed if something outside Docker calls `/vet` (or, later, Riot's callback). If not,
you can remove the `ports` section.

Both services restart automatically unless stopped.

## Everyday commands
```powershell
docker compose up -d              # start
docker compose logs -f bot        # follow the bot's log
docker compose restart bot        # after editing config.toml
docker compose build; docker compose up -d   # after pulling new code
docker compose down               # stop
docker compose run --rm bot risen-bot setup-template <id>   # one-off template creation
docker compose run --rm -p 8085:8085 bot risen-bot google-login   # one-off sign-in, auth = "oauth" only
```

## Hosting notes
- The bot keeps no local state ([[Design Decisions]]); you can move it to another machine by
  copying `config.toml`, `.env` and `secrets/`.
- Run only **one** bot instance per Discord server; the per-sheet write locks are in memory
  ([[Bot Framework and Permissions]]).
- For Riot's result callback later, the backend must be reachable from the internet over HTTPS
  (e.g. behind a reverse proxy). See [[Riot Tournament Codes]].

Setup from scratch: [[Setup Guide]].
