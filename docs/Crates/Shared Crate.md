---
tags: [crate]
---
# Shared Crate (`risen-shared`)

Folder: `shared/`. A small library used by both the [[Discord Bot]] and the [[Server Backend]],
so both sides parse player input and speak the autovetter protocol the same way.

| File | Contents |
|---|---|
| `src/riot_id.rs` | `RiotId` |
| `src/opgg.rs` | turning pasted text into Riot IDs; building op.gg links ([[op.gg Parsing]]) |
| `src/rank.rs` | tiers, ranks and rank caps |
| `src/vetting.rs` | autovetter request/response types ([[Autovetter]]) |

## `RiotId`
`{ game_name, tag_line }`, displayed as `Name#Tag`.
- `RiotId::parse("Hide on matcha #OwO")` tolerates spaces around `#` and collapses repeated spaces.
- `from_parts` checks lengths: name 1–16 characters, tag 2–5 letters or digits (Unicode allowed,
  e.g. `김코플`, `Étron`).
- `key()` gives a case- and whitespace-insensitive key (`hideonmatcha#owo`), used for
  duplicate checks everywhere.

## Vetting types
```rust
PlayerToVet  { slot: String, accounts: Vec<RiotId>, input: Option<String> }
VetRules     { rank_cap: Option<RankCap>, peak_seasons: Vec<u16>, game_windows: Vec<[u16; 2]>,
               min_total_games: u32, min_season_games: u32, recheck: bool }
VetRequest   { players: Vec<PlayerToVet>, rules: Option<VetRules> }
VetStatus    = approved | denied | manual_review
PlayerVerdict{ slot, accounts, status: VetStatus, reason: String, peak_rank: Option<String>,
               growth_clause: bool, notes: Vec<String> }
VetResponse  { status: VetStatus, players: Vec<PlayerVerdict> }
```
`accounts[0]` is the player's main account (shown on the sheet); the rest are alts. Send either
`accounts` or raw `input`; the backend parses `input` itself.

`VetRules::for_split(2027)` gives the league's default rules without a cap.

## Ranks
`src/rank.rs`: `Tier` (Iron…Challenger), `Rank` (tier, division 1–4 or 0 for apex tiers, LP;
ordered so higher ranks compare greater) and `RankCap` (`"Emerald 1"` allows all of Emerald 1;
`"Master 399 LP"` allows Master up to 399 LP). Parsing accepts op.gg's text (`"Emerald 4 83 LP"`,
`"Grandmaster 926"`, `"Challenger 3,879 LP"`) and short names (`plat`, `gm`).

## Dependencies
`serde`, `thiserror`, `regex`, `url`, `percent-encoding`.
