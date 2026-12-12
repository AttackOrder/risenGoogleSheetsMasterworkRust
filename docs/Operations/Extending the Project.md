---
tags: [operations]
---
# Extending the Project

Two pieces are deliberately left as stubs (below). The [[Autovetter]] is real.

## 1. Changing the autovetter
`serverBackend/src/autovetter.rs`. The rules live in the pure function `judge`; add a rule there
with a test. Another data source (e.g. a different site) implements `AccountSource` and is
swapped in for `OpggScraper` in `serverBackend/src/main.rs`. If op.gg changes its page text,
fix the parsers in `opgg_page.rs` and update their test fixtures.

## 2. Real tournament codes
`discordBot/src/riot_codes.rs` ([[Riot Tournament Codes]]): implement `CodeProvider` with Riot's
tournament-v5 API and swap it in `Data::new` (`discordBot/src/commands/mod.rs`). The provider and
tournament ids can be stored per season in `SeasonMeta` ([[Season Discovery and Metadata]]).

## 3. Automatic results from Riot
`POST /riot/callback` in `serverBackend/src/http.rs` currently only logs. It could record each
game and, when a series is decided, write the result the same way [[reportmatch command]] does.

## Adding a slash command
1. Write an `async fn` with `#[poise::command(slash_command, guild_only, ephemeral)]` in
   `commands/admin.rs` or `captain.rs`. Start with `ctx.defer_ephemeral()`, and `require_admin`
   for admin commands.
2. Add it to the `commands` list in `run_bot` (`commands/mod.rs`).
3. Take `data.lock(&spreadsheet_id)` before writing to a sheet.
4. Command descriptions must be at most 100 characters (Discord's limit).

Helpers: [[Bot Framework and Permissions]]. Sheet access: [[Season Sheet Layout]].

## Changing the sheet layout
Edit the template freely, but keep the tab names and the labels the bot looks for
([[Season Sheet Layout]]). New columns on the Teams tab are fine; the bot finds its columns by
header text.
