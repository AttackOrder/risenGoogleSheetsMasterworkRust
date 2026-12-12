//! Sheets v4 calls plus a light grid model (text, hyperlink and background colour per cell).

use super::GoogleClient;
use anyhow::{Context, Result};
use serde_json::{json, Value};

const SHEETS: &str = "https://sheets.googleapis.com/v4/spreadsheets";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        Some(Self {
            r: f("red"),
            g: f("green"),
            b: f("blue"),
        })
    }

    pub fn to_json(self) -> Value {
        json!({ "red": self.r, "green": self.g, "blue": self.b })
    }

    /// As a `ColorStyle` (Sheets' newer colour fields, which win over the plain ones).
    pub fn to_style_json(self) -> Value {
        json!({ "rgbColor": self.to_json() })
    }

    pub fn is_black(self) -> bool {
        self.r < 0.05 && self.g < 0.05 && self.b < 0.05
    }

    /// Any shade of purple or violet (blue and red both above green, blue strongest).
    /// Light blue, green, yellow and red don't count.
    pub fn is_purple(self) -> bool {
        self.b > self.g + 0.05 && self.r > self.g && self.b >= self.r
    }

    /// Any shade of red (red well above green and blue).
    pub fn is_red(self) -> bool {
        self.r > self.g + 0.2 && self.r > self.b + 0.2
    }
}

#[derive(Debug, Clone, Default)]
pub struct CellView {
    pub text: String,
    pub link: Option<String>,
    pub bg: Option<Color>,
}

impl CellView {
    pub fn is_black(&self) -> bool {
        self.bg.is_some_and(Color::is_black)
    }
}

#[derive(Debug, Clone)]
pub struct SheetProps {
    pub sheet_id: i64,
    #[allow(dead_code)]
    pub title: String,
    pub row_count: usize,
    pub col_count: usize,
}

/// Cells of one tab, 0-based from A1.
#[derive(Debug, Clone)]
pub struct Grid {
    pub props: SheetProps,
    pub rows: Vec<Vec<CellView>>,
}

impl Grid {
    pub fn cell(&self, row: usize, col: usize) -> &CellView {
        static EMPTY: CellView = CellView {
            text: String::new(),
            link: None,
            bg: None,
        };
        self.rows.get(row).and_then(|r| r.get(col)).unwrap_or(&EMPTY)
    }

    pub fn text(&self, row: usize, col: usize) -> &str {
        self.cell(row, col).text.trim()
    }

    pub fn row_len(&self) -> usize {
        self.rows.len()
    }

    /// First cell whose trimmed text equals `needle` (case-insensitive).
    pub fn find(&self, needle: &str) -> Option<(usize, usize)> {
        self.rows.iter().enumerate().find_map(|(r, row)| {
            row.iter()
                .position(|c| c.text.trim().eq_ignore_ascii_case(needle))
                .map(|c| (r, c))
        })
    }
}

/// 0-based column index → letters (0 → A, 26 → AA).
pub fn col_letter(mut col: usize) -> String {
    let mut s = String::new();
    col += 1;
    while col > 0 {
        let m = (col - 1) % 26;
        s.insert(0, (b'A' + m as u8) as char);
        col = (col - 1) / 26;
    }
    s
}

/// A1 reference for a 0-based cell on a tab.
pub fn a1(tab: &str, row: usize, col: usize) -> String {
    format!("'{}'!{}{}", tab.replace('\'', "''"), col_letter(col), row + 1)
}

/// A1 range between two 0-based cells (inclusive).
pub fn a1_range(tab: &str, row1: usize, col1: usize, row2: usize, col2: usize) -> String {
    format!(
        "'{}'!{}{}:{}{}",
        tab.replace('\'', "''"),
        col_letter(col1),
        row1 + 1,
        col_letter(col2),
        row2 + 1
    )
}

/// A grid range for batchUpdate requests (end indices exclusive).
pub fn grid_range(sheet_id: i64, row1: usize, row2: usize, col1: usize, col2: usize) -> Value {
    json!({
        "sheetId": sheet_id,
        "startRowIndex": row1, "endRowIndex": row2,
        "startColumnIndex": col1, "endColumnIndex": col2
    })
}

pub fn string_cell(s: &str) -> Value {
    json!({ "userEnteredValue": { "stringValue": s } })
}

impl GoogleClient {
    /// The ids of every tab in the spreadsheet.
    pub async fn tab_ids(&self, spreadsheet_id: &str) -> Result<Vec<i64>> {
        let v = self
            .get(&format!("{SHEETS}/{spreadsheet_id}"), &[("fields", "sheets.properties.sheetId")])
            .await?;
        Ok(v["sheets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["properties"]["sheetId"].as_i64())
            .collect())
    }

    /// Pixel widths of a tab's columns (from A) and heights of its rows (from 1).
    pub async fn dimension_sizes(&self, spreadsheet_id: &str, tab: &str) -> Result<(Vec<Option<u32>>, Vec<Option<u32>>)> {
        let range = format!("'{}'", tab.replace('\'', "''"));
        let v = self
            .get(
                &format!("{SHEETS}/{spreadsheet_id}"),
                &[
                    ("ranges", range.as_str()),
                    ("fields", "sheets.data(columnMetadata.pixelSize,rowMetadata.pixelSize)"),
                ],
            )
            .await
            .with_context(|| format!("reading column widths of `{tab}`"))?;
        let sizes = |key: &str| -> Vec<Option<u32>> {
            v["sheets"][0]["data"][0][key]
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| m["pixelSize"].as_u64().map(|p| p as u32))
                .collect()
        };
        Ok((sizes("columnMetadata"), sizes("rowMetadata")))
    }

    /// The titles of every tab in the spreadsheet, hidden ones included.
    pub async fn tab_titles(&self, spreadsheet_id: &str) -> Result<Vec<String>> {
        Ok(self.tabs(spreadsheet_id).await?.into_iter().map(|(_, title)| title).collect())
    }

    /// (sheet id, title) of every tab, hidden ones included.
    pub async fn tabs(&self, spreadsheet_id: &str) -> Result<Vec<(i64, String)>> {
        let v = self
            .get(&format!("{SHEETS}/{spreadsheet_id}"), &[("fields", "sheets.properties(sheetId,title)")])
            .await?;
        Ok(v["sheets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let p = &s["properties"];
                Some((p["sheetId"].as_i64()?, p["title"].as_str()?.to_string()))
            })
            .collect())
    }

    /// Reads text, hyperlinks and background colours of `range` (A1, including the tab name).
    pub async fn sheet_grid(&self, spreadsheet_id: &str, tab: &str, cells: &str) -> Result<Grid> {
        let range = format!("'{}'!{cells}", tab.replace('\'', "''"));
        let fields = "sheets(properties(sheetId,title,gridProperties(rowCount,columnCount)),\
                      data(startRow,startColumn,rowData(values(formattedValue,hyperlink,\
                      effectiveFormat(backgroundColor),userEnteredFormat(textFormat(link)),\
                      textFormatRuns(format(link))))))";
        let v = self
            .get(
                &format!("{SHEETS}/{spreadsheet_id}"),
                &[("ranges", range.as_str()), ("includeGridData", "true"), ("fields", fields)],
            )
            .await
            .with_context(|| format!("reading tab `{tab}`"))?;
        let sheet = &v["sheets"][0];
        let props = parse_props(&sheet["properties"]);
        let data = &sheet["data"][0];
        let start_row = data["startRow"].as_u64().unwrap_or(0) as usize;
        let start_col = data["startColumn"].as_u64().unwrap_or(0) as usize;
        let mut rows = vec![Vec::new(); start_row];
        for row in data["rowData"].as_array().into_iter().flatten() {
            let mut cells = vec![CellView::default(); start_col];
            for value in row["values"].as_array().into_iter().flatten() {
                let link = value["hyperlink"]
                    .as_str()
                    .or_else(|| value["userEnteredFormat"]["textFormat"]["link"]["uri"].as_str())
                    .or_else(|| {
                        value["textFormatRuns"]
                            .as_array()
                            .and_then(|runs| runs.iter().find_map(|r| r["format"]["link"]["uri"].as_str()))
                    })
                    .map(String::from);
                cells.push(CellView {
                    text: value["formattedValue"].as_str().unwrap_or_default().to_string(),
                    link,
                    bg: Color::from_json(&value["effectiveFormat"]["backgroundColor"]),
                });
            }
            rows.push(cells);
        }
        Ok(Grid { props, rows })
    }

    /// Reads formatted values of one A1 range.
    pub async fn values_get(&self, spreadsheet_id: &str, range: &str) -> Result<Vec<Vec<String>>> {
        let v = self
            .get(&format!("{SHEETS}/{spreadsheet_id}/values/{}", encode_path(range)), &[])
            .await?;
        Ok(v["values"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|r| {
                        r.as_array()
                            .map(|c| c.iter().map(|x| x.as_str().unwrap_or_default().to_string()).collect())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Writes several ranges of values. `user_entered` lets Sheets parse numbers and dates.
    pub async fn values_write(
        &self,
        spreadsheet_id: &str,
        data: Vec<(String, Vec<Vec<Value>>)>,
        user_entered: bool,
    ) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let body = json!({
            "valueInputOption": if user_entered { "USER_ENTERED" } else { "RAW" },
            "data": data.into_iter().map(|(range, values)| json!({ "range": range, "values": values })).collect::<Vec<_>>()
        });
        self.post_idempotent(&format!("{SHEETS}/{spreadsheet_id}/values:batchUpdate"), &[], &body)
            .await
            .context("writing values")?;
        Ok(())
    }

    pub async fn values_clear(&self, spreadsheet_id: &str, ranges: &[String]) -> Result<()> {
        if ranges.is_empty() {
            return Ok(());
        }
        self.post_idempotent(
            &format!("{SHEETS}/{spreadsheet_id}/values:batchClear"),
            &[],
            &json!({ "ranges": ranges }),
        )
        .await?;
        Ok(())
    }

    /// Runs structural/formatting requests in one atomic batch.
    pub async fn batch_update(&self, spreadsheet_id: &str, requests: Vec<Value>) -> Result<Value> {
        if requests.is_empty() {
            return Ok(Value::Null);
        }
        let url = format!("{SHEETS}/{spreadsheet_id}:batchUpdate");
        let body = json!({ "requests": requests });
        if requests.iter().all(is_repeatable) {
            self.post_idempotent(&url, &[], &body).await
        } else {
            self.post(&url, &[], &body).await
        }
        .context("updating the sheet")
    }

    /// Reads a spreadsheet-level developer metadata value.
    pub async fn metadata_get(&self, spreadsheet_id: &str, key: &str) -> Result<Option<(i64, String)>> {
        let body = json!({ "dataFilters": [{ "developerMetadataLookup": { "metadataKey": key } }] });
        let v = self
            .post_idempotent(&format!("{SHEETS}/{spreadsheet_id}/developerMetadata:search"), &[], &body)
            .await?;
        Ok(v["matchedDeveloperMetadata"].as_array().and_then(|list| {
            list.iter().find_map(|m| {
                let md = &m["developerMetadata"];
                Some((md["metadataId"].as_i64()?, md["metadataValue"].as_str()?.to_string()))
            })
        }))
    }

    /// Creates or replaces a spreadsheet-level developer metadata value.
    pub async fn metadata_set(&self, spreadsheet_id: &str, key: &str, value: &str) -> Result<()> {
        let request = match self.metadata_get(spreadsheet_id, key).await? {
            Some((id, _)) => json!({ "updateDeveloperMetadata": {
                "dataFilters": [{ "developerMetadataLookup": { "metadataId": id } }],
                "developerMetadata": { "metadataValue": value },
                "fields": "metadataValue"
            }}),
            None => json!({ "createDeveloperMetadata": { "developerMetadata": {
                "metadataKey": key,
                "metadataValue": value,
                "location": { "spreadsheet": true },
                "visibility": "DOCUMENT"
            }}}),
        };
        self.batch_update(spreadsheet_id, vec![request]).await?;
        Ok(())
    }
}

/// Whether doing this batchUpdate request twice leaves the sheet as doing it once. Requests
/// that add, remove or move rows, columns, tabs or metadata don't.
fn is_repeatable(request: &Value) -> bool {
    const NOT_REPEATABLE: [&str; 10] = [
        "insertDimension",
        "appendDimension",
        "deleteDimension",
        "moveDimension",
        "insertRange",
        "deleteRange",
        "appendCells",
        "addSheet",
        "duplicateSheet",
        "createDeveloperMetadata",
    ];
    request.as_object().is_some_and(|o| o.keys().all(|k| !NOT_REPEATABLE.contains(&k.as_str())))
}

fn parse_props(p: &Value) -> SheetProps {
    SheetProps {
        sheet_id: p["sheetId"].as_i64().unwrap_or(0),
        title: p["title"].as_str().unwrap_or_default().to_string(),
        row_count: p["gridProperties"]["rowCount"].as_u64().unwrap_or(0) as usize,
        col_count: p["gridProperties"]["columnCount"].as_u64().unwrap_or(0) as usize,
    }
}

fn encode_path(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeatable_requests() {
        assert!(is_repeatable(&json!({ "updateCells": {} })));
        assert!(is_repeatable(&json!({ "copyPaste": {} })));
        assert!(!is_repeatable(&json!({ "insertDimension": {} })));
        assert!(!is_repeatable(&json!({ "addSheet": {} })));
        assert!(!is_repeatable(&json!({ "moveDimension": {} })));
    }

    #[test]
    fn column_letters() {
        assert_eq!(col_letter(0), "A");
        assert_eq!(col_letter(15), "P");
        assert_eq!(col_letter(25), "Z");
        assert_eq!(col_letter(26), "AA");
        assert_eq!(col_letter(35), "AJ");
        assert_eq!(a1("Weekly Schedule", 3, 1), "'Weekly Schedule'!B4");
        assert_eq!(a1_range("Teams and Standings", 0, 0, 1, 16), "'Teams and Standings'!A1:Q2");
    }
}
