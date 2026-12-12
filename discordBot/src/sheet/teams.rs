//! The "Teams and Standings" tab: groups, team rows, rosters, W/L and the colour legend.
//!
//! Layout (from the Unstoppable template): a header row with `ABRV.`, `W`, `L`,
//! `Manager`, `Top` … `Sub 5`, `op gg`, and a hidden `Manager ID` column; then one
//! block per group starting with a `Division A` row; a black separator row; then the
//! footer with the legend ("Rostered Player", "Growth Clause", "New Player") and the
//! "Playoffs begin" date.
//!
//! Player cells coloured **purple** are waiting for `/vet`; **red** ones failed vetting.

use crate::google::sheets::{grid_range, string_cell, Color, Grid};
use crate::google::GoogleClient;
use anyhow::{bail, Context, Result};
use regex::Regex;
use risen_shared::{opgg, RiotId};
use serde_json::{json, Value};
use std::sync::LazyLock;

pub const TAB: &str = "Teams and Standings";
pub const PLAYER_SLOTS: usize = 10;

static GROUP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\W*(division|group)\s+([A-Za-z0-9]{1,3})\s*$").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Top,
    Jungle,
    Mid,
    Bottom,
    Support,
    /// 1–5
    Sub(u8),
}

impl Slot {
    pub fn index(self) -> usize {
        match self {
            Slot::Top => 0,
            Slot::Jungle => 1,
            Slot::Mid => 2,
            Slot::Bottom => 3,
            Slot::Support => 4,
            Slot::Sub(n) => 4 + n as usize,
        }
    }

    pub fn from_index(i: usize) -> Slot {
        match i {
            0 => Slot::Top,
            1 => Slot::Jungle,
            2 => Slot::Mid,
            3 => Slot::Bottom,
            4 => Slot::Support,
            n => Slot::Sub((n - 4) as u8),
        }
    }

    pub fn label(self) -> String {
        match self {
            Slot::Top => "Top".into(),
            Slot::Jungle => "Jungle".into(),
            Slot::Mid => "Mid".into(),
            Slot::Bottom => "Bottom".into(),
            Slot::Support => "Support".into(),
            Slot::Sub(n) => format!("Sub {n}"),
        }
    }

    pub fn is_starter(self) -> bool {
        !matches!(self, Slot::Sub(_))
    }
}

#[derive(Debug, Clone, Default)]
pub struct PlayerCell {
    pub text: String,
    pub accounts: Vec<RiotId>,
    pub bg: Option<Color>,
}

impl PlayerCell {
    /// Waiting for `/vet`.
    pub fn is_pending(&self) -> bool {
        !self.text.is_empty() && self.bg.is_some_and(Color::is_purple)
    }

    /// Failed vetting.
    pub fn is_failed(&self) -> bool {
        !self.text.is_empty() && self.bg.is_some_and(Color::is_red)
    }

    /// Whether `/vet` checks this name: purple ones, and with its `failed` option red ones too.
    pub fn to_vet(&self, failed: bool) -> bool {
        self.is_pending() || (failed && self.is_failed())
    }
}

#[derive(Debug, Clone)]
pub struct TeamRow {
    pub row: usize,
    pub group: String,
    pub name: String,
    pub tag: String,
    pub manager: String,
    pub manager_id: Option<u64>,
    /// The W and L cells, if they hold numbers.
    pub wins: Option<u32>,
    pub losses: Option<u32>,
    pub players: Vec<PlayerCell>,
}

#[derive(Debug, Clone)]
pub struct Group {
    /// "A", "B", …
    pub letter: String,
    pub header_row: usize,
    /// Rows that hold (or can hold) a team, in order.
    pub slot_rows: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Cols {
    pub name: usize,
    pub tag: usize,
    pub wins: usize,
    pub losses: usize,
    pub manager: usize,
    pub players: [usize; PLAYER_SLOTS],
    pub opgg: Option<usize>,
    pub manager_id: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
pub struct Legend {
    pub rostered: Color,
    pub growth: Color,
    pub new_player: Color,
    /// Purple: added, not vetted yet.
    pub pending: Color,
    /// Red: failed vetting.
    pub failed: Color,
}

#[derive(Debug, Clone)]
pub struct TeamsTab {
    pub sheet_id: i64,
    pub header_row: usize,
    pub cols: Cols,
    pub groups: Vec<Group>,
    pub teams: Vec<TeamRow>,
    /// First row after the team area (the black separator or footer).
    pub region_end: usize,
    /// "Division" or "Group", as written on the sheet.
    pub group_word: String,
    pub legend: Legend,
    /// Cell that holds the playoffs start date.
    pub playoffs_begin: Option<(usize, usize)>,
    pub col_count: usize,
}

fn norm(s: &str) -> String {
    s.trim().trim_end_matches('.').trim().to_lowercase()
}

impl TeamsTab {
    pub async fn load(client: &GoogleClient, spreadsheet_id: &str, region: &str) -> Result<Self> {
        let grid = client.sheet_grid(spreadsheet_id, TAB, "A1:Z500").await?;
        Self::parse(&grid, region)
    }

    pub fn parse(grid: &Grid, region: &str) -> Result<Self> {
        let header_row = (0..grid.row_len())
            .find(|&r| grid.rows[r].iter().any(|c| norm(&c.text) == "top"))
            .context("the Teams tab has no header row (no `Top` column)")?;
        let header = &grid.rows[header_row];
        let find = |names: &[&str]| header.iter().position(|c| names.contains(&norm(&c.text).as_str()));
        let need = |names: &[&str]| find(names).with_context(|| format!("the Teams tab has no `{}` column", names[0]));
        let mut players = [0usize; PLAYER_SLOTS];
        players[0] = need(&["top"])?;
        players[1] = need(&["jungle", "jg"])?;
        players[2] = need(&["mid"])?;
        players[3] = need(&["adc", "bot", "bottom"])?;
        players[4] = need(&["support", "supp", "sup"])?;
        for n in 1..=5 {
            let label = format!("sub {n}");
            let alt = format!("sub{n}");
            players[4 + n] = need(&[label.as_str(), alt.as_str()])?;
        }
        let cols = Cols {
            name: 0,
            tag: need(&["abrv", "abbr", "tag"])?,
            wins: need(&["w", "wins"])?,
            losses: need(&["l", "losses"])?,
            manager: need(&["manager", "captain"])?,
            players,
            opgg: find(&["op gg", "opgg", "op.gg"]),
            manager_id: find(&["manager id", "captain id"]),
        };

        let mut groups: Vec<Group> = Vec::new();
        let mut teams = Vec::new();
        let mut group_word = "Division".to_string();
        let mut region_end = grid.row_len();
        for r in header_row + 1..grid.row_len() {
            let first = grid.text(r, 0);
            if first.eq_ignore_ascii_case("discord:") || (first.is_empty() && grid.cell(r, 0).is_black()) {
                region_end = r;
                break;
            }
            if let Some(c) = GROUP_RE.captures(first) {
                group_word = capitalize(&c[1]);
                groups.push(Group {
                    letter: c[2].to_uppercase(),
                    header_row: r,
                    slot_rows: Vec::new(),
                });
                continue;
            }
            let Some(group) = groups.last_mut() else { continue };
            group.slot_rows.push(r);
            let name = grid.text(r, cols.name).to_string();
            if name.is_empty() {
                continue;
            }
            let players = cols
                .players
                .iter()
                .map(|&c| {
                    let cell = grid.cell(r, c);
                    let text = cell.text.trim().to_string();
                    let accounts = cell
                        .link
                        .as_deref()
                        .filter(|l| l.contains("op.gg") && l.contains("multi"))
                        .and_then(|l| opgg::parse_player_input(l, region).ok())
                        .or_else(|| RiotId::parse(&text).map(|id| vec![id]))
                        .unwrap_or_default();
                    PlayerCell { text, accounts, bg: cell.bg }
                })
                .collect();
            teams.push(TeamRow {
                row: r,
                group: group.letter.clone(),
                name,
                tag: grid.text(r, cols.tag).to_string(),
                manager: grid.text(r, cols.manager).to_string(),
                manager_id: cols.manager_id.and_then(|c| grid.text(r, c).parse().ok()),
                wins: grid.text(r, cols.wins).parse().ok(),
                losses: grid.text(r, cols.losses).parse().ok(),
                players,
            });
        }

        let legend_color = |label: &str, fallback: Color| {
            grid.find(label).and_then(|(r, c)| grid.cell(r, c).bg).unwrap_or(fallback)
        };
        let legend = Legend {
            rostered: legend_color("Rostered Player", Color::rgb(0xc9, 0xda, 0xf8)),
            growth: legend_color("Growth Clause", Color::rgb(0xb6, 0xd7, 0xa8)),
            new_player: legend_color("New Player", Color::rgb(0xff, 0xe5, 0x99)),
            pending: legend_color("Pending Vetting", Color::rgb(0xb4, 0xa7, 0xd6)),
            failed: legend_color("Failed Vetting", Color::rgb(0xe0, 0x66, 0x66)),
        };
        let playoffs_begin = grid.find("Playoffs begin").map(|(r, c)| (r + 1, c));

        Ok(Self {
            sheet_id: grid.props.sheet_id,
            header_row,
            cols,
            groups,
            teams,
            region_end,
            group_word,
            legend,
            playoffs_begin,
            col_count: grid.props.col_count,
        })
    }

    pub fn find_tag(&self, tag: &str) -> Option<&TeamRow> {
        self.teams.iter().find(|t| t.tag.eq_ignore_ascii_case(tag))
    }

    /// The teams a command's optional `team` option means: that one (any case), or all of them.
    pub fn chosen(&self, tag: Option<&str>) -> Result<Vec<&TeamRow>> {
        match tag.map(str::trim) {
            Some(tag) => Ok(vec![self.find_tag(tag).with_context(|| format!("no team with tag `{tag}` in this tournament"))?]),
            None => Ok(self.teams.iter().collect()),
        }
    }

    /// `tag` spelled as on this tab, if it's here. Tags typed by hand elsewhere may differ in case.
    pub fn spelled(&self, tag: &str) -> String {
        self.find_tag(tag).map_or_else(|| tag.to_string(), |t| t.tag.clone())
    }

    pub fn find_name(&self, name: &str) -> Option<&TeamRow> {
        self.teams.iter().find(|t| t.name.trim().eq_ignore_ascii_case(name.trim()))
    }

    /// Which team and slot already holds this account, if any.
    pub fn who_has(&self, account: &RiotId) -> Option<(&TeamRow, Slot)> {
        let key = account.key();
        self.teams.iter().find_map(|t| {
            t.players
                .iter()
                .position(|p| p.accounts.iter().any(|a| a.key() == key))
                .map(|i| (t, Slot::from_index(i)))
        })
    }

    pub fn teams_in_group(&self, letter: &str) -> Vec<&TeamRow> {
        self.teams.iter().filter(|t| t.group == letter).collect()
    }

    /// Groups that have at least one team, in sheet order.
    pub fn active_groups(&self) -> Vec<&Group> {
        self.groups
            .iter()
            .filter(|g| self.teams.iter().any(|t| t.group == g.letter))
            .collect()
    }

    /// Makes sure `letter` has an empty team row, adding the group or a row if needed.
    /// Returns true when the sheet changed (reload before writing).
    pub async fn ensure_free_row(&self, client: &GoogleClient, spreadsheet_id: &str, letter: &str) -> Result<bool> {
        match self.free_row_requests(letter)? {
            Some(requests) => {
                client.batch_update(spreadsheet_id, requests).await?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// The requests [`Self::ensure_free_row`] sends, or `None` if the group has a free row.
    fn free_row_requests(&self, letter: &str) -> Result<Option<Vec<Value>>> {
        let mut requests = Vec::new();
        match self.groups.iter().find(|g| g.letter == letter) {
            Some(g) => {
                let free = g.slot_rows.iter().any(|r| !self.teams.iter().any(|t| t.row == *r));
                if free {
                    return Ok(None);
                }
                let after = g.slot_rows.last().copied().unwrap_or(g.header_row) + 1;
                requests.push(insert_rows(self.sheet_id, after, 1));
                // Inserted rows don't inherit borders (the thick column dividers), so copy the
                // group's first team row's formatting; the new team's cells are written after.
                if let Some(&first) = g.slot_rows.first() {
                    requests.push(copy_paste(self.sheet_id, first, after, "PASTE_FORMAT"));
                }
            }
            None => {
                let Some(first) = self.groups.first() else {
                    bail!("the Teams tab has no `Division A` row to copy");
                };
                let template_team_row = first.slot_rows.first().copied().context("Division A has no team rows")?;
                let at = self.region_end;
                requests.push(insert_rows(self.sheet_id, at, 2));
                // After the insert, rows at or below `at` moved down by 2.
                let shift = |r: usize| if r >= at { r + 2 } else { r };
                requests.push(copy_paste(self.sheet_id, shift(first.header_row), at, "PASTE_NORMAL"));
                requests.push(copy_paste(self.sheet_id, shift(template_team_row), at + 1, "PASTE_FORMAT"));
                requests.push(json!({ "updateCells": {
                    "range": grid_range(self.sheet_id, at, at + 1, 0, 1),
                    "rows": [{ "values": [string_cell(&format!("{} {letter}", self.group_word))] }],
                    "fields": "userEnteredValue"
                }}));
            }
        }
        Ok(Some(requests))
    }

    /// The first empty team row of a group.
    pub fn free_row(&self, letter: &str) -> Option<usize> {
        let g = self.groups.iter().find(|g| g.letter == letter)?;
        g.slot_rows.iter().copied().find(|r| !self.teams.iter().any(|t| t.row == *r))
    }

    /// Request that writes one player cell: text, op.gg link (for alts) and colour. The cell's
    /// note (a vetting result about whoever was there before) is cleared.
    pub fn player_cell_request(&self, row: usize, slot: Slot, accounts: &[RiotId], color: Color, region: &str) -> Value {
        let col = self.cols.players[slot.index()];
        let text = accounts.first().map(|a| a.to_string()).unwrap_or_default();
        let mut format = json!({ "backgroundColor": color.to_json() });
        if accounts.len() > 1 {
            format["textFormat"] = json!({ "link": { "uri": opgg::multisearch_url(accounts, region) } });
        }
        json!({ "updateCells": {
            "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
            "rows": [{ "values": [{ "userEnteredValue": { "stringValue": text }, "userEnteredFormat": format, "note": "" }] }],
            "fields": "userEnteredValue,userEnteredFormat.backgroundColor,userEnteredFormat.textFormat.link,note"
        }})
    }

    /// Request that only recolours one player cell.
    pub fn player_color_request(&self, row: usize, slot: Slot, color: Color) -> Value {
        let col = self.cols.players[slot.index()];
        json!({ "repeatCell": {
            "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
            "cell": { "userEnteredFormat": { "backgroundColor": color.to_json() } },
            "fields": "userEnteredFormat.backgroundColor"
        }})
    }

    /// Request that recolours one player cell and sets its note (empty clears it).
    pub fn player_vetted_request(&self, row: usize, slot: Slot, color: Color, note: &str) -> Value {
        let col = self.cols.players[slot.index()];
        json!({ "repeatCell": {
            "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
            "cell": { "note": note, "userEnteredFormat": { "backgroundColor": color.to_json() } },
            "fields": "note,userEnteredFormat.backgroundColor"
        }})
    }

    /// Request that rewrites the team's "op gg" multi-search link from its starters.
    pub fn opgg_request(&self, row: usize, starters: &[RiotId], region: &str) -> Option<Value> {
        let col = self.cols.opgg?;
        let (text, format) = if starters.is_empty() {
            (String::new(), json!({}))
        } else {
            let url = opgg::multisearch_url(starters, region);
            (url.clone(), json!({ "textFormat": { "link": { "uri": url } } }))
        };
        Some(json!({ "updateCells": {
            "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
            "rows": [{ "values": [{ "userEnteredValue": { "stringValue": text }, "userEnteredFormat": format }] }],
            "fields": "userEnteredValue,userEnteredFormat.textFormat.link"
        }}))
    }

    /// Requests that make `name` (Discord username) and `id` (Discord user ID) the team's
    /// manager, who is also its captain. Needs the hidden "Manager ID" column.
    pub fn manager_requests(&self, row: usize, name: &str, id: u64) -> Result<Vec<Value>> {
        let id_col = self
            .cols
            .manager_id
            .context("the Teams tab has no \"Manager ID\" column, so captains can't be recognised")?;
        let text_cell = |col: usize, text: &str| {
            json!({ "updateCells": {
                "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
                "rows": [{ "values": [{ "userEnteredValue": { "stringValue": text } }] }],
                "fields": "userEnteredValue"
            }})
        };
        Ok(vec![text_cell(self.cols.manager, name), text_cell(id_col, &id.to_string())])
    }

    /// Requests that write a whole new team row.
    pub fn new_team_requests(&self, row: usize, team: &NewTeam, region: &str) -> Vec<Value> {
        let text_cell = |col: usize, value: Value| {
            json!({ "updateCells": {
                "range": grid_range(self.sheet_id, row, row + 1, col, col + 1),
                "rows": [{ "values": [{ "userEnteredValue": value }] }],
                "fields": "userEnteredValue"
            }})
        };
        let last_col = self.cols.players.iter().copied().chain(self.cols.opgg).chain(self.cols.manager_id).max().unwrap_or(0);
        let mut requests = vec![
            // The row may still be crossed out from the team that had it before.
            json!({ "repeatCell": {
                "range": grid_range(self.sheet_id, row, row + 1, 0, last_col + 1),
                "cell": {},
                "fields": "userEnteredFormat.textFormat.strikethrough"
            }}),
            text_cell(self.cols.name, json!({ "stringValue": team.name })),
            text_cell(self.cols.tag, json!({ "stringValue": team.tag })),
            text_cell(self.cols.wins, json!({ "numberValue": 0 })),
            text_cell(self.cols.losses, json!({ "numberValue": 0 })),
            text_cell(self.cols.manager, json!({ "stringValue": team.manager })),
        ];
        if let Some(c) = self.cols.manager_id {
            requests.push(text_cell(c, json!({ "stringValue": team.manager_id.to_string() })));
        }
        for i in 0..PLAYER_SLOTS {
            let accounts = team.players.get(i).cloned().unwrap_or_default();
            // Players start purple until /vet; empty slots get the normal colour.
            let color = if accounts.is_empty() { self.legend.rostered } else { self.legend.pending };
            requests.push(self.player_cell_request(row, Slot::from_index(i), &accounts, color, region));
        }
        let starters: Vec<RiotId> = team.players.iter().take(5).filter_map(|a| a.first().cloned()).collect();
        requests.extend(self.opgg_request(row, &starters, region));
        requests
    }

    /// Writes W/L for every team, then reorders each group's rows by `order`
    /// (team tags best first). Rows move with all their formatting and links.
    pub fn standings_requests(&self, wl: &[(String, u32, u32)], orders: &[(String, Vec<String>)]) -> Vec<Value> {
        let mut requests = Vec::new();
        for (tag, w, l) in wl {
            if let Some(t) = self.find_tag(tag) {
                for (col, v) in [(self.cols.wins, *w), (self.cols.losses, *l)] {
                    requests.push(json!({ "updateCells": {
                        "range": grid_range(self.sheet_id, t.row, t.row + 1, col, col + 1),
                        "rows": [{ "values": [{ "userEnteredValue": { "numberValue": v } }] }],
                        "fields": "userEnteredValue"
                    }}));
                }
            }
        }
        for (letter, order) in orders {
            let Some(g) = self.groups.iter().find(|g| &g.letter == letter) else { continue };
            let Some(&start) = g.slot_rows.first() else { continue };
            // Current content of each slot row (None = empty row).
            let mut current: Vec<Option<String>> = g
                .slot_rows
                .iter()
                .map(|r| self.teams.iter().find(|t| t.row == *r).map(|t| t.tag.clone()))
                .collect();
            for (i, tag) in order.iter().enumerate() {
                let Some(p) = current.iter().position(|c| c.as_deref() == Some(tag.as_str())) else { continue };
                if p == i {
                    continue;
                }
                requests.push(json!({ "moveDimension": {
                    "source": { "sheetId": self.sheet_id, "dimension": "ROWS",
                                "startIndex": start + p, "endIndex": start + p + 1 },
                    "destinationIndex": start + i
                }}));
                let item = current.remove(p);
                current.insert(i, item);
            }
        }
        requests
    }

    /// Requests that delete empty team rows (bottom-up so indices stay valid).
    pub fn delete_empty_rows_requests(&self) -> Vec<Value> {
        let mut empty: Vec<usize> = self
            .groups
            .iter()
            .filter(|g| self.teams.iter().any(|t| t.group == g.letter))
            .flat_map(|g| g.slot_rows.iter().copied())
            .filter(|r| !self.teams.iter().any(|t| t.row == *r))
            .collect();
        empty.sort_unstable_by(|a, b| b.cmp(a));
        empty
            .into_iter()
            .map(|r| {
                json!({ "deleteDimension": { "range": {
                    "sheetId": self.sheet_id, "dimension": "ROWS", "startIndex": r, "endIndex": r + 1
                }}})
            })
            .collect()
    }
}

/// A team to add: `players` holds each slot's accounts for Top…Sub 5.
pub struct NewTeam {
    pub name: String,
    pub tag: String,
    pub manager: String,
    pub manager_id: u64,
    pub players: Vec<Vec<RiotId>>,
}

fn capitalize(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub fn insert_rows(sheet_id: i64, at: usize, count: usize) -> Value {
    json!({ "insertDimension": {
        "range": { "sheetId": sheet_id, "dimension": "ROWS", "startIndex": at, "endIndex": at + count },
        "inheritFromBefore": at > 0
    }})
}

fn copy_paste(sheet_id: i64, from_row: usize, to_row: usize, paste_type: &str) -> Value {
    json!({ "copyPaste": {
        "source": { "sheetId": sheet_id, "startRowIndex": from_row, "endRowIndex": from_row + 1 },
        "destination": { "sheetId": sheet_id, "startRowIndex": to_row, "endRowIndex": to_row + 1 },
        "pasteType": paste_type
    }})
}

/// Teams tabs laid out like the template, for tests elsewhere in the crate.
#[cfg(test)]
pub mod sample {
    use crate::google::sheets::{CellView, Color, Grid, SheetProps};

    fn cell(text: &str) -> CellView {
        CellView { text: text.into(), ..Default::default() }
    }

    /// One block per group (`letter`, teams as `(tag, manager id)`), each followed by one empty
    /// team row, then the black separator and the legend.
    pub fn teams_grid(groups: &[(&str, Vec<(String, u64)>)]) -> Grid {
        let header = [
            "", "ABRV.", "W", "L", "Manager", "Top", "Jungle", "Mid", "ADC", "Support", "Sub 1", "Sub 2", "Sub 3",
            "Sub 4", "Sub 5", "op gg", "Manager ID",
        ];
        let mut rows: Vec<Vec<CellView>> = vec![header.iter().map(|h| cell(h)).collect(), vec![]];
        for (letter, teams) in groups {
            rows.push(vec![cell(&format!("Division {letter}"))]);
            for (tag, manager) in teams {
                let mut row = vec![cell(&format!("Team {tag}")), cell(tag), cell("0"), cell("0"), cell("mgr")];
                for role in ["top", "jg", "mid", "bot", "sup"] {
                    row.push(cell(&format!("{tag}{role}#NA1")));
                }
                for _ in 0..6 {
                    row.push(cell(""));
                }
                row.push(cell(&manager.to_string()));
                rows.push(row);
            }
            rows.push(vec![cell("")]);
        }
        let mut black = cell("");
        black.bg = Some(Color::rgb(0, 0, 0));
        rows.push(vec![black]);
        rows.push(vec![cell("Discord:"), cell(""), cell(""), cell(""), cell(""), cell("Playoffs begin")]);
        rows.push(vec![cell(""); 6]);
        let row_count = rows.len();
        Grid { props: SheetProps { sheet_id: 7, row_count, col_count: 17 }, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::google::sheets::{CellView, SheetProps};

    fn cell(text: &str) -> CellView {
        CellView { text: text.into(), ..Default::default() }
    }

    fn grid() -> Grid {
        let header = [
            "", "ABRV.", "W ", "L ", "Manager ", "Top ", "Jungle ", "Mid ", "ADC ", "Support ", "Sub 1 ", "Sub 2 ",
            "Sub 3 ", "Sub 4 ", "Sub 5 ", "op gg ", "Manager ID",
        ];
        let mut team = vec![cell("SynGG Guo Next"), cell("GGS"), cell("7"), cell("0"), cell("guo1")];
        let mut multi = cell("SCK#goat");
        multi.link = Some("https://op.gg/lol/multisearch/na?summoners=SCK%23goat%2CSCK%23alt".into());
        team.push(multi);
        team.push(cell("guo#1303"));
        for _ in 0..8 {
            team.push(cell(""));
        }
        team.push(cell(""));
        team.push(cell("123456789012345678"));
        let mut black = cell("");
        black.bg = Some(Color::rgb(0, 0, 0));
        let mut legend = vec![cell("Discord:"), cell(""), cell(""), cell(""), cell(""), cell("Playoffs begin")];
        let mut rostered = cell("Rostered Player");
        rostered.bg = Some(Color::rgb(1, 2, 3));
        legend.push(rostered);
        Grid {
            props: SheetProps { sheet_id: 7, row_count: 20, col_count: 17 },
            rows: vec![
                header.iter().map(|h| cell(h)).collect(),
                vec![],
                vec![cell("Division A")],
                team,
                vec![cell("")],
                vec![black],
                vec![],
                legend,
                vec![cell(""), cell(""), cell(""), cell(""), cell(""), cell("11/7/2026")],
            ],
        }
    }

    #[test]
    fn parses_template_layout() {
        let tab = TeamsTab::parse(&grid(), "na").unwrap();
        assert_eq!(tab.header_row, 0);
        assert_eq!(tab.cols.tag, 1);
        assert_eq!((tab.cols.wins, tab.cols.losses), (2, 3));
        assert_eq!(tab.cols.players[3], 8);
        assert_eq!(tab.cols.manager_id, Some(16));
        assert_eq!(tab.groups.len(), 1);
        assert_eq!(tab.groups[0].letter, "A");
        assert_eq!(tab.groups[0].slot_rows, vec![3, 4]);
        assert_eq!(tab.region_end, 5);
        assert_eq!(tab.free_row("A"), Some(4));
        let t = &tab.teams[0];
        assert_eq!(t.tag, "GGS");
        assert_eq!(t.manager_id, Some(123456789012345678));
        assert_eq!(t.players[0].accounts.len(), 2);
        assert_eq!(t.players[1].accounts[0].to_string(), "guo#1303");
        assert_eq!(tab.legend.rostered, Color::rgb(1, 2, 3));
        assert!(tab.legend.pending.is_purple() && tab.legend.failed.is_red());
        assert_eq!(tab.playoffs_begin, Some((8, 5)));
        let alt = RiotId::parse("sck#ALT").unwrap();
        assert_eq!(tab.who_has(&alt).map(|(t, s)| (t.tag.as_str(), s)), Some(("GGS", Slot::Top)));
    }

    #[test]
    fn vet_picks_red_names_only_when_asked() {
        let colors = TeamsTab::parse(&grid(), "na").unwrap().legend;
        let name = |text: &str, bg: Color| PlayerCell { text: text.into(), accounts: vec![], bg: Some(bg) };
        let purple = name("P#NA1", colors.pending);
        let red = name("R#NA1", colors.failed);
        let passed = name("Y#NA1", colors.rostered);
        assert!(purple.to_vet(false) && purple.to_vet(true));
        assert!(!red.to_vet(false) && red.to_vet(true));
        assert!(!passed.to_vet(true));
        assert!(!name("", colors.failed).to_vet(true), "empty cells are never vetted");
    }

    #[test]
    fn hand_typed_tags_match_in_any_case() {
        let tab = TeamsTab::parse(&sample::teams_grid(&[("A", vec![("ggs".into(), 1), ("TF".into(), 2)])]), "na").unwrap();
        let tags = |t| tab.chosen(t).map(|v| v.iter().map(|t| t.tag.clone()).collect::<Vec<_>>());
        assert_eq!(tags(Some(" GGS ")).unwrap(), ["ggs"]);
        assert_eq!(tags(Some("tf")).unwrap(), ["TF"]);
        assert_eq!(tags(None).unwrap(), ["ggs", "TF"]);
        assert!(tags(Some("NOPE")).unwrap_err().to_string().starts_with("no team with tag `NOPE`"));
        assert_eq!([tab.spelled("GGS"), tab.spelled("gone")], ["ggs", "gone"]);
    }

    #[test]
    fn a_new_team_is_not_crossed_out() {
        let tab = TeamsTab::parse(&grid(), "na").unwrap();
        let team = NewTeam { name: "New".into(), tag: "NEW".into(), manager: "cap".into(), manager_id: 1, players: vec![] };
        let reqs = tab.new_team_requests(4, &team, "na");
        let clear = &reqs[0]["repeatCell"];
        assert_eq!(clear["fields"], "userEnteredFormat.textFormat.strikethrough");
        assert_eq!(clear["range"], grid_range(7, 4, 5, 0, 17), "the whole row, hidden Manager ID included");
    }

    #[test]
    fn changing_the_captain_writes_name_and_id() {
        let tab = TeamsTab::parse(&grid(), "na").unwrap();
        let reqs = tab.manager_requests(3, "newcap", 987654321098765432).unwrap();
        let cell = |r: &Value| {
            let u = &r["updateCells"];
            (u["range"]["startColumnIndex"].as_u64().unwrap(), u["rows"][0]["values"][0]["userEnteredValue"]["stringValue"].clone())
        };
        assert_eq!(cell(&reqs[0]), (4, json!("newcap")));
        // The ID is text, so Sheets doesn't round an 18-digit number.
        assert_eq!(cell(&reqs[1]), (16, json!("987654321098765432")));
        assert!(reqs.iter().all(|r| r["updateCells"]["range"]["startRowIndex"] == 3));

        let mut no_id = tab.clone();
        no_id.cols.manager_id = None;
        assert!(no_id.manager_requests(3, "x", 1).is_err());
    }

    #[test]
    fn writing_a_player_clears_the_old_note() {
        let tab = TeamsTab::parse(&grid(), "na").unwrap();
        let id = RiotId::parse("New#NA1").unwrap();
        let req = tab.player_cell_request(3, Slot::Mid, &[id], tab.legend.new_player, "na");
        let u = &req["updateCells"];
        assert_eq!(u["rows"][0]["values"][0]["note"], "");
        assert!(u["fields"].as_str().unwrap().split(',').any(|f| f == "note"));
    }

    #[test]
    fn added_rows_copy_the_row_format() {
        let mut tab = TeamsTab::parse(&grid(), "na").unwrap();
        assert!(tab.free_row_requests("A").unwrap().is_none(), "row 5 is still free");
        let mut second = tab.teams[0].clone();
        second.row = 4;
        tab.teams.push(second);
        let reqs = tab.free_row_requests("A").unwrap().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0]["insertDimension"]["range"]["startIndex"], 5);
        let copy = &reqs[1]["copyPaste"];
        assert_eq!(copy["source"]["startRowIndex"], 3, "the group's first team row");
        assert_eq!(copy["destination"]["startRowIndex"], 5);
        assert_eq!(copy["pasteType"], "PASTE_FORMAT");
    }

    #[test]
    fn vetting_colours() {
        let purple = [(0xb4, 0xa7, 0xd6), (0x99, 0x00, 0xff), (0xd9, 0xd2, 0xe9), (0x8e, 0x7c, 0xc3)];
        for (r, g, b) in purple {
            assert!(Color::rgb(r, g, b).is_purple(), "{r:x}{g:x}{b:x}");
        }
        let red = [(0xe0, 0x66, 0x66), (0xff, 0x00, 0x00), (0xea, 0x99, 0x99), (0xcc, 0x00, 0x00)];
        for (r, g, b) in red {
            assert!(Color::rgb(r, g, b).is_red(), "{r:x}{g:x}{b:x}");
        }
        // The legend colours (Rostered, Growth Clause, New Player), white and black are neither.
        for (r, g, b) in [(0xc9, 0xda, 0xf8), (0xb6, 0xd7, 0xa8), (0xff, 0xe5, 0x99), (0xff, 0xff, 0xff), (0, 0, 0)] {
            let c = Color::rgb(r, g, b);
            assert!(!c.is_purple() && !c.is_red(), "{r:x}{g:x}{b:x}");
        }
    }

    #[test]
    fn reorder_moves_rows() {
        let mut tab = TeamsTab::parse(&grid(), "na").unwrap();
        let mut second = tab.teams[0].clone();
        second.row = 4;
        second.tag = "CBT".into();
        tab.teams.push(second);
        let reqs = tab.standings_requests(&[], &[("A".into(), vec!["CBT".into(), "GGS".into()])]);
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0]["moveDimension"]["source"]["startIndex"], 4);
        assert_eq!(reqs[0]["moveDimension"]["destinationIndex"], 3);
    }
}

