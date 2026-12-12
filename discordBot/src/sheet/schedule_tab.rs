//! The "Weekly Schedule" tab.
//!
//! Layout: one block of 4 columns per week (left tag, left score, right score, right
//! tag) plus a black spacer column, starting at column B. Row 2 holds "Week N", row 3
//! the date, rows 4+ the matches, then a few note rows.
//!
//! When the schedule is generated, every week gets Week 1's column widths, every match row
//! the first match row's height, and every match cell the sheet's usual colours with black
//! text, so highlights left in the template (black = streamed, grey = backup) don't carry over.

use crate::google::sheets::{a1_range, grid_range, Color, Grid};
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
    /// A score cell holds something other than a whole number.
    pub unreadable_score: bool,
}

impl MatchSlot {
    pub fn is_pairing(&self) -> bool {
        !self.left.is_empty() && !self.right.is_empty()
    }

    pub fn is_reported(&self) -> bool {
        self.left_score.is_some() && self.right_score.is_some()
    }

    /// Why this match has something in its score cells but doesn't count, if so (hand-entry mistakes).
    pub fn score_problem(&self) -> Option<&'static str> {
        if self.unreadable_score {
            Some("a score isn't a whole number")
        } else if self.left_score.is_none() && self.right_score.is_none() {
            None
        } else if !self.is_pairing() {
            Some("a team is missing")
        } else if !self.is_reported() {
            Some("only one side has a score")
        } else if self.left_score == self.right_score {
            Some("the score is level")
        } else {
            None
        }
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
    pub col: usize,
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
    /// The usual background of team cells and of score cells (highlights ignored).
    pub team_bg: Color,
    pub score_bg: Color,
}

/// The most common colour among `cells`, ignoring black (the "streamed" highlight). Ties go
/// to the lighter colour, so a grey "backup" highlight never wins a tie against white.
fn usual_color(cells: impl Iterator<Item = Option<Color>>, fallback: Color) -> Color {
    let mut counts: Vec<(Color, usize)> = Vec::new();
    for c in cells.flatten().filter(|c| !c.is_black()) {
        match counts.iter_mut().find(|(k, _)| *k == c) {
            Some(entry) => entry.1 += 1,
            None => counts.push((c, 1)),
        }
    }
    let light = |c: Color| c.r + c.g + c.b;
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(light(a.0).total_cmp(&light(b.0))))
        .map(|(c, _)| c)
        .unwrap_or(fallback)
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
                let cols: Vec<usize> = grid.rows[r]
                    .iter()
                    .enumerate()
                    .filter_map(|(c, cell)| WEEK_RE.is_match(cell.text.trim()).then_some(c))
                    .collect();
                (!cols.is_empty()).then_some((r, cols))
            })
            .context("the Weekly Schedule tab has no `Week 1` cell")?;
        let first_col = cols[0];
        let stride = cols.get(1).map(|c| c - first_col).unwrap_or(5);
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
        let match_cells = |offsets: &'static [usize]| {
            let rows = match_start..match_start + match_rows;
            cols.iter()
                .flat_map(move |&col| rows.clone().flat_map(move |r| offsets.iter().map(move |o| (r, col + o))))
                .map(|(r, c)| grid.cell(r, c).bg)
        };
        let team_bg = usual_color(match_cells(&[0, 3]), Color::rgb(0xd9, 0xea, 0xd3));
        let score_bg = usual_color(match_cells(&[1, 2]), Color::rgb(0xff, 0xff, 0xff));
        let weeks = cols
            .iter()
            .map(|&col| Week {
                col,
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
                            unreadable_score: [col + 1, col + 2]
                                .iter()
                                .any(|&c| !grid.text(row, c).is_empty() && score(row, c).is_none()),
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
            team_bg,
            score_bg,
        })
    }

    /// Formatting that makes `weeks` week blocks × `rows` match rows look alike: Week 1's
    /// column widths on every block, the first match row's height on every match row, and
    /// the usual colours with black text on every match cell. `widths`/`heights` are the
    /// tab's sizes before any change (Week 1 and the first match row don't move).
    pub fn uniform_format_requests(
        &self,
        weeks: usize,
        rows: usize,
        widths: &[Option<u32>],
        heights: &[Option<u32>],
    ) -> Vec<Value> {
        let size = |dimension: &str, start: usize, end: usize, px: u32| {
            json!({ "updateDimensionProperties": {
                "range": { "sheetId": self.sheet_id, "dimension": dimension, "startIndex": start, "endIndex": end },
                "properties": { "pixelSize": px },
                "fields": "pixelSize"
            }})
        };
        let mut requests = Vec::new();
        for k in 0..weeks {
            let start = self.first_col + k * self.stride;
            for off in 0..self.stride {
                if let Some(Some(px)) = widths.get(self.first_col + off) {
                    requests.push(size("COLUMNS", start + off, start + off + 1, *px));
                }
            }
        }
        if let Some(Some(px)) = heights.get(self.match_start) {
            requests.push(size("ROWS", self.match_start, self.match_start + rows, *px));
        }
        let black = Color::rgb(0, 0, 0);
        let paint = |col: usize, width: usize, bg: Color| {
            json!({ "repeatCell": {
                "range": grid_range(self.sheet_id, self.match_start, self.match_start + rows, col, col + width),
                "cell": { "userEnteredFormat": {
                    "backgroundColorStyle": bg.to_style_json(),
                    "textFormat": { "foregroundColorStyle": black.to_style_json() }
                }},
                // The plain colour fields are listed so they are cleared; the style fields win.
                "fields": "userEnteredFormat.backgroundColor,userEnteredFormat.backgroundColorStyle,\
                           userEnteredFormat.textFormat.foregroundColor,userEnteredFormat.textFormat.foregroundColorStyle"
            }})
        };
        for k in 0..weeks {
            let col = self.first_col + k * self.stride;
            requests.push(paint(col, 1, self.team_bg));
            requests.push(paint(col + 1, 2, self.score_bg));
            requests.push(paint(col + 3, 1, self.team_bg));
        }
        requests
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
        let (widths, heights) = client.dimension_sizes(spreadsheet_id, TAB).await?;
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
        client
            .batch_update(spreadsheet_id, self.uniform_format_requests(w, rows, &widths, &heights))
            .await?;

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
            props: SheetProps { sheet_id: 1, row_count: 10, col_count: 36 },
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
        assert_eq!(template.text(tab.label_row + 1, tab.weeks[1].col), "September 19");
        assert!(!tab.weeks[1].matches[0].is_reported());
        let results = tab.results();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].winner, "RWZ");
        assert_eq!(results[2].winner, "GGS");
        assert!(tab.weeks[0].matches[1].involves("ribs", "CBT"));
    }

    #[test]
    fn uniform_week_format() {
        let cell = |t: &str, hex: u32| CellView {
            text: t.into(),
            bg: Some(Color::rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)),
            ..Default::default()
        };
        let (green, grey, white, black) = (0xd9ead3, 0xbdbdbd, 0xffffff, 0x000000);
        // Like the live sheet: Week 1's scores grey (backup highlight), Week 2's white with one
        // black streamed match, and one team cell left black.
        let header = row(&["", "Week 1", "", "", "", "", "Week 2"]);
        let dates = row(&["", "Dec 13", "", "", "", "", "Dec 20"]);
        let m1 = vec![cell("", black), cell("A", green), cell("", grey), cell("", grey), cell("B", green), cell("", black),
                      cell("C", black), cell("", black), cell("", black), cell("D", black)];
        let m2 = vec![cell("", black), cell("E", green), cell("", grey), cell("", grey), cell("F", green), cell("", black),
                      cell("G", green), cell("", white), cell("", white), cell("H", green)];
        let m3 = vec![cell("", black), cell("I", green), cell("", grey), cell("", grey), cell("J", green), cell("", black),
                      cell("K", green), cell("", white), cell("", white), cell("L", green)];
        let frame: Vec<CellView> = (0..10).map(|_| cell("", black)).collect();
        let grid = Grid {
            props: SheetProps { sheet_id: 4, row_count: 8, col_count: 11 },
            rows: vec![row(&[""]), header, dates, m1, m2, m3, frame],
        };
        let tab = ScheduleTab::parse(&grid, None).unwrap();
        assert_eq!(tab.match_rows, 3);
        assert_eq!(tab.team_bg, Color::rgb(0xd9, 0xea, 0xd3));
        // Score cells: 6 grey, 4 white, 2 black (ignored), so grey is the most common here.
        assert_eq!(tab.score_bg, Color::rgb(0xbd, 0xbd, 0xbd));
        assert_eq!(
            usual_color([Some(Color::rgb(0xbd, 0xbd, 0xbd)), Some(Color::rgb(255, 255, 255))].into_iter(), Color::rgb(1, 1, 1)),
            Color::rgb(255, 255, 255),
            "ties go to the lighter colour"
        );
        assert_eq!(usual_color([Some(Color::rgb(0, 0, 0))].into_iter(), Color::rgb(1, 2, 3)), Color::rgb(1, 2, 3));

        // 4 weeks × 5 match rows; widths of Week 1 = 50,16,16,50,8.
        let widths: Vec<Option<u32>> = [8, 50, 16, 16, 50, 8, 8, 8, 8, 8, 8].iter().map(|&w| Some(w)).collect();
        let heights = vec![Some(12), Some(21), Some(21), Some(21), Some(21)];
        let reqs = tab.uniform_format_requests(4, 5, &widths, &heights);
        let col_sizes: Vec<(u64, u64)> = reqs
            .iter()
            .filter(|r| r["updateDimensionProperties"]["range"]["dimension"] == "COLUMNS")
            .map(|r| {
                let u = &r["updateDimensionProperties"];
                (u["range"]["startIndex"].as_u64().unwrap(), u["properties"]["pixelSize"].as_u64().unwrap())
            })
            .collect();
        let expected: Vec<(u64, u64)> =
            (0..4).flat_map(|k| [50, 16, 16, 50, 8].into_iter().enumerate().map(move |(o, w)| (1 + 5 * k + o as u64, w))).collect();
        assert_eq!(col_sizes, expected);
        let rows_req = reqs.iter().find(|r| r["updateDimensionProperties"]["range"]["dimension"] == "ROWS").unwrap();
        assert_eq!(rows_req["updateDimensionProperties"]["range"]["startIndex"], 3);
        assert_eq!(rows_req["updateDimensionProperties"]["range"]["endIndex"], 8);
        assert_eq!(rows_req["updateDimensionProperties"]["properties"]["pixelSize"], 21);

        let paints: Vec<&serde_json::Value> = reqs.iter().filter_map(|r| r.get("repeatCell")).collect();
        assert_eq!(paints.len(), 12, "team, scores, team for each of 4 weeks");
        for p in &paints {
            assert_eq!(p["range"]["startRowIndex"], 3);
            assert_eq!(p["range"]["endRowIndex"], 8);
            let tf = &p["cell"]["userEnteredFormat"]["textFormat"];
            assert_eq!(tf["foregroundColorStyle"]["rgbColor"], Color::rgb(0, 0, 0).to_json());
            let fields = p["fields"].as_str().unwrap();
            for f in ["backgroundColor,", "backgroundColorStyle,", "foregroundColor,", "foregroundColorStyle"] {
                assert!(fields.contains(&format!("userEnteredFormat.{}", if f.starts_with("fore") { format!("textFormat.{f}") } else { f.to_string() })), "{fields}");
            }
            assert!(!fields.contains(' '), "{fields}");
        }
        let week4_scores = paints.iter().find(|p| p["range"]["startColumnIndex"] == 17).unwrap();
        assert_eq!(week4_scores["range"]["endColumnIndex"], 19);
        assert_eq!(week4_scores["cell"]["userEnteredFormat"]["backgroundColorStyle"]["rgbColor"], tab.score_bg.to_json());
    }
}
