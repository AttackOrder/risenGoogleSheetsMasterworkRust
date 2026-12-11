---
tags: [bot, google]
---
# Google API Client

Code: `discordBot/src/google/`. A small hand-written client for Drive v3 and Sheets v4; no
Google SDK is used.

## Authentication (`auth.rs`)
Service-account OAuth:
1. Reads the JSON key (`client_email`, `private_key`, `token_uri`).
2. Signs a JWT (RS256) with scopes `spreadsheets` and `drive`.
3. Trades it for an access token at Google's token endpoint.
4. Caches the token until about a minute before it expires.

## Requests and retries (`mod.rs`)
`GoogleClient::send` attaches the token and **retries up to 5 times** with doubling back-off
(starting at 0.8 s) on rate limits (429), server errors (5xx), timeouts and connection failures.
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
