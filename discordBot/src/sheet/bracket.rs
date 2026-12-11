//! The "Playoff Bracket" tab.
//!
//! Layout: a "Qualification" header with the note cell below it, then one column per
//! round (name in the header row, date under it), match cells below, all inside a
//! black frame. The bot redraws the round columns for whatever bracket size is needed.

use crate::google::sheets::{a1, grid_range, Color, Grid};
use crate::google::GoogleClient;
use crate::schedule::playoffs::{PlayoffMeta, PlayoffResult};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const TAB: &str = "Playoff Bracket";
/// Background of the round area outside match cells.
pub const BASE: Color = Color::rgb(0xd9, 0xea, 0xd3);
const MATCH: Color = Color::rgb(0xa4, 0xc2, 0xf4);
const DATE_FORMAT: &str = "%B %-d";

#[derive(Debug, Clone)]
pub struct BracketTab {
    pub sheet_id: i64,
    pub label_row: usize,
    pub qual_col: usize,
    pub first_round_col: usize,
    pub round_cols: usize,
    pub data_start: usize,
    pub frame_row: usize,
    grid: Grid,
}

impl BracketTab {
    pub async fn load(client: &GoogleClient, spreadsheet_id: &str) -> Result<Self> {
        let grid = client.sheet_grid(spreadsheet_id, TAB, "A1:Z200").await?;
        Self::parse(grid)
    }

    pub fn parse(grid: Grid) -> Result<Self> {
        let (label_row, qual_col) = grid
            .find("Qualification")
            .context("the Playoff Bracket tab has no `Qualification` header")?;
        let first_round_col = qual_col + 1;
        let round_cols = (first_round_col..first_round_col + 20)
            .take_while(|&c| {
                let t = grid.text(label_row, c).to_lowercase();
                t.contains("(bo") || t.contains("final") || t.contains("round")
            })
            .count();
        let data_start = label_row + 3;
        // The black frame under the bracket. A match cell can be black too (streamed matches
        // are highlighted black), so the frame row must also be black under "Qualification"
        // or across every round column.
        let round_end = first_round_col + round_cols.max(1);
        let frame_row = (data_start..grid.props.row_count.max(grid.row_len()))
            .find(|&r| {
                grid.cell(r, first_round_col).is_black()
                    && (grid.cell(r, qual_col).is_black()
                        || (first_round_col..round_end).all(|c| grid.cell(r, c).is_black()))
            })
            .unwrap_or(grid.props.row_count.max(data_start + 1));
        Ok(Self {
            sheet_id: grid.props.sheet_id,
            label_row,
            qual_col,
            first_round_col,
            round_cols,
            data_start,
            frame_row,
            grid,
        })
    }

    /// Where the bot puts match `index` of `round`.
    pub fn cell_for(&self, round: usize, index: usize) -> (usize, usize) {
        let row = self.data_start + (1usize << (round + 1)) * index + (1usize << round) - 1;
        (row, self.first_round_col + round)
    }

    /// Results already written in the bracket cells, keyed by match id.
    pub fn results(&self, meta: &PlayoffMeta) -> HashMap<String, PlayoffResult> {
        meta.matches
            .iter()
            .filter_map(|m| PlayoffResult::parse(self.grid.text(m.row, m.col)).map(|r| (m.id.clone(), r)))
            .collect()
    }

    /// Redraws the round columns for `meta` (which must use `cell_for` positions).
    pub async fn write_layout(&self, client: &GoogleClient, spreadsheet_id: &str, meta: &PlayoffMeta, note: &str) -> Result<()> {
        let rounds = meta.rounds.len();
        let rows_needed = meta.bracket_size - 1;
        let available = self.frame_row.saturating_sub(self.data_start);
        let mut requests: Vec<Value> = Vec::new();
        if rows_needed > available {
            requests.push(json!({ "insertDimension": {
                "range": { "sheetId": self.sheet_id, "dimension": "ROWS",
                           "startIndex": self.frame_row, "endIndex": self.frame_row + rows_needed - available },
                "inheritFromBefore": true
            }}));
        }
        if rounds > self.round_cols {
            let at = self.first_round_col + self.round_cols;
            requests.push(json!({ "insertDimension": {
                "range": { "sheetId": self.sheet_id, "dimension": "COLUMNS", "startIndex": at, "endIndex": at + rounds - self.round_cols },
                "inheritFromBefore": true
            }}));
        } else if rounds < self.round_cols {
            requests.push(json!({ "deleteDimension": { "range": {
                "sheetId": self.sheet_id, "dimension": "COLUMNS",
                "startIndex": self.first_round_col + rounds, "endIndex": self.first_round_col + self.round_cols
            }}}));
        }
        let area_end = self.data_start + rows_needed.max(available);
        let (c1, c2) = (self.first_round_col, self.first_round_col + rounds);
        requests.push(json!({ "unmergeCells": { "range": grid_range(self.sheet_id, self.label_row, area_end, c1, c2) } }));
        requests.push(json!({ "repeatCell": {
            "range": grid_range(self.sheet_id, self.label_row, area_end, c1, c2),
            "cell": { "userEnteredFormat": {
                "backgroundColor": BASE.to_json(),
                "horizontalAlignment": "CENTER",
                "textFormat": { "bold": true }
            }},
            "fields": "userEnteredValue,userEnteredFormat.backgroundColor,userEnteredFormat.horizontalAlignment,userEnteredFormat.textFormat.bold"
        }}));
        for m in meta.matches.iter().filter(|m| !meta.is_bye_match(m)) {
            requests.push(json!({ "repeatCell": {
                "range": grid_range(self.sheet_id, m.row, m.row + 1, m.col, m.col + 1),
                "cell": { "userEnteredFormat": { "backgroundColor": MATCH.to_json() } },
                "fields": "userEnteredFormat.backgroundColor"
            }}));
        }
        client.batch_update(spreadsheet_id, requests).await?;

        let mut data = Vec::new();
        for (r, round) in meta.rounds.iter().enumerate() {
            data.push((a1(TAB, self.label_row, c1 + r), vec![vec![json!(round.name)]]));
            data.push((a1(TAB, self.label_row + 1, c1 + r), vec![vec![json!(round.date.format(DATE_FORMAT).to_string())]]));
        }
        data.push((a1(TAB, self.label_row + 2, self.qual_col), vec![vec![json!(note)]]));
        client.values_write(spreadsheet_id, data, false).await?;
        self.write_matches(client, spreadsheet_id, meta, &HashMap::new()).await
    }

    /// Rewrites every match cell from the seeds and results.
    pub async fn write_matches(
        &self,
        client: &GoogleClient,
        spreadsheet_id: &str,
        meta: &PlayoffMeta,
        results: &HashMap<String, PlayoffResult>,
    ) -> Result<()> {
        let data = meta
            .matches
            .iter()
            .map(|m| (a1(TAB, m.row, m.col), vec![vec![json!(meta.cell_text(m, results))]]))
            .collect();
        client.values_write(spreadsheet_id, data, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::sheets::{CellView, SheetProps};

    #[test]
    fn finds_template_positions() {
        let mut rows = vec![Vec::new(); 16];
        let text = |t: &str| CellView { text: t.into(), ..Default::default() };
        rows[1] = vec![
            text(""),
            text("Qualification"),
            text("Quarterfinals (BO5)"),
            text("Semifinals (BO5)"),
            text("Finals (BO5)"),
            text(""),
        ];
        let black = || CellView { bg: Some(Color::rgb(0, 0, 0)), ..Default::default() };
        // A streamed match highlighted black must not be mistaken for the frame.
        rows[5] = vec![text(""), text(""), CellView { text: "TF 3-2 RFO".into(), ..black() }];
        rows[15] = vec![black(), black(), black(), black(), black(), black()];
        let grid = Grid { props: SheetProps { sheet_id: 3, title: TAB.into(), row_count: 16, col_count: 6 }, rows };
        let tab = BracketTab::parse(grid).unwrap();
        assert_eq!((tab.label_row, tab.qual_col, tab.first_round_col), (1, 1, 2));
        assert_eq!(tab.round_cols, 3);
        assert_eq!(tab.data_start, 4);
        assert_eq!(tab.frame_row, 15);
        // 8-slot bracket: first round at rows 4,6,8,10; semis 5,9; final 7.
        assert_eq!(tab.cell_for(0, 1), (6, 2));
        assert_eq!(tab.cell_for(1, 1), (9, 3));
        assert_eq!(tab.cell_for(2, 0), (7, 4));
    }
}
