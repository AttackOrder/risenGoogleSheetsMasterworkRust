//! Standings with tiebreakers: series wins, then head-to-head among tied teams,
//! then game differential. Ties left after that keep the order they already have
//! on the sheet, so an admin can settle them by reordering rows.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesResult {
    pub winner: String,
    pub loser: String,
    pub winner_games: u32,
    pub loser_games: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TeamStats {
    pub tag: String,
    pub wins: u32,
    pub losses: u32,
    pub games_won: u32,
    pub games_lost: u32,
}

impl TeamStats {
    pub fn game_diff(&self) -> i64 {
        self.games_won as i64 - self.games_lost as i64
    }
}

pub struct Ranking {
    /// Best first.
    pub order: Vec<TeamStats>,
    /// Groups of teams the tiebreakers could not separate (admin decides).
    pub unresolved: Vec<Vec<String>>,
}

pub fn compute_stats(teams: &[String], results: &[SeriesResult]) -> HashMap<String, TeamStats> {
    let mut stats: HashMap<String, TeamStats> = teams
        .iter()
        .map(|t| {
            (
                t.clone(),
                TeamStats {
                    tag: t.clone(),
                    ..Default::default()
                },
            )
        })
        .collect();
    for r in results {
        if let Some(s) = stats.get_mut(&r.winner) {
            s.wins += 1;
            s.games_won += r.winner_games;
            s.games_lost += r.loser_games;
        }
        if let Some(s) = stats.get_mut(&r.loser) {
            s.losses += 1;
            s.games_won += r.loser_games;
            s.games_lost += r.winner_games;
        }
    }
    stats
}

/// Ranks `teams` (given in current sheet order) by their results.
pub fn rank(teams: &[String], results: &[SeriesResult]) -> Ranking {
    let stats = compute_stats(teams, results);
    let mut order: Vec<TeamStats> = teams.iter().map(|t| stats[t].clone()).collect();
    // Stable sort keeps sheet order for anything still tied.
    order.sort_by(|a, b| b.wins.cmp(&a.wins).then(a.losses.cmp(&b.losses)));

    let mut ranked = Vec::with_capacity(order.len());
    let mut unresolved = Vec::new();
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && order[j].wins == order[i].wins && order[j].losses == order[i].losses {
            j += 1;
        }
        let mut cluster = order[i..j].to_vec();
        if cluster.len() > 1 {
            let tags: Vec<String> = cluster.iter().map(|s| s.tag.clone()).collect();
            let h2h = head_to_head(&tags, results);
            cluster.sort_by(|a, b| {
                h2h[&b.tag]
                    .cmp(&h2h[&a.tag])
                    .then(b.game_diff().cmp(&a.game_diff()))
            });
            // Report runs that are still level on every tiebreaker.
            let mut k = 0;
            while k < cluster.len() {
                let mut m = k + 1;
                while m < cluster.len()
                    && h2h[&cluster[m].tag] == h2h[&cluster[k].tag]
                    && cluster[m].game_diff() == cluster[k].game_diff()
                {
                    m += 1;
                }
                if m - k > 1 {
                    unresolved.push(cluster[k..m].iter().map(|s| s.tag.clone()).collect());
                }
                k = m;
            }
        }
        ranked.extend(cluster);
        i = j;
    }
    Ranking {
        order: ranked,
        unresolved,
    }
}

/// Series wins of each team against the others in `tags` only.
fn head_to_head(tags: &[String], results: &[SeriesResult]) -> HashMap<String, u32> {
    let mut wins: HashMap<String, u32> = tags.iter().map(|t| (t.clone(), 0)).collect();
    for r in results {
        if wins.contains_key(&r.winner) && wins.contains_key(&r.loser) {
            *wins.get_mut(&r.winner).expect("present") += 1;
        }
    }
    wins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(w: &str, l: &str, wg: u32, lg: u32) -> SeriesResult {
        SeriesResult {
            winner: w.into(),
            loser: l.into(),
            winner_games: wg,
            loser_games: lg,
        }
    }

    fn tags(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sorts_by_wins_then_head_to_head_then_game_diff() {
        let teams = tags(&["A", "B", "C", "D"]);
        let results = vec![
            res("B", "A", 2, 1), // B beat A head-to-head
            res("A", "C", 2, 0),
            res("B", "D", 2, 1),
            res("A", "D", 2, 0),
            res("C", "B", 2, 0),
            res("D", "C", 2, 1),
        ];
        // A 2-1, B 2-1, C 1-2, D 1-2
        let r = rank(&teams, &results);
        let order: Vec<&str> = r.order.iter().map(|s| s.tag.as_str()).collect();
        // B over A on head-to-head; D over C on head-to-head (D beat C).
        assert_eq!(order, vec!["B", "A", "D", "C"]);
        assert!(r.unresolved.is_empty());
    }

    #[test]
    fn unresolved_ties_keep_sheet_order() {
        let teams = tags(&["X", "Y"]);
        let r = rank(&teams, &[]);
        let order: Vec<&str> = r.order.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(order, vec!["X", "Y"]);
        assert_eq!(r.unresolved, vec![tags(&["X", "Y"])]);
    }
}
