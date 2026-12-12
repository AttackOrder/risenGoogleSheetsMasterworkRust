---
tags: [architecture]
---
# Design Decisions

The choices that shape the project, with the reason for each. Most came from the organizer's
answers when the project was planned.

## The sheet is the source of truth
No database. Staff edit sheets by hand, and a separate store would drift out of sync. Every
command re-reads the cells it needs. The bot's own bookkeeping is kept inside the sheet as
developer metadata ([[Season Discovery and Metadata]]), so copying or restoring a sheet keeps
everything together.

## One template, copied per season
`/newseason` copies a blank template made from Fall 2026 Unstoppable by the
[[Setup Template Command]]. All formatting, conditional colours, notes and the legend come along,
and staff can change the look by editing the template, with no code changes.

## Layout found by labels, not fixed cells
The sheet code finds things by their labels ("Top", "Week 1", "Qualification", "Rostered Player"…)
rather than hard-coded cell addresses. Small manual layout changes don't break the bot.
See [[Season Sheet Layout]].

## OAuth first, service account optional
The recommended setup is `auth = "oauth"`: the bot acts as a real Google account (ideally a
dedicated one), which owns the files and stores them in its My Drive. It works with a free Gmail
account and needs no Google Workspace. The cost is a one-time browser sign-in, and the OAuth app
has to be published so the sign-in doesn't expire after 7 days.

A **service account** (`auth = "service_account"`) is the optional alternative: no person's
account is involved and nothing expires. But service accounts have no Drive storage of their
own, so files they create must live in a **Shared Drive**, which needs Google Workspace. See
[[Google API Client]] and [[Setup Guide]].

## Captains identified by Discord ID
The Manager column shows a display name, which can change. The manager's Discord user ID is kept
in a hidden "Manager ID" column ([[Teams and Standings Tab]]), and captain commands match on that.
Captain = manager.

## Add first, vet separately
`/addteam` writes the team at once with its players purple (not vetted), and `/vet` checks the
purple names later, one player at a time. Vetting takes about 45 seconds per account, so a whole
league can't be vetted inside one Discord reply; this way a slow or blocked op.gg never loses a
registration, and a failed name only turns that cell red with the reason in its note.
[[replacemember command]] and [[subin command]] still vet the new player before writing.

## Autovetter behind HTTP
The autovetter runs in the [[Server Backend]], not inside the bot, so it can be developed,
deployed and called by other tools separately (the backend's `/vet` endpoint).

## Multiple tournaments at once
Several tournaments (Unstoppable, Mythical, …) can run at the same time, one active season each.
Every command that acts on a season takes a required `tournament` option, so an admin or captain
always says which one they mean, even when only one is running.

## Additions not in the original request
- **[[seedplayoffs command]]**, so admins can settle unbreakable ties by reordering rows.
- A required `team_tag` on [[replacemember command]] and [[subin command]], so admins can act for any
  team and one person can captain several.
- Promoting a bench player with `/replacemember` frees their sub slot.
- The Teams tab is **re-sorted by standings** after every report ([[Standings and Tiebreakers]]).
- `/generatematches` deletes empty team rows left over from the template.
- Swiss byes give no win or loss; Swiss week 1 pairs in registration order ([[Pairings]]).
- Growth clause players are found by `/checkgrowth` and tracked on the [[GC Tracker Tab]].
- The GC Tracker tab is restructured into a simple table ([[GC Tracker Tab]]).
- Tournament codes are placeholders until the Riot API is connected ([[Riot Tournament Codes]]).
