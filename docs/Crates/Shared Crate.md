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
VetRequest   { players: Vec<PlayerToVet> }
PlayerVerdict{ slot, accounts, approved: bool, reason: String,
               peak_rank: Option<String>, growth_clause: bool, flags: Vec<String> }
VetResponse  { approved: bool, players: Vec<PlayerVerdict> }
```
`accounts[0]` is the player's main account (shown on the sheet); the rest are alts. Send either
`accounts` or raw `input`; the backend parses `input` itself.

## Dependencies
`serde`, `thiserror`, `regex`, `url`, `percent-encoding`.
