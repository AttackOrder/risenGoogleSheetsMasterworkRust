//! The "Weekly Schedule" tab.
//!
//! Layout: one block of 4 columns per week (left tag, left score, right score, right
//! tag) plus a black spacer column, starting at column B. Row 2 holds "Week N", row 3
//! the date, rows 4+ the matches, then a few note rows.

use crate::google::sheets::{a1_range, grid_range, Grid};
use crate::google::GoogleClient;
use crate::schedule::standings::SeriesResult;
use anyhow::{Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

pub const TAB: &str = "Weekly Schedule";
static WEEK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^week\s*(\d+)$").unwrap());

#[derive(Debug, Clone)]
pub struct MatchSlot {
    pub row: usize,
    /// Column of the left team; scores are at +1 and +2, the right team at +3.
    pub col: usize,
    pub left: String,
    pub right: String,
    pub left_score: Option<u32>,
    pub right_score: Option<u32>,
}

impl MatchSlot {
    pub fn is_pairing(&self) -> bool {
        !self.left.is_empty() && !self.right.is_empty()
    }

    pub fn is_reported(&self) -> bool {
        self.left_score.is_some() && self.right_score.is_some()
    }

    pub fn involves(&self, a: &str, b: &str) -> bool {
        (self.left.eq_ignore_ascii_case(a) && self.right.eq_ignore_ascii_case(b))
            || (self.left.eq_ignore_ascii_case(b) && self.right.eq_ignore_ascii_case(a))
    }

    pub fn result(&self) -> Option<SeriesResult> {
        let (l, r) = (self.left_score?, self.right_score?);
        if !self.is_pairing() || l == r {
            return None;
        }
        Some(if l > r {
            SeriesResult { winner: self.left.clone(), loser: self.right.clone(), winner_games: l, loser_games: r }
        } else {
            SeriesResult { winner: self.right.clone(), loser: self.left.clone(), winner_games: r, loser_games: l }
        })
    }
}

#[derive(Debug, Clone)]
pub struct Week {
    #[allow(dead_code)]
    pub number: usize,
    pub col: usize,
    #[allow(dead_code)]
    pub date_text: String,
    pub matches: Vec<MatchSlot>,
}

#[derive(Debug, Clone)]
pub struct ScheduleTab {
    pub sheet_id: i64,
    pub label_row: usize,
    pub first_col: usize,
    pub stride: usize,
    pub weeks: Vec<Week>,
    pub match_start: usize,
    pub match_rows: usize,
    pub col_count: usize,
}

/// What to write for one week when generating the schedule.
pub struct WeekPlan {
    pub date_text: String,
    /// One entry per match row; `None` leaves the row empty.
    pub matches: Vec<Option<(String, String)>>,
}

impl ScheduleTab {
    /// `match_rows_hint` is the number of match rows the bot wrote last time, if known.
    pub async fn load(client: &GoogleClient, spreadsheet_id: &str, match_rows_hint: Option<usize>) -> Result<Self> {
        let grid = client.sheet_grid(spreadsheet_id, TAB, "A1:DZ300").await?;
        Self::parse(&grid, match_rows_hint)
    }

    pub fn parse(grid: &Grid, match_rows_hint: Option<usize>) -> Result<Self> {
        let (label_row, cols) = (0..grid.row_len())
            .find_map(|r| {
                let cols: Vec<(usize, usize)> = grid.rows[r]
                    .iter()
                    .enumerate()
                    .filter_map(|(c, cell)| {
                        WEEK_RE.captures(cell.text.trim()).map(|m| (c, m[1].parse().unwrap_or(0)))
                    })
                    .collect();
                (!cols.is_empty()).then_some((r, cols))
            })
            .context("the Weekly Schedule tab has no `Week 1` cell")?;
        let first_col = cols[0].0;
        let stride = cols.get(1).map(|c| c.0 - first_col).unwrap_or(5);
        let match_start = label_row + 2;
        let match_rows = match_rows_hint.unwrap_or_else(|| {
            // Match rows end at the first note sentence under the first week, or at a row
            // that is black across the whole week block (the bottom frame). A streamed match
            // is black only in its team cells, so it doesn't count.
            (match_start..grid.row_len())
                .find(|&r| {
                    let t = grid.text(r, first_col);
                    (t.contains(' ') && t.len() > 12) || (first_col..first_col + 4).all(|c| grid.cell(r, c).is_black())
                })
                .map(|r| r - match_start)
                .unwrap_or_else(|| grid.row_len().saturating_sub(match_start))
        });
        let score = |r: usize, c: usize| grid.text(r, c).parse::<u32>().ok();
        let weeks = cols
            .iter()
            .map(|&(col, number)| Week {
                number,
                col,
                date_text: grid.text(label_row + 1, col).to_string(),
                matches: (0..match_rows)
                    .map(|i| {
                        let row = match_start + i;
                        MatchSlot {
                            row,
                            col,
                            left: grid.text(row, col).to_string(),
                            right: grid.text(row, col + 3).to_string(),
                            left_score: score(row, col + 1),
                            right_score: score(row, col + 2),
                        }
                    })
                    .collect(),
            })
            .collect();
        Ok(Self {
            sheet_id: grid.props.sheet_id,
            label_row,
            first_col,
            stride,
            weeks,
            match_start,
            match_rows,
            col_count: grid.props.col_count,
        })
    }

    pub fn results(&self) -> Vec<SeriesResult> {
        self.weeks.iter().flat_map(|w| w.matches.iter().filter_map(MatchSlot::result)).collect()
    }

    pub fn any_reported(&self) -> bool {
        self.weeks.iter().any(|w| w.matches.iter().any(MatchSlot::is_reported))
    }

    /// Resizes the tab to `plans.len()` weeks × `rows` match rows and writes the plan.
    pub async fn write_plan(
        &self,
        client: &GoogleClient,
        spreadsheet_id: &str,
        plans: &[WeekPlan],
        rows: usize,
    ) -> Result<()> {
        let rows = rows.max(1);
        let w0 = self.weeks.len();
        let w = plans.len().max(1);
        let r0 = self.match_rows.max(1);
        let mut requests: Vec<Value> = Vec::new();

        // Match rows (done first; column changes don't affect row indices).
        if rows > r0 {
            requests.push(json!({ "insertDimension": {
                "range": { "sheetId": self.sheet_id, "dimension": "ROWS",
                           "startIndex": self.match_start + r0, "endIndex": self.match_start + rows },
                "inheritFromBefore": true
            }}));
        } else if rows < r0 {
            requests.push(json!({ "deleteDimension": { "range": {
                "sheetId": self.sheet_id, "dimension": "ROWS",
                "startIndex": self.match_start + rows, "endIndex": self.match_start + r0
            }}}));
        }

        // Week columns.
        let block_start = |k: usize| self.first_col + k * self.stride;
        if w > w0 {
            let at = block_start(w0);
            let count = (w - w0) * self.stride;
            if at >= self.col_count {
                requests.push(json!({ "appendDimension": {
                    "sheetId": self.sheet_id, "dimension": "COLUMNS", "length": at + count - self.col_count
                }}));
            } else {
                requests.push(json!({ "insertDimension": {
                    "range": { "sheetId": self.sheet_id, "dimension": "COLUMNS", "startIndex": at, "endIndex": at + count },
                    "inheritFromBefore": true
                }}));
            }
            requests.push(json!({ "copyPaste": {
                "source": { "sheetId": self.sheet_id, "startColumnIndex": block_start(0), "endColumnIndex": block_start(1) },
                "destination": { "sheetId": self.sheet_id, "startColumnIndex": at, "endColumnIndex": at + count },
                "pasteType": "PASTE_FORMAT"
            }}));
            requests.push(json!({ "unmergeCells": {
                "range": grid_range(self.sheet_id, self.label_row, self.label_row + 2, at, at + count)
            }}));
            for k in w0..w {
                for r in [self.label_row, self.label_row + 1] {
                    requests.push(json!({ "mergeCells": {
                        "range": grid_range(self.sheet_id, r, r + 1, block_start(k), block_start(k) + 4),
                        "mergeType": "MERGE_ALL"
                    }}));
                }
            }
        } else if w < w0 {
            requests.push(json!({ "deleteDimension": { "range": {
                "sheetId": self.sheet_id, "dimension": "COLUMNS",
                "startIndex": block_start(w), "endIndex": block_start(w0)
            }}}));
        }
        client.batch_update(spreadsheet_id, requests).await?;

        // Values: labels, dates, matches; scores cleared.
        let last_col = block_start(w - 1) + 3;
        let width = last_col - self.first_col + 1;
        let mut grid: Vec<Vec<Value>> = vec![vec![json!(""); width]; rows + 2];
        for (k, plan) in plans.iter().enumerate() {
            let c = k * self.stride;
            grid[0][c] = json!(format!("Week {}", k + 1));
            grid[1][c] = json!(plan.date_text);
            for (i, m) in plan.matches.iter().enumerate().take(rows) {
                if let Some((l, r)) = m {
                    grid[2 + i][c] = json!(l);
                    grid[2 + i][c + 3] = json!(r);
                }
            }
        }
        let range = a1_range(TAB, self.label_row, self.first_col, self.match_start + rows - 1, last_col);
        client.values_write(spreadsheet_id, vec![(range, grid)], false).await
    }

    /// Writes one match's scores (left, right).
    pub async fn write_scores(client: &GoogleClient, spreadsheet_id: &str, m: &MatchSlot, left: u32, right: u32) -> Result<()> {
        client
            .values_write(
                spreadsheet_id,
                vec![(a1_range(TAB, m.row, m.col + 1, m.row, m.col + 2), vec![vec![json!(left), json!(right)]])],
                true,
            )
            .await
    }

    /// Writes pairings into one week's rows starting at `first_row_offset`.
    pub async fn write_pairings(
        &self,
        client: &GoogleClient,
        spreadsheet_id: &str,
        week_index: usize,
        first_row_offset: usize,
        pairs: &[(String, String)],
    ) -> Result<()> {
        let week = self.weeks.get(week_index).context("that week is not on the schedule")?;
        let data = pairs
            .iter()
            .enumerate()
            .map(|(i, (l, r))| {
                let row = self.match_start + first_row_offset + i;
                (
                    a1_range(TAB, row, week.col, row, week.col + 3),
                    vec![vec![json!(l), json!(""), json!(""), json!(r)]],
                )
            })
            .collect();
        client.values_write(spreadsheet_id, data, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::sheets::{CellView, Color, SheetProps};

    fn row(cells: &[&str]) -> Vec<CellView> {
        cells.iter().map(|t| CellView { text: t.to_string(), ..Default::default() }).collect()
    }

    #[test]
    fn parses_fall_2026_layout() {
        let grid = Grid {
            props: SheetProps { sheet_id: 1, title: TAB.into(), row_count: 10, col_count: 36 },
            rows: vec![
                row(&[".."]),
                row(&["", "Week 1", "", "", "", "", "Week 2"]),
                row(&["", "September 12", "", "", "", "", "September 19"]),
                row(&["", "RFO", "0", "2", "RWZ", "", "RFO", "", "", "BARN"]),
                row(&["", "CBT", "2", "0", "RIBS", "", "RIBS", "1", "2", "GGS"]),
                row(&["", "Matches that are highlighted in black will be streamed"]),
            ],
        };
        let tab = ScheduleTab::parse(&grid, None).unwrap();
        assert_eq!(tab.label_row, 1);
        assert_eq!(tab.match_rows, 2);

        // The template: no note text, a black frame row under the matches, and a streamed
        // match whose team cells are black.
        let black = |t: &str| CellView { text: t.into(), bg: Some(Color::rgb(0, 0, 0)), ..Default::default() };
        let mut rows = grid.rows.clone();
        rows[3][1] = black("RFO");
        rows[3][4] = black("RWZ");
        rows[5] = (0..6).map(|_| black("")).collect();
        let template = Grid { rows, ..grid.clone() };
        let tab = ScheduleTab::parse(&template, None).unwrap();
        assert_eq!(tab.first_col, 1);
        assert_eq!(tab.stride, 5);
        assert_eq!(tab.match_rows, 2);
        assert_eq!(tab.weeks.len(), 2);
        assert_eq!(tab.weeks[1].date_text, "September 19");
        assert!(!tab.weeks[1].matches[0].is_reported());
        let results = tab.results();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].winner, "RWZ");
        assert_eq!(results[2].winner, "GGS");
        assert!(tab.weeks[0].matches[1].involves("ribs", "CBT"));
    }
}
