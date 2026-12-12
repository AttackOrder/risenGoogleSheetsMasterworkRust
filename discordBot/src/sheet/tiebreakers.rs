//! The "Tiebreakers" tab: one row per tiebreaker match, empty unless tiebreakers are played.
//!
//! ```text
//! Tiebreakers
//! Match         | Winner | Score | Loser | Reported  | Screenshot
//! Tiebreaker 1  |        |       |       |           |
//! Tiebreaker 2  |        |       |       |           |
//! Tiebreaker 3  |        |       |       |           |
//! ```
//! `/newseason` adds the tab (or empties one copied from the template); `/reportmatch
//! week:tiebreaker1…3` fills its row (and adds the tab first on sheets made before it existed).
//! `setup-template` empties it. Results don't change seeding by themselves.

use crate::google::sheets::{a1_range, grid_range, string_cell, Color};
use crate::google::GoogleClient;
use crate::schedule::stage::TIEBREAKERS;
use anyhow::{Context, Result};
use serde_json::{json, Value};

pub const TAB: &str = "Tiebreakers";
const HEADER: [&str; 6] = ["Match", "Winner", "Score", "Loser", "Reported", "Screenshot"];
const WIDTHS: [u32; 6] = [110, 90, 60, 90, 100, 320];
const HEADER_ROW: usize = 1;

/// Sheet row (0-based) of tiebreaker `n` (1-based).
fn row_of(n: u8) -> usize {
    HEADER_ROW + n as usize
}

/// One reported tiebreaker.
pub struct TiebreakerResult<'a> {
    pub winner: &'a str,
    pub loser: &'a str,
    pub score: String,
    pub date: String,
    pub screenshot: &'a str,
}

/// The tab's sheet id, adding and laying out the tab if the sheet doesn't have one.
pub async fn ensure_tab(client: &GoogleClient, spreadsheet_id: &str) -> Result<i64> {
    if let Some((id, _)) = client.tabs(spreadsheet_id).await?.into_iter().find(|(_, t)| t == TAB) {
        return Ok(id);
    }
    let reply = client
        .batch_update(
            spreadsheet_id,
            vec![json!({ "addSheet": { "properties": {
                "title": TAB,
                "gridProperties": { "rowCount": 12, "columnCount": HEADER.len(), "frozenRowCount": 2 }
            }}})],
        )
        .await
        .context("adding the Tiebreakers tab")?;
    let id = reply["replies"][0]["addSheet"]["properties"]["sheetId"]
        .as_i64()
        .context("Google didn't return the new Tiebreakers tab's id")?;
    client.batch_update(spreadsheet_id, layout_requests(id)).await?;
    Ok(id)
}

/// [`ensure_tab`], then empties every result row: a tab copied from the template must not
/// carry an old season's results.
pub async fn reset_tab(client: &GoogleClient, spreadsheet_id: &str) -> Result<i64> {
    let id = ensure_tab(client, spreadsheet_id).await?;
    client.batch_update(spreadsheet_id, vec![clear_results_request(id)]).await?;
    Ok(id)
}

/// Empties the result rows if the sheet has the tab; does nothing otherwise.
pub async fn clear_if_present(client: &GoogleClient, spreadsheet_id: &str) -> Result<()> {
    if let Some((id, _)) = client.tabs(spreadsheet_id).await?.into_iter().find(|(_, t)| t == TAB) {
        client.batch_update(spreadsheet_id, vec![clear_results_request(id)]).await?;
    }
    Ok(())
}

/// Clears winner, score, loser, date and the screenshot link of every tiebreaker row.
fn clear_results_request(tab_id: i64) -> Value {
    json!({ "repeatCell": {
        "range": grid_range(tab_id, row_of(1), row_of(TIEBREAKERS) + 1, 1, HEADER.len()),
        "cell": {},
        "fields": "userEnteredValue,userEnteredFormat.textFormat.link"
    }})
}

fn layout_requests(id: i64) -> Vec<Value> {
    let bold = |bg: Option<Color>| {
        let mut f = json!({ "textFormat": { "bold": true } });
        if let Some(bg) = bg {
            f["backgroundColor"] = bg.to_json();
        }
        f
    };
    let header_bg = Color::rgb(0xa4, 0xc2, 0xf4);
    let mut requests = vec![
        json!({ "updateCells": {
            "range": grid_range(id, 0, 1, 0, 1),
            "rows": [{ "values": [{ "userEnteredValue": { "stringValue": TAB },
                                    "userEnteredFormat": { "textFormat": { "bold": true, "fontSize": 12 } } }] }],
            "fields": "userEnteredValue,userEnteredFormat.textFormat"
        }}),
        json!({ "updateCells": {
            "range": grid_range(id, HEADER_ROW, HEADER_ROW + 1, 0, HEADER.len()),
            "rows": [{ "values": HEADER.iter().map(|h| json!({
                "userEnteredValue": { "stringValue": h }, "userEnteredFormat": bold(Some(header_bg))
            })).collect::<Vec<_>>() }],
            "fields": "userEnteredValue,userEnteredFormat.textFormat,userEnteredFormat.backgroundColor"
        }}),
        json!({ "updateCells": {
            "range": grid_range(id, row_of(1), row_of(TIEBREAKERS) + 1, 0, 1),
            "rows": (1..=TIEBREAKERS).map(|n| json!({ "values": [{
                "userEnteredValue": { "stringValue": format!("Tiebreaker {n}") }, "userEnteredFormat": bold(None)
            }] })).collect::<Vec<_>>(),
            "fields": "userEnteredValue,userEnteredFormat.textFormat"
        }}),
        json!({ "updateBorders": {
            "range": grid_range(id, HEADER_ROW, row_of(TIEBREAKERS) + 1, 0, HEADER.len()),
            "top": { "style": "SOLID" }, "bottom": { "style": "SOLID" }, "left": { "style": "SOLID" },
            "right": { "style": "SOLID" }, "innerHorizontal": { "style": "SOLID" }, "innerVertical": { "style": "SOLID" }
        }}),
        json!({ "updateCells": {
            "range": grid_range(id, row_of(TIEBREAKERS) + 2, row_of(TIEBREAKERS) + 3, 0, 1),
            "rows": [{ "values": [string_cell(
                "Filled in by /reportmatch week:tiebreaker1–3. Stays empty unless tiebreakers are played. \
                 Tiebreaker results don't reseed the playoffs: reorder the Teams tab and run /seedplayoffs."
            )] }],
            "fields": "userEnteredValue"
        }}),
    ];
    for (i, px) in WIDTHS.iter().enumerate() {
        requests.push(json!({ "updateDimensionProperties": {
            "range": { "sheetId": id, "dimension": "COLUMNS", "startIndex": i, "endIndex": i + 1 },
            "properties": { "pixelSize": px },
            "fields": "pixelSize"
        }}));
    }
    requests
}

/// The winner already recorded for tiebreaker `n`, if any.
pub async fn recorded_winner(client: &GoogleClient, spreadsheet_id: &str, n: u8) -> Result<Option<String>> {
    let row = row_of(n);
    let values = client.values_get(spreadsheet_id, &a1_range(TAB, row, 1, row, 1)).await?;
    Ok(values.first().and_then(|r| r.first()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

/// Writes tiebreaker `n`'s row. Values are written as plain text, so a score like `2-1`
/// never turns into a date.
pub fn result_request(tab_id: i64, n: u8, r: &TiebreakerResult) -> Value {
    let row = row_of(n);
    let mut link = string_cell(if r.screenshot.is_empty() { "" } else { "Screenshot" });
    if !r.screenshot.is_empty() {
        link["userEnteredFormat"] = json!({ "textFormat": { "link": { "uri": r.screenshot } } });
    }
    json!({ "updateCells": {
        "range": grid_range(tab_id, row, row + 1, 1, HEADER.len()),
        "rows": [{ "values": [string_cell(r.winner), string_cell(&r.score), string_cell(r.loser), string_cell(&r.date), link] }],
        "fields": "userEnteredValue,userEnteredFormat.textFormat.link"
    }})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_result() {
        assert_eq!(row_of(1), 2);
        assert_eq!(row_of(3), 4);
        let r = TiebreakerResult { winner: "GGS", loser: "RFO", score: "1-0".into(), date: "1/5/2027".into(), screenshot: "https://x" };
        let req = result_request(9, 2, &r);
        let u = &req["updateCells"];
        assert_eq!(u["range"]["sheetId"], 9);
        assert_eq!(u["range"]["startRowIndex"], 3);
        assert_eq!(u["range"]["startColumnIndex"], 1);
        assert_eq!(u["range"]["endColumnIndex"], 6);
        let v = &u["rows"][0]["values"];
        assert_eq!(v[0]["userEnteredValue"]["stringValue"], "GGS");
        assert_eq!(v[1]["userEnteredValue"]["stringValue"], "1-0");
        assert_eq!(v[4]["userEnteredFormat"]["textFormat"]["link"]["uri"], "https://x");
        // The layout labels exactly three tiebreaker rows under the header.
        let layout = layout_requests(9);
        let labels = &layout[2]["updateCells"];
        assert_eq!(labels["range"]["startRowIndex"], 2);
        assert_eq!(labels["range"]["endRowIndex"], 5);
        assert_eq!(labels["rows"][2]["values"][0]["userEnteredValue"]["stringValue"], "Tiebreaker 3");
        // Clearing covers columns B–F of the three result rows only (the labels stay).
        let clear = &clear_results_request(9)["repeatCell"]["range"];
        assert_eq!((clear["startRowIndex"].as_u64(), clear["endRowIndex"].as_u64()), (Some(2), Some(5)));
        assert_eq!((clear["startColumnIndex"].as_u64(), clear["endColumnIndex"].as_u64()), (Some(1), Some(6)));
    }
}




