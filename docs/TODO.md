---
tags: [todo]
---
# TODO: What's Left

Everything not finished, in order of importance. Tick boxes as items are done (Obsidian makes
them clickable).

## 1. Before the first real season
These need doing before the bot runs a live league.

- [x] **Do the live setup**: Google sign-in (OAuth + My Drive), Discord app, `config.toml` and
  `.env` ([[Setup Guide]]).
- [x] **Build and run the Docker image** (bot, backend and the `selenium` Chrome service)
  ([[Docker and Deployment]]).
- [x] **Run `setup-template`** and check the template looks right ([[Setup Template Command]]).
- [ ] **Finish the throwaway test season end to end.** Done so far: `/newseason`, `/addteam`
  (including adding rows to a full division), `/generatematches`. Still untested on a real sheet:
  `/reportmatch` (including a correction), standings order, playoff seeding, bracket advancement
  and the roster lock. The checklist is in [[Testing]].
- [ ] **Run `/vet` from Discord on a real roster.** The op.gg vetter has been tested directly
  against the backend, not yet through the bot ([[vet command]], [[Autovetter]]). If op.gg shows
  bot checks, names stay purple for manual review.
- [ ] **Set `gm_cutoff_lp`** in `config.toml` before a Mythical season; until then vetting for
  a `GM cutoff` season is refused ([[Configuration]]).
- [ ] **Add this season's major-event blackouts** (Worlds, MSI…) to `config.toml`
  ([[Calendar and Holidays]]).

## 2. Stubs to replace
Each piece already has its slot in the code; only the inside is missing.

- [x] **Real autovetter**: op.gg rank caps and game counts, `/vet` for purple names, manual review,
  overrides, per-season rank caps (`/setrankcap`), `/checkgrowth` ([[Autovetter]]).
- [ ] **Riot tournament codes**: register a provider and tournament per season, then generate real
  codes. Today `DummyCodeProvider` returns `PLACEHOLDER-…` codes. The organizer already has a
  production key. Code: `discordBot/src/riot_codes.rs`. See [[Riot Tournament Codes]].
- [ ] **Riot result callback**: record game results Riot posts to `POST /riot/callback`, and
  optionally report series automatically. Today it only logs the body.
  Code: `serverBackend/src/http.rs`.

## 3. Missing features
Not requested in the original spec, but likely to come up. Today each needs a manual sheet edit.

- [ ] **Change a team's captain/manager.** Today: edit the Manager cell and the hidden
  "Manager ID" cell by hand ([[Teams and Standings Tab]]).
- [ ] **Remove or withdraw a team** (and what happens to its scheduled matches).
- [ ] **Report a player name change.** The sheet says name changes must be reported, but there is
  no command to update a Riot ID without a full `/replacemember` and re-vetting.
- [ ] **Reschedule or forfeit a match.** No command moves a match to another week or records a
  forfeit.
- [ ] **Mark streamed and backup matches** (black/grey highlights on the schedule). Still done by
  hand ([[Weekly Schedule Tab]]).
- [ ] **Send codes to captains**: `/generatecodes` only writes to the sheet; no DMs or channel posts.
- [ ] **Other tournaments' templates and legends**: only the Unstoppable template is supported.
  Mythical's legend ("Updated Name", "Exception Player"…) isn't.

## 4. Known limitations
Behaviour that works but has edges worth knowing.

- [ ] **Correcting a playoff result after the next round was played** can leave later bracket
  cells inconsistent: the winner shown in the next match changes, but that match's result cell
  doesn't. Fix by hand for now ([[Playoff Bracket Tab]]).
- [ ] **Correcting a regular-season result after seeding** doesn't change the seeds.
  `/seedplayoffs` fixes that, but only until a playoff result exists ([[seedplayoffs command]]).
- [ ] **Swiss byes give no win or loss.** Confirm with the organizer; many Swiss events count a
  bye as a win ([[Pairings]]).
- [ ] **Swiss with several groups**: the next round is paired only once *every* group has
  finished the current week ([[Season Progression]]).
- [ ] **A captain who manages two teams in the same season** gets an error from captain commands
  that suggests the `tournament` option, which doesn't help there. An admin has to act for them
  with the `team` option ([[Bot Framework and Permissions]]).
- [ ] **One bot instance only**: write locks are in memory, so two instances could interleave
  edits to the same sheet ([[Docker and Deployment]]).
- [ ] **No automated tests for the Discord and Google parts**: only the logic and parsing are
  covered ([[Testing]]).
- [ ] **op.gg's past-season rank may be the final rank, not the peak.** Once op.gg moves to the
  next season, the previous season's peak comes from its past-seasons table, which may show the
  season's final rank instead ([[Autovetter]]).

## Related
- [[Design Decisions]]: why things work the way they do
- [[Extending the Project]]: how to build the stubbed pieces
