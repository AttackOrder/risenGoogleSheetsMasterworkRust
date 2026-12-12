//! Scheduling logic with no I/O: calendar, pairings, standings, playoff brackets.

pub mod calendar;
pub mod pairing;
pub mod plan;
pub mod playoffs;
pub mod stage;
pub mod standings;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, poise::ChoiceParameter)]
pub enum Format {
    #[name = "Round robin"]
    RoundRobin,
    #[name = "Swiss"]
    Swiss,
}
