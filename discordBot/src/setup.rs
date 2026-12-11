//! `risen-bot setup-template <source_spreadsheet_id>`: copies an existing season sheet
//! (e.g. Fall 2026 Unstoppable) into the Shared Drive folder and empties it, keeping all
//! formatting, so `/newseason` can copy it. Prints the new template's id for the config.

use crate::config::Config;
use crate::google::sheets::{a1, a1_range, grid_range, Color};
use crate::google::GoogleClient;
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::ScheduleTab;
use crate::sheet::teams::{TeamsTab, TAB as TEAMS_TAB};
use crate::sheet::{self, GC_HEADER, GC_TAB};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;

const SCHEDULE_TEAM_BG: Color = Color::rgb(0xd9, 0xea, 0xd3);

pub async fn setup_template(cfg: &Config, google: &GoogleClient, source_id: &str) -> Result<()> {
    println!("Service account: {}", google.service_account_email());
    let file = google
        .drive_copy(source_id, "TEMPLATE - Season Sheet", &cfg.google.shared_folder_id, &HashMap::new())
        .await
        .context("copying the source sheet (does the service account have access to it and to the folder?)")?;
    let id = file.id.as_str();
    println!("Copied to {} ({id}); clearing data…", file.name);

    clear_teams(google, id, &cfg.league.region).await?;
    clear_schedule(google, id).await?;
    clear_bracket(google, id).await?;
    sheet::write_codes(google, id, "Codes", &[]).await?;
    google.values_clear(id, &[a1_range(GC_TAB, 0, 0, 999, 25)]).await?;
    google
        .values_write(
            id,
            vec![(a1_range(GC_TAB, 0, 0, 0, GC_HEADER.len() - 1), vec![GC_HEADER.iter().map(|h| json!(h)).collect()])],
            false,
        )
        .await?;

    println!();
    println!("Template ready: https://docs.google.com/spreadsheets/d/{id}/edit");
    println!("Put this in config.toml under [google]:");
    println!("template_spreadsheet_id = \"{id}\"");
    Ok(())
}

async fn clear_teams(google: &GoogleClient, id: &str, region: &str) -> Result<()> {
    let tab = TeamsTab::load(google, id, region).await?;
    let mut requests: Vec<Value> = Vec::new();
    let last_col = tab.cols.opgg.unwrap_or(tab.cols.players[9]);

    // Keep only the first group; delete the others bottom-up.
    for g in tab.groups.iter().skip(1).rev() {
        let end = g.slot_rows.last().copied().unwrap_or(g.header_row) + 1;
        requests.push(json!({ "deleteDimension": { "range": {
            "sheetId": tab.sheet_id, "dimension": "ROWS", "startIndex": g.header_row, "endIndex": end
        }}}));
    }
    if let Some(first) = tab.groups.first() {
        if let (Some(&r1), Some(&r2)) = (first.slot_rows.first(), first.slot_rows.last()) {
            requests.push(json!({ "repeatCell": {
                "range": grid_range(tab.sheet_id, r1, r2 + 1, 0, last_col + 1),
                "cell": {},
                "fields": "userEnteredValue,userEnteredFormat.textFormat.link,textFormatRuns"
            }}));
            requests.push(json!({ "repeatCell": {
                "range": grid_range(tab.sheet_id, r1, r2 + 1, tab.cols.players[0], tab.cols.players[9] + 1),
                "cell": { "userEnteredFormat": { "backgroundColor": tab.legend.rostered.to_json() } },
                "fields": "userEnteredFormat.backgroundColor"
            }}));
        }
    }

    // Hidden "Manager ID" column right after "op gg".
    let id_col = match tab.cols.manager_id {
        Some(c) => c,
        None => {
            let c = last_col + 1;
            if c >= tab.col_count {
                requests.push(json!({ "appendDimension": {
                    "sheetId": tab.sheet_id, "dimension": "COLUMNS", "length": c + 1 - tab.col_count
                }}));
            }
            c
        }
    };
    requests.push(json!({ "updateCells": {
        "range": grid_range(tab.sheet_id, tab.header_row, tab.header_row + 1, id_col, id_col + 1),
        "rows": [{ "values": [{ "userEnteredValue": { "stringValue": "Manager ID" } }] }],
        "fields": "userEnteredValue"
    }}));
    requests.push(json!({ "updateDimensionProperties": {
        "range": { "sheetId": tab.sheet_id, "dimension": "COLUMNS", "startIndex": id_col, "endIndex": id_col + 1 },
        "properties": { "hiddenByUser": true },
        "fields": "hiddenByUser"
    }}));
    google.batch_update(id, requests).await?;

    if let Some((r, c)) = tab.playoffs_begin {
        // Row numbers above the deleted groups are unchanged only if the footer is above them,
        // so read the position again.
        let tab = TeamsTab::load(google, id, region).await?;
        let (r, c) = tab.playoffs_begin.unwrap_or((r, c));
        google.values_clear(id, &[a1(TEAMS_TAB, r, c)]).await?;
    }
    Ok(())
}

async fn clear_schedule(google: &GoogleClient, id: &str) -> Result<()> {
    let tab = ScheduleTab::load(google, id, None).await?;
    let Some(last) = tab.weeks.last() else { return Ok(()) };
    let last_col = last.col + 3;
    let rows_end = tab.match_start + tab.match_rows.max(1) - 1;
    google
        .values_clear(id, &[a1_range(crate::sheet::schedule_tab::TAB, tab.label_row + 1, tab.first_col, rows_end, last_col)])
        .await?;
    let mut requests = Vec::new();
    for w in &tab.weeks {
        for c in [w.col, w.col + 3] {
            requests.push(json!({ "repeatCell": {
                "range": grid_range(tab.sheet_id, tab.match_start, rows_end + 1, c, c + 1),
                "cell": { "userEnteredFormat": { "backgroundColor": SCHEDULE_TEAM_BG.to_json() } },
                "fields": "userEnteredFormat.backgroundColor"
            }}));
        }
    }
    google.batch_update(id, requests).await?;
    Ok(())
}

async fn clear_bracket(google: &GoogleClient, id: &str) -> Result<()> {
    let tab = BracketTab::load(google, id).await?;
    if tab.round_cols == 0 {
        return Ok(());
    }
    let c1 = tab.first_round_col;
    let c2 = c1 + tab.round_cols;
    let requests = vec![
        json!({ "unmergeCells": { "range": grid_range(tab.sheet_id, tab.data_start, tab.frame_row, c1, c2) } }),
        json!({ "repeatCell": {
            "range": grid_range(tab.sheet_id, tab.data_start, tab.frame_row, c1, c2),
            "cell": { "userEnteredFormat": { "backgroundColor": Color::rgb(0xd9, 0xea, 0xd3).to_json() } },
            "fields": "userEnteredValue,userEnteredFormat.backgroundColor"
        }}),
        json!({ "repeatCell": {
            "range": grid_range(tab.sheet_id, tab.label_row + 1, tab.label_row + 2, c1, c2),
            "cell": {},
            "fields": "userEnteredValue"
        }}),
    ];
    google.batch_update(id, requests).await?;
    Ok(())
}
