---
tags: [integration]
---
# Autovetter

Decides whether each player is eligible. Lives in the [[Server Backend]]
(`serverBackend/src/autovetter.rs`); the [[Discord Bot]] calls it through `vetter_client.rs`.

> [!warning] Stub
> `StubAutovetter` **approves everyone** without checking anything. Replace it before relying on
> vetting; see [[Extending the Project]].

## The trait
```rust
#[async_trait]
pub trait Autovetter: Send + Sync {
    async fn vet_player(&self, player: &PlayerToVet) -> anyhow::Result<PlayerVerdict>;
    // Default: vets each player; approved only if all are.
    async fn vet_roster(&self, players: &[PlayerToVet]) -> anyhow::Result<VetResponse>;
}
```
`player.accounts` is always filled in by the time `vet_player` runs: all of the player's
accounts, main first, alts grouped together.

## What a verdict carries
| Field | Used for |
|---|---|
| `approved` | accept or deny |
| `reason` | shown to admins and captains, and in the log channel |
| `peak_rank` | written to the [[GC Tracker Tab]] |
| `growth_clause` | colours the player cell and adds a GC Tracker row |
| `flags` | extra labels (not used by the bot yet) |

Types are defined in the [[Shared Crate]].

## Where it's called
| Command | Vets | On deny |
|---|---|---|
| [[addteam command]] | the whole roster in one request | nothing added; private reply with every player's reason |
| [[replacemember command]] | the new player | roster unchanged; private reply |
| [[subin command]] | the new player | roster unchanged; private reply |

## Calling it directly
`POST /vet` with `Authorization: Bearer <VET_API_KEY>`. Players may be sent as raw `input` (op.gg
links or Riot IDs), which the backend parses with [[op.gg Parsing]]. Example in the
[[Setup Guide]].
