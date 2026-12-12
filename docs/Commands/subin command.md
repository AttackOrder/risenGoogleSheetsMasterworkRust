---
tags: [command, captain]
---
# /subin

**Who:** team captain; admins with the `team` option. **Code:** `subin` / `replace_slot` in
`discordBot/src/commands/captain.rs`.

```text
/subin tournament:Unstoppable sub_slot:2 new_player:Fangus#8093
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes, first | tournament name (`Unstoppable`) or the sheet's full title ([[Commands Overview]]) |
| `sub_slot` | yes | 1–5 |
| `new_player` | yes | Riot ID or op.gg / multi-op.gg link ([[op.gg Parsing]]) |
| `team` | no | admins only: the tag of the team to act for |
| `override` | no | admins only: `True` skips vetting (after checking a held or denied player by hand); the log says so |

## Flow
Same as [[replacemember command]], with these differences:
- the target is a sub slot, so the "op gg" starters link doesn't change;
- a player already anywhere on a roster (including your own) is refused;
- an occupied slot is **overwritten**, and the reply says who was replaced
  ("GGS Sub 2: `old` replaced by `new`"), or that the slot was empty.

Also subject to the playoff [[Roster Lock]] and the [[Autovetter]] (with the same manual review and
admin `override: True` as [[replacemember command]]).
