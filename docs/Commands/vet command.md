---
tags: [command, admin]
---
# /vet

**Who:** admin. **Code:** `vet` in `discordBot/src/commands/admin.rs`.

```text
/vet tournament:Unstoppable
/vet tournament:Unstoppable team:GGS
/vet tournament:Unstoppable failed:True
```

| Option | Required | Meaning |
|---|---|---|
| `tournament` | yes | tournament name or the sheet's full title (see [[Commands Overview]]) |
| `team` | no | only this team's tag; default every team |
| `failed` | no | `True` also vets **red** names (failed an earlier vet) again; default `False`, purple only |

Vets every **purple** name on the roster list of the [[Teams and Standings Tab]] with the
[[Autovetter]], using the season's rank cap from its sheet. Names [[addteam command]] adds start
purple; an admin can also colour any name purple by hand to have it (re-)vetted.

| Result | The name becomes |
|---|---|
| ✅ approved | the **Rostered Player** colour; any old note is cleared |
| ❌ denied (rank above the cap, too few games, account not found, not a Riot ID) | **red**, with the reason as a cell note |
| 🔍 couldn't be checked | keeps its colour: a purple name is tried again by the next `/vet`, a red one by the next with `failed:True` |

## Flow
1. Finds the purple names, plus the red ones with `failed:True` (any purple shade counts; light blue, green and yellow don't).
2. Replies with a "⏳ Vetting N names…" message; about 45 seconds per account the first time,
   instant for accounts checked in the last 24 hours.
3. Vets one player at a time. As each one finishes it recolours the cell and posts the result to
   the log channel, e.g. "✅ **GGS** Top `Name#Tag` (3/25): …".
4. Recolours only cells that still hold the name that was vetted, so a roster change made
   meanwhile isn't overwritten. If the backend itself stops answering, the run stops there and
   the remaining names keep their colour.
5. Posts a summary (passed / failed / left as they were) to the log channel and, if the run took less
   than Discord's 15-minute limit, as a reply.

To retry red names, for example after correcting a Riot ID or changing the rank cap, run `/vet` with
`failed:True`. To retry just one, colour it purple and run `/vet`. Ranks and game counts are reused for
24 hours ([[Autovetter]]), so someone who has just played more games may still fail until then.
