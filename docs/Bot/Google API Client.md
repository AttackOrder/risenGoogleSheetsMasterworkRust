---
tags: [bot, google]
---
# Google API Client

Code: `discordBot/src/google/`. A small hand-written client for Drive v3 and Sheets v4; no
Google SDK is used.

## Authentication (`auth.rs`, `login.rs`)
Two modes, chosen by `[google] auth` ([[Configuration]]). Both use the scopes `spreadsheets`
and `drive`, and cache the access token until about a minute before it expires.

| | `oauth` (recommended) | `service_account` (optional) |
|---|---|---|
| Acts as | a real Google account | a service account |
| Files owned by | that account | the service account (no storage of its own) |
| Where sheets can go | any folder the account can edit, including My Drive | a **Shared Drive** only |
| Secret files | `oauth-client.json` + `oauth-token.json` | `service-account.json` key |
| How a token is got | trade the saved refresh token at Google's token endpoint | sign a JWT (RS256) with the private key, trade it at Google's token endpoint |

`service_account` is also what the bot uses when `auth` is left out of `config.toml`;
`config.example.toml` sets `oauth`.

**`risen-bot google-login [port]`** (`login.rs`) is the one-time sign-in for `oauth`: it prints a
Google consent link (offline access, so Google returns a refresh token), waits on
`http://localhost:<port>` (default 8085) for the browser to come back with a code, checks the
`state` value, trades the code for a refresh token, looks up the account's email, and writes
`oauth-token.json`. If it can't write the file (e.g. a read-only mount), it prints the JSON for
you to save. Inside Docker it listens on all interfaces so the published port reaches it.

If Google says a file can't be created because service accounts have no storage quota, the
error adds a hint to use a Shared Drive folder or switch to `oauth`.

## Requests and retries (`mod.rs`)
`GoogleClient::send` attaches the token and **retries up to 5 times** with doubling back-off
(starting at 0.8 s):
- always on rate limits (429) and connection failures (the request never reached Google);
- on timeouts and server errors (5xx) only for requests that are safe to repeat: reads, writes
  to fixed cells, and `batchUpdate`s without row, column, tab or metadata inserts, deletes or
  moves. A timeout can come after Google already did the work, so copying a file, uploading a
  screenshot or inserting rows is never sent twice; the command fails with the error instead.
Other errors become `Google API error (<status>): <Google's message>`.

## Drive (`drive.rs`)
All calls pass `supportsAllDrives` so Shared Drives work.

| Function | Use |
|---|---|
| `drive_copy` | copy the template into the folder with `appProperties` ([[newseason command]]) |
| `drive_list` | query files across Shared Drives, newest first, all pages |
| `drive_update_app_properties` | mark seasons active/inactive ([[Season Discovery and Metadata]]) |
| `drive_find_or_create_folder` | the season's screenshots folder |
| `drive_upload` | multipart upload of a match screenshot ([[reportmatch command]]) |
| `drive_trash` | trash a half-made season sheet when [[newseason command]] fails |
| `drive_share_anyone_reader` | "anyone with the link can view" |

`q_escape` escapes names for Drive queries (e.g. apostrophes in team names).

## Sheets (`sheets.rs`)
| Function | Use |
|---|---|
| `sheet_grid` | reads a range **with formatting**: text, hyperlink and background colour per cell |
| `values_get` / `values_write` / `values_clear` | plain value access (batch) |
| `batch_update` | structural and formatting requests in one atomic batch |
| `metadata_get` / `metadata_set` | spreadsheet-level developer metadata |

Helpers: `Grid` (0-based cells with `text`, `find`), `Color` (with `is_black`, used to find the
black separator rows), `col_letter`, `a1`, `a1_range`, `grid_range`, `string_cell`.

Hyperlinks are read from the cell's hyperlink, its text-format link, or the first link in its
text runs, so links created any of those ways are recognised.
