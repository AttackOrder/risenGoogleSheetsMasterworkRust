//! The "Playoff Bracket" tab.
//!
//! Layout: a "Qualification" header with the note cell below it, then one column per
//! round (name in the header row, date under it), match cells below, all inside a
//! black frame. The bot redraws the round columns for whatever bracket size is needed.

use crate::google::sheets::{a1, grid_range, Color, Grid};
use crate::google::GoogleClient;
use crate::schedule::playoffs::{bracket_shape, PlayoffMeta, PlayoffResult};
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

    /// The cell for each match of a bracket for `qualifiers` teams, by round and index,
    /// centred between the headers and the frame.
    pub fn cells(&self, qualifiers: usize) -> Vec<Vec<(usize, usize)>> {
        let shape = bracket_shape(qualifiers);
        // There's always one empty row above `data_start`, so leave an extra one below first.
        let spare = self.frame_row.saturating_sub(self.data_start + shape.height);
        let top = self.data_start + spare.saturating_sub(1) / 2;
        let place = |(r, rows): (usize, Vec<usize>)| rows.into_iter().map(|row| (top + row, self.first_round_col + r)).collect();
        shape.rows.into_iter().enumerate().map(place).collect()
    }

    /// Results already written in the bracket cells, keyed by match id.
    pub fn results(&self, meta: &PlayoffMeta) -> HashMap<String, PlayoffResult> {
        meta.matches
            .iter()
            .filter(|m| !meta.is_bye_match(m))
            .filter_map(|m| PlayoffResult::parse(self.grid.text(m.row, m.col)).map(|r| (m.id.clone(), r)))
            .collect()
    }

    /// Redraws the round columns for `meta` (which must use the positions from `cells`).
    pub async fn write_layout(&self, client: &GoogleClient, spreadsheet_id: &str, meta: &PlayoffMeta, note: &str) -> Result<()> {
        client.batch_update(spreadsheet_id, self.layout_requests(meta)).await?;

        let c1 = self.first_round_col;
        let mut data = Vec::new();
        for (r, round) in meta.rounds.iter().enumerate() {
            data.push((a1(TAB, self.label_row, c1 + r), vec![vec![json!(round.name)]]));
            data.push((a1(TAB, self.label_row + 1, c1 + r), vec![vec![json!(round.date.format(DATE_FORMAT).to_string())]]));
        }
        data.push((a1(TAB, self.label_row + 2, self.qual_col), vec![vec![json!(note)]]));
        client.values_write(spreadsheet_id, data, false).await?;
        self.write_matches(client, spreadsheet_id, meta, &HashMap::new()).await
    }

    /// The structure and formatting for `meta`: rows and columns, colours, no leftover
    /// formatting from the template or an earlier bracket.
    fn layout_requests(&self, meta: &PlayoffMeta) -> Vec<Value> {
        let rounds = meta.rounds.len();
        let rows_needed = bracket_shape(meta.qualifiers).height;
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
                "textFormat": { "bold": true, "foregroundColorStyle": Color::rgb(0, 0, 0).to_style_json() }
            }},
            // The plain text colour is listed so it is cleared; the style field wins.
            "fields": "userEnteredValue,userEnteredFormat.backgroundColor,userEnteredFormat.horizontalAlignment,\
                       userEnteredFormat.textFormat.bold,userEnteredFormat.textFormat.foregroundColor,\
                       userEnteredFormat.textFormat.foregroundColorStyle"
        }}));
        // Match rows go back to the sheet's normal text size (the headers keep theirs).
        let under_dates = self.label_row + 2;
        requests.push(json!({ "repeatCell": {
            "range": grid_range(self.sheet_id, under_dates, area_end, c1, c2),
            "cell": {},
            "fields": "userEnteredFormat.textFormat.fontSize"
        }}));
        // The qualification note is one box down to the frame, added rows included.
        let note = grid_range(self.sheet_id, under_dates, area_end, self.qual_col, self.qual_col + 1);
        requests.push(json!({ "unmergeCells": { "range": note } }));
        requests.push(json!({ "mergeCells": { "range": note, "mergeType": "MERGE_ALL" } }));
        // Boxes drawn inside the area go; the black frame around it stays.
        requests.push(json!({ "updateBorders": {
            "range": grid_range(self.sheet_id, self.label_row, area_end, c1, c2),
            "innerHorizontal": { "style": "NONE" },
            "innerVertical": { "style": "NONE" }
        }}));
        for m in meta.matches.iter().filter(|m| !meta.is_bye_match(m)) {
            requests.push(json!({ "repeatCell": {
                "range": grid_range(self.sheet_id, m.row, m.row + 1, m.col, m.col + 1),
                "cell": { "userEnteredFormat": { "backgroundColor": MATCH.to_json() } },
                "fields": "userEnteredFormat.backgroundColor"
            }}));
        }
        requests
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
            .filter(|m| !meta.is_bye_match(m))
            .map(|m| (a1(TAB, m.row, m.col), vec![vec![json!(meta.cell_text(m, results))]]))
            .collect();
        client.values_write(spreadsheet_id, data, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::sheets::{CellView, SheetProps};
    use crate::schedule::playoffs::build_bracket;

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
        let grid = Grid { props: SheetProps { sheet_id: 3, row_count: 16, col_count: 6 }, rows };
        let tab = BracketTab::parse(grid).unwrap();
        assert_eq!((tab.label_row, tab.qual_col, tab.first_round_col), (1, 1, 2));
        assert_eq!(tab.round_cols, 3);
        assert_eq!(tab.data_start, 4);
        assert_eq!(tab.frame_row, 15);
        // Six teams: an even V, centred in the 11 rows between the headers and the frame.
        assert_eq!(tab.cells(6)[0], [(4, 2), (4, 2), (12, 2), (12, 2)]);
        assert_eq!(tab.cells(6)[1], [(6, 3), (10, 3)]);
        assert_eq!(tab.cells(6)[2], [(8, 4)]);
        assert_eq!(tab.cells(4)[1], [(8, 3)]);

        let dates = [chrono::NaiveDate::from_ymd_opt(2027, 2, 20).unwrap(); 3];
        let cells = tab.cells(6);
        let meta = build_bracket(6, 5, &dates, |r, j| cells[r][j]);
        let requests = tab.layout_requests(&meta);
        let borders = requests.iter().find_map(|r| r.get("updateBorders")).unwrap();
        assert_eq!(borders["range"], grid_range(3, 1, 15, 2, 5), "stops at the frame");
        assert!(borders.get("right").is_none() && borders.get("bottom").is_none(), "the outer frame stays");
        let painted = requests.iter().filter(|r| {
            r["repeatCell"]["cell"]["userEnteredFormat"]["backgroundColor"] == MATCH.to_json()
        });
        assert_eq!(painted.count(), 5, "byes aren't drawn");

        // Twelve teams need 15 rows, 4 more than there are: the note's box and the text size
        // reset cover the added rows too.
        let cells = tab.cells(12);
        let meta = build_bracket(12, 5, &[dates[0]; 4], |r, j| cells[r][j]);
        let requests = tab.layout_requests(&meta);
        let merge = requests.iter().find_map(|r| r.get("mergeCells")).unwrap();
        assert_eq!(merge["range"], grid_range(3, 3, 19, 1, 2), "from under the header to the moved frame");
        let is_size = |r: &&Value| r["repeatCell"]["fields"] == "userEnteredFormat.textFormat.fontSize";
        let size = requests.iter().find(is_size).unwrap();
        assert_eq!(size["repeatCell"]["range"], grid_range(3, 3, 19, 2, 6), "every match row, not the headers");
    }
}
