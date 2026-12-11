---
tags: [integration]
---
# Riot Tournament Codes

Code: `discordBot/src/riot_codes.rs`. Used by [[generatecodes command]]; written to the
[[Tournament Codes Tab]].

> [!warning] Placeholder
> `DummyCodeProvider` returns fake codes like `PLACEHOLDER-1A2B3C4D-G1`. The organizer already has
> a production key; connecting it is planned work. See [[Extending the Project]].

## The trait
```rust
pub struct CodeRequest<'a> { matchup: &'a str, count: u32, label: &'a str }

#[async_trait]
pub trait CodeProvider: Send + Sync {
    async fn generate(&self, request: &CodeRequest<'_>) -> anyhow::Result<Vec<String>>;
}
```
`count` is one code per possible game: 3 for a best of three, 5 for a best of five.

## Plan for the real provider (Riot tournament-v5)
1. Once per season: `POST /lol/tournament/v5/providers` (region + callback URL, which should
   point at the backend's `/riot/callback`), then `POST /lol/tournament/v5/tournaments`
   (provider id + season name). Store both ids, e.g. in the season metadata
   ([[Season Discovery and Metadata]]).
2. Per match: `POST /lol/tournament/v5/codes?tournamentId=…&count=<games>` with
   `teamSize 5`, `pickType TOURNAMENT_DRAFT`, `mapType SUMMONERS_RIFT`, `spectatorType ALL`.
3. Swap `DummyCodeProvider` for the new type in `Data::new` (`discordBot/src/commands/mod.rs`).

## Result callback
Riot posts each finished game to the provider's callback URL. The backend already has
`POST /riot/callback` ([[Server Backend]]), which only logs the body for now. Later it could
report results automatically instead of [[reportmatch command]].
