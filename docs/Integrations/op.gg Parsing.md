---
tags: [integration]
---
# op.gg Parsing

Code: `shared/src/opgg.rs` ([[Shared Crate]]). Turns whatever a captain pastes into a list of Riot
IDs. The first account is the one shown on the sheet; the rest are alts.

## Accepted input
| Input | Example |
|---|---|
| Riot ID | `Hide on matcha #OwO` |
| Several Riot IDs | `SCK#goat, guo#1303` (commas, semicolons, `\|` or new lines) |
| Profile link | `https://op.gg/lol/summoners/na/Chosen-SKT` |
| Any site language | `https://op.gg/fr/lol/summoners/na/Chosen-SKT`, `/pt-br/…` |
| Multi-search link | `https://op.gg/lol/multisearch/na?summoners=SCK%23goat%2Cguo%231303` |
| Old subdomain links | `http://na.op.gg/multisearch/na?summoners=…` |
| Lobby chat paste in a multi-search | `Brungus #69420 joined the lobby` (also French, Spanish, German, Italian, Portuguese, Polish, Turkish, Russian) |
| Link without `https://` or in `<…>` | `op.gg/lol/summoners/na/Kurgan-NA1`, `<https://…>` |
| A mix | `https://op.gg/…/Kurgan-NA1, Alt#NA2` |

Also cleaned up: invisible characters the League client adds when copying, full-width `＃`,
Discord's `\#` escaping. Duplicate accounts are removed (case- and space-insensitive).

## Rejected (with a clear message)
- links for another region (the league is `na` only; see `region` in [[Configuration]]);
- old `userName=` links, which have no tag line;
- op.gg pages that aren't profiles or multi-searches;
- text that isn't a valid `Name#Tag`.

## Building links
- `multisearch_url(accounts, region)`: used for alt links in player cells and the team's
  "op gg" column ([[Teams and Standings Tab]]).
- `profile_url(account, region)`.

Every case above has a unit test ([[Testing]]).
