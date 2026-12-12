//! Round-robin and Swiss pairings, and blue-side balancing.
//! A pairing `(left, right)` means `left` is on blue side for game 1.

use std::collections::{HashMap, HashSet};

pub type Pair = (String, String);

/// Every team plays every other team once (circle method). With an odd number of
/// teams, one team sits out each round. Sides are not balanced yet.
pub fn round_robin(teams: &[String]) -> Vec<Vec<Pair>> {
    if teams.len() < 2 {
        return Vec::new();
    }
    let mut list: Vec<Option<String>> = teams.iter().cloned().map(Some).collect();
    if list.len() % 2 == 1 {
        list.push(None);
    }
    let n = list.len();
    let mut rounds = Vec::with_capacity(n - 1);
    for _ in 0..n - 1 {
        let mut round = Vec::with_capacity(n / 2);
        for i in 0..n / 2 {
            if let (Some(a), Some(b)) = (&list[i], &list[n - 1 - i]) {
                round.push((a.clone(), b.clone()));
            }
        }
        rounds.push(round);
        // Keep the first team fixed, rotate the rest one place.
        let last = list.pop().expect("non-empty");
        list.insert(1, last);
    }
    rounds
}

/// Rounds of Swiss needed so the field separates cleanly: ceil(log2(teams)).
pub fn default_swiss_rounds(teams: usize) -> usize {
    if teams < 2 {
        return 0;
    }
    (usize::BITS - (teams - 1).leading_zeros()) as usize
}

/// Swiss round 1: top half against bottom half, in seeding order.
pub fn swiss_first_round(seeded: &[String]) -> (Vec<Pair>, Option<String>) {
    let mut teams = seeded.to_vec();
    let bye = if teams.len() % 2 == 1 { teams.pop() } else { None };
    let half = teams.len() / 2;
    let pairs = (0..half).map(|i| (teams[i].clone(), teams[i + half].clone())).collect();
    (pairs, bye)
}

fn key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Swiss pairing for a later round. `ranked` is best first. Avoids rematches when
/// possible; with an odd count the lowest-ranked team without a bye sits out.
pub fn swiss_pairings(
    ranked: &[String],
    played: &[Pair],
    had_bye: &HashSet<String>,
) -> (Vec<Pair>, Option<String>) {
    let played: HashSet<(String, String)> = played.iter().map(|(a, b)| key(a, b)).collect();
    let mut teams = ranked.to_vec();
    let bye = if teams.len() % 2 == 1 {
        let idx = teams.iter().rposition(|t| !had_bye.contains(t)).unwrap_or(teams.len() - 1);
        Some(teams.remove(idx))
    } else {
        None
    };

    fn solve(rest: &[String], played: &HashSet<(String, String)>, out: &mut Vec<Pair>) -> bool {
        let Some((first, others)) = rest.split_first() else { return true };
        for (i, opp) in others.iter().enumerate() {
            if played.contains(&key(first, opp)) {
                continue;
            }
            let mut remaining = others.to_vec();
            remaining.remove(i);
            out.push((first.clone(), opp.clone()));
            if solve(&remaining, played, out) {
                return true;
            }
            out.pop();
        }
        false
    }

    let mut pairs = Vec::new();
    if !solve(&teams, &played, &mut pairs) {
        // Everyone has played everyone nearby: fall back to adjacent pairing.
        pairs = teams.chunks(2).map(|c| (c[0].clone(), c[1].clone())).collect();
    }
    (pairs, bye)
}

/// Orients a full round robin so every team's blue-side and red-side counts differ by
/// at most one. Orients the edges along an Euler circuit of the pairing graph; with an
/// even number of teams, temporary extra edges first make every degree even.
pub fn balance_round_robin(teams: &[String], rounds: &mut [Vec<Pair>]) {
    let index: HashMap<&str, usize> = teams.iter().enumerate().map(|(i, t)| (t.as_str(), i)).collect();
    let mut edges: Vec<(usize, usize)> = rounds
        .iter()
        .flatten()
        .map(|(a, b)| (index[a.as_str()], index[b.as_str()]))
        .collect();
    let real = edges.len();
    let mut degree = vec![0usize; teams.len()];
    for &(a, b) in &edges {
        degree[a] += 1;
        degree[b] += 1;
    }
    let odd: Vec<usize> = (0..teams.len()).filter(|&v| degree[v] % 2 == 1).collect();
    for pair in odd.chunks(2) {
        if let [a, b] = pair {
            edges.push((*a, *b));
        }
    }

    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); teams.len()];
    for (e, &(a, b)) in edges.iter().enumerate() {
        adjacency[a].push(e);
        adjacency[b].push(e);
    }
    let mut used = vec![false; edges.len()];
    let mut oriented: Vec<Option<(usize, usize)>> = vec![None; edges.len()];
    let mut next = vec![0usize; teams.len()];
    for start in 0..teams.len() {
        // Hierholzer: walk unused edges, orienting each in the direction travelled.
        let mut stack = vec![start];
        while let Some(&v) = stack.last() {
            while next[v] < adjacency[v].len() && used[adjacency[v][next[v]]] {
                next[v] += 1;
            }
            if next[v] == adjacency[v].len() {
                stack.pop();
                continue;
            }
            let e = adjacency[v][next[v]];
            used[e] = true;
            let (a, b) = edges[e];
            let to = if a == v { b } else { a };
            oriented[e] = Some((v, to));
            stack.push(to);
        }
    }

    let mut e = 0;
    for round in rounds.iter_mut() {
        for pair in round.iter_mut() {
            if let Some((from, to)) = oriented[e] {
                *pair = (teams[from].clone(), teams[to].clone());
            }
            e += 1;
        }
    }
    debug_assert_eq!(e, real);
}

/// Puts the team that has had blue side less often on the left of each pairing.
/// `blue_counts` carries over between rounds and is updated in place.
pub fn balance_sides(round: &mut [Pair], blue_counts: &mut HashMap<String, i32>, round_index: usize) {
    for (left, right) in round.iter_mut() {
        let l = *blue_counts.get(left.as_str()).unwrap_or(&0);
        let r = *blue_counts.get(right.as_str()).unwrap_or(&0);
        let swap = r < l || (r == l && round_index % 2 == 1);
        if swap {
            std::mem::swap(left, right);
        }
        *blue_counts.entry(left.clone()).or_default() += 1;
        blue_counts.entry(right.clone()).or_default();
    }
}

/// Pairs Swiss week `week` (0-based) for one group. `ranked` is the group's teams, best first;
/// `earlier` holds every pairing of weeks `0..week` (other groups' are ignored). Avoids
/// rematches, gives the bye to the lowest-ranked team without one, and balances sides.
pub fn next_swiss_round(ranked: &[String], earlier: &[Vec<Pair>], week: usize) -> Vec<Pair> {
    let members: HashSet<&str> = ranked.iter().map(String::as_str).collect();
    let mut played = Vec::new();
    let mut blue: HashMap<String, i32> = HashMap::new();
    let mut had_bye = HashSet::new();
    for pairs in earlier.iter().take(week) {
        let mut seen = HashSet::new();
        for (left, right) in pairs.iter().filter(|(l, _)| members.contains(l.as_str())) {
            played.push((left.clone(), right.clone()));
            *blue.entry(left.clone()).or_default() += 1;
            seen.insert(left.clone());
            seen.insert(right.clone());
        }
        had_bye.extend(ranked.iter().filter(|t| !seen.contains(*t)).cloned());
    }
    let (mut pairs, _bye) = swiss_pairings(ranked, &played, &had_bye);
    balance_sides(&mut pairs, &mut blue, week);
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn teams(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("T{i}")).collect()
    }

    fn check_round_robin(n: usize) {
        let t = teams(n);
        let mut rounds = round_robin(&t);
        let expected_rounds = if n.is_multiple_of(2) { n - 1 } else { n };
        assert_eq!(rounds.len(), expected_rounds);
        balance_round_robin(&t, &mut rounds);
        let mut seen = HashSet::new();
        let mut blue: HashMap<String, i32> = HashMap::new();
        for round in rounds.iter() {
            for (a, _) in round {
                *blue.entry(a.clone()).or_default() += 1;
            }
            let mut in_round = HashSet::new();
            for (a, b) in round.iter() {
                assert!(in_round.insert(a.clone()) && in_round.insert(b.clone()), "team twice in a round");
                assert!(seen.insert(key(a, b)), "rematch");
            }
        }
        assert_eq!(seen.len(), n * (n - 1) / 2);
        // Each team's blue-side count is within one of its red-side count.
        for team in &t {
            let games = (n - 1) as i32;
            let b = *blue.get(team).unwrap_or(&0);
            assert!((2 * b - games).abs() <= 1, "{team}: {b} blue of {games} (n={n})");
        }
    }

    #[test]
    fn round_robin_is_complete_and_balanced() {
        for n in 2..=14 {
            check_round_robin(n);
        }
    }

    #[test]
    fn swiss_round_counts() {
        assert_eq!(default_swiss_rounds(8), 3);
        assert_eq!(default_swiss_rounds(9), 4);
        assert_eq!(default_swiss_rounds(16), 4);
        assert_eq!(default_swiss_rounds(5), 3);
    }

    #[test]
    fn swiss_avoids_rematches_and_gives_one_bye() {
        let t = teams(7);
        let (r1, bye1) = swiss_first_round(&t);
        assert_eq!(bye1.as_deref(), Some("T6"));
        assert_eq!(r1[0], ("T0".to_string(), "T3".to_string()));
        let mut byes = HashSet::from([bye1.unwrap()]);
        let (r2, bye2) = swiss_pairings(&t, &r1, &byes);
        assert_eq!(bye2.as_deref(), Some("T5"));
        byes.insert(bye2.unwrap());
        for (a, b) in &r2 {
            assert!(!r1.iter().any(|p| key(&p.0, &p.1) == key(a, b)));
        }
    }
}
