---
tags: [index]
---
# Risen League Bot

A Discord bot and server backend, written in Rust, that run League of Legends seasons on Google
Sheets. A season sheet holds rosters and standings, a weekly schedule, a playoff bracket,
tournament codes and a growth-clause tracker, laid out like the **Fall 2026 Unstoppable** sheet.

Open this `docs` folder as a vault in Obsidian and start here.

## Start here
- [[Setup Guide]]: getting everything running, from Google Cloud to the first season
- [[Architecture Overview]]: how the pieces fit together
- [[Commands Overview]]: every slash command and who can use it
- [[Design Decisions]]: why things work the way they do
- [[TODO]]: what is unfinished, stubbed or known to be limited

## Programs (crates)
- [[Discord Bot]] (`discordBot/`, `risen-bot`)
- [[Server Backend]] (`serverBackend/`, `risen-backend`)
- [[Shared Crate]] (`shared/`, `risen-shared`)

## Inside the bot
- [[Configuration]]
- [[Bot Framework and Permissions]]
- [[Google API Client]]
- [[Season Discovery and Metadata]]
- [[Setup Template Command]]

## The season sheet
- [[Season Sheet Layout]]
- [[Teams and Standings Tab]]
- [[Weekly Schedule Tab]]
- [[Playoff Bracket Tab]]
- [[Tournament Codes Tab]]
- [[GC Tracker Tab]]
- [[Tiebreakers Tab]]

## Scheduling and season logic
- [[Calendar and Holidays]]
- [[Pairings]]
- [[Standings and Tiebreakers]]
- [[Playoffs and Seeding]]
- [[Season Progression]]
- [[Roster Lock]]

## Integrations
- [[Autovetter]]
- [[op.gg Parsing]]
- [[Riot Tournament Codes]]

## Commands
- Admin: [[newseason command]], [[addteam command]], [[changecaptain command]], [[vet command]], [[generatematches command]],
  [[generatecodes command]], [[standings command]], [[seedplayoffs command]]; `/setrankcap` and `/checkgrowth` are in
  [[Autovetter]]
- Captain: [[replacemember command]], [[subin command]], [[reportmatch command]]

## Operations
- [[Docker and Deployment]]
- [[Testing]]
- [[Extending the Project]]
- [[Troubleshooting]]
