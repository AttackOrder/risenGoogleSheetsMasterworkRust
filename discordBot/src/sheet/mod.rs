//! Reading and writing the season sheet's tabs.

pub mod bracket;
pub mod schedule_tab;
pub mod settings;
pub mod teams;
pub mod tiebreakers;

use crate::google::sheets::a1_range;
use crate::google::GoogleClient;
use anyhow::Result;
use serde_json::json;

pub const CODES_TAB: &str = "TOURNAMENT CODES";
pub const GC_TAB: &str = "GC Tracker";
pub const GC_HEADER: [&str; 5] = ["Player", "Peak Rank", "Team", "Tag", "Added"];

/// One row of the TOURNAMENT CODES tab.
pub struct CodeRow {
    pub matchup: String,
    pub codes: Vec<String>,
}

/// Replaces everything under the "Matchup | Game 1…" header with these rows.
pub async fn write_codes(client: &GoogleClient, spreadsheet_id: &str, title: &str, rows: &[CodeRow]) -> Result<()> {
    let max_games = rows.iter().map(|r| r.codes.len()).max().unwrap_or(5).max(5);
    client
        .values_clear(spreadsheet_id, &[a1_range(CODES_TAB, 0, 0, 499, 25)])
        .await?;
    let mut values = vec![vec![json!(title)]];
    let mut header = vec![json!("Matchup")];
    header.extend((1..=max_games).map(|g| json!(format!("Game {g}"))));
    values.push(header);
    for r in rows {
        let mut line = vec![json!(r.matchup)];
        line.extend(r.codes.iter().map(|c| json!(c)));
        values.push(line);
    }
    let last_row = values.len() - 1;
    client
        .values_write(spreadsheet_id, vec![(a1_range(CODES_TAB, 0, 0, last_row, max_games), values)], false)
        .await
}

/// Column A of the GC Tracker (player names), header included.
pub fn gc_players_range() -> String {
    a1_range(GC_TAB, 0, 0, 999, 0)
}

/// Adds a growth-clause player to the GC Tracker tab.
pub async fn append_gc_row(
    client: &GoogleClient,
    spreadsheet_id: &str,
    player: &str,
    peak_rank: &str,
    team: &str,
    tag: &str,
    date: &str,
) -> Result<()> {
    let existing = client.values_get(spreadsheet_id, &a1_range(GC_TAB, 0, 0, 999, 0)).await?;
    let next = existing.len().max(1);
    client
        .values_write(
            spreadsheet_id,
            vec![(
                a1_range(GC_TAB, next, 0, next, 4),
                vec![vec![json!(player), json!(peak_rank), json!(team), json!(tag), json!(date)]],
            )],
            false,
        )
        .await
}
