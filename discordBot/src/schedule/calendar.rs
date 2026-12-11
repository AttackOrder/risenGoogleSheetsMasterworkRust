//! Holidays and blackout dates, and weekly date generation that skips them.

use crate::config::ScheduleConfig;
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use std::collections::HashSet;

/// Names of the built-in holiday windows (use these in `disabled_holidays`).
pub const BUILTIN_HOLIDAYS: &[&str] = &[
    "New Year",
    "Easter",
    "Memorial Day",
    "Independence Day",
    "Labor Day",
    "Halloween",
    "Thanksgiving",
    "Christmas",
];

#[derive(Debug, Clone)]
pub struct Blackout {
    pub name: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl Blackout {
    fn new(name: &str, start: NaiveDate, end: NaiveDate) -> Self {
        Self {
            name: name.to_string(),
            start,
            end,
        }
    }

    fn contains(&self, d: NaiveDate) -> bool {
        self.start <= d && d <= self.end
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}

fn nth_weekday(year: i32, month: u32, weekday: Weekday, n: u8) -> NaiveDate {
    NaiveDate::from_weekday_of_month_opt(year, month, weekday, n).expect("valid weekday of month")
}

fn last_weekday(year: i32, month: u32, weekday: Weekday) -> NaiveDate {
    let mut d = nth_weekday(year, month, weekday, 4);
    while (d + Duration::days(7)).month() == month {
        d += Duration::days(7);
    }
    d
}

/// Western Easter Sunday (anonymous Gregorian algorithm).
pub fn easter(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    ymd(year, month as u32, day as u32)
}

/// US holidays as the windows around them when people are away, for one year.
pub fn builtin_holidays(year: i32) -> Vec<Blackout> {
    let easter = easter(year);
    let memorial = last_weekday(year, 5, Weekday::Mon);
    let labor = nth_weekday(year, 9, Weekday::Mon, 1);
    let thanksgiving = nth_weekday(year, 11, Weekday::Thu, 4);
    vec![
        Blackout::new("New Year", ymd(year, 12, 31), ymd(year + 1, 1, 1)),
        Blackout::new("Easter", easter - Duration::days(2), easter),
        Blackout::new("Memorial Day", memorial - Duration::days(2), memorial),
        Blackout::new("Independence Day", ymd(year, 7, 3), ymd(year, 7, 5)),
        Blackout::new("Labor Day", labor - Duration::days(2), labor),
        Blackout::new("Halloween", ymd(year, 10, 31), ymd(year, 10, 31)),
        Blackout::new("Thanksgiving", thanksgiving - Duration::days(1), thanksgiving + Duration::days(3)),
        Blackout::new("Christmas", ymd(year, 12, 23), ymd(year, 12, 26)),
    ]
}

pub struct Calendar {
    disabled: HashSet<String>,
    extra: Vec<Blackout>,
}

impl Calendar {
    pub fn from_config(cfg: &ScheduleConfig) -> Self {
        Self {
            disabled: cfg.disabled_holidays.iter().map(|s| s.to_lowercase()).collect(),
            extra: cfg
                .blackouts
                .iter()
                .map(|b| Blackout::new(&b.name, b.start, b.end.unwrap_or(b.start)))
                .collect(),
        }
    }

    /// The reason `date` has no matches, if any.
    pub fn blackout_for(&self, date: NaiveDate) -> Option<String> {
        if let Some(b) = self.extra.iter().find(|b| b.contains(date)) {
            return Some(b.name.clone());
        }
        (date.year() - 1..=date.year())
            .flat_map(builtin_holidays)
            .filter(|b| !self.disabled.contains(&b.name.to_lowercase()))
            .find(|b| b.contains(date))
            .map(|b| b.name)
    }

    /// `count` weekly dates starting at `start`, moving past blacked-out weeks.
    /// Also returns the skipped dates with the reason for each.
    pub fn weekly_dates(&self, start: NaiveDate, count: usize) -> (Vec<NaiveDate>, Vec<(NaiveDate, String)>) {
        let mut dates = Vec::with_capacity(count);
        let mut skipped = Vec::new();
        let mut d = start;
        while dates.len() < count {
            match self.blackout_for(d) {
                Some(reason) => skipped.push((d, reason)),
                None => dates.push(d),
            }
            d += Duration::days(7);
        }
        (dates, skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cal() -> Calendar {
        Calendar::from_config(&ScheduleConfig::default())
    }

    #[test]
    fn easter_dates() {
        assert_eq!(easter(2026), ymd(2026, 4, 5));
        assert_eq!(easter(2027), ymd(2027, 3, 28));
        assert_eq!(easter(2024), ymd(2024, 3, 31));
    }

    #[test]
    fn fall_2026_unstoppable_matches_the_real_sheet() {
        // Saturdays from Sept 12: 7 regular weeks, then playoffs skip Halloween.
        let (regular, skipped) = cal().weekly_dates(ymd(2026, 9, 12), 7);
        assert!(skipped.is_empty());
        assert_eq!(regular.last(), Some(&ymd(2026, 10, 24)));
        let (playoffs, skipped) = cal().weekly_dates(ymd(2026, 10, 31), 3);
        assert_eq!(playoffs, vec![ymd(2026, 11, 7), ymd(2026, 11, 14), ymd(2026, 11, 21)]);
        assert_eq!(skipped[0].1, "Halloween");
    }

    #[test]
    fn mythical_fall_2026_matches_the_real_sheet() {
        // Thursdays from Oct 15: 5 regular weeks, then playoffs skip Thanksgiving.
        let (regular, _) = cal().weekly_dates(ymd(2026, 10, 15), 5);
        assert_eq!(regular.last(), Some(&ymd(2026, 11, 12)));
        let (playoffs, skipped) = cal().weekly_dates(ymd(2026, 11, 19), 3);
        assert_eq!(playoffs, vec![ymd(2026, 11, 19), ymd(2026, 12, 3), ymd(2026, 12, 10)]);
        assert_eq!(skipped, vec![(ymd(2026, 11, 26), "Thanksgiving".to_string())]);
    }

    #[test]
    fn year_boundary_and_disabled_holidays() {
        assert_eq!(cal().blackout_for(ymd(2027, 1, 1)).as_deref(), Some("New Year"));
        let cfg = ScheduleConfig {
            disabled_holidays: vec!["halloween".into()],
            blackouts: vec![crate::config::BlackoutConfig {
                name: "Worlds Final".into(),
                start: ymd(2027, 11, 6),
                end: None,
            }],
        };
        let c = Calendar::from_config(&cfg);
        assert_eq!(c.blackout_for(ymd(2026, 10, 31)), None);
        assert_eq!(c.blackout_for(ymd(2027, 11, 6)).as_deref(), Some("Worlds Final"));
    }
}
