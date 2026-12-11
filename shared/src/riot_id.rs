use serde::{Deserialize, Serialize};
use std::fmt;

/// A Riot ID such as `Hide on matcha#OwO`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RiotId {
    pub game_name: String,
    pub tag_line: String,
}

impl RiotId {
    /// Builds a Riot ID from its two halves, trimming whitespace and checking lengths.
    /// Riot allows 3–16 character names and 3–5 character tags; we are a little more
    /// lenient on the low end so that old accounts still parse.
    pub fn from_parts(game_name: &str, tag_line: &str) -> Option<Self> {
        let game_name = collapse_spaces(game_name.trim());
        let tag_line = tag_line.trim().to_string();
        let name_len = game_name.chars().count();
        let tag_len = tag_line.chars().count();
        if !(1..=16).contains(&name_len) || !(2..=5).contains(&tag_len) {
            return None;
        }
        if !tag_line.chars().all(char::is_alphanumeric) {
            return None;
        }
        if game_name.chars().any(|c| c.is_control() || matches!(c, '#' | '/' | '?' | '&' | '=')) {
            return None;
        }
        Some(Self { game_name, tag_line })
    }

    /// Parses `Name#Tag` (spaces around the `#` are tolerated).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (name, tag) = s.rsplit_once('#')?;
        Self::from_parts(name, tag)
    }

    /// A normalised key used to compare accounts: case-insensitive, whitespace-insensitive.
    pub fn key(&self) -> String {
        let name: String = self.game_name.chars().filter(|c| !c.is_whitespace()).collect();
        format!("{}#{}", name.to_lowercase(), self.tag_line.to_lowercase())
    }
}

impl fmt::Display for RiotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.game_name, self.tag_line)
    }
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_spaces_around_hash() {
        let id = RiotId::parse("Nibbled #YUK").unwrap();
        assert_eq!(id.game_name, "Nibbled");
        assert_eq!(id.tag_line, "YUK");
        assert_eq!(id.to_string(), "Nibbled#YUK");
    }

    #[test]
    fn unicode_names_and_tags() {
        assert!(RiotId::parse("Korean Flamer#김코플").is_some());
        assert!(RiotId::parse("TristanWâh#Étron").is_some());
    }

    #[test]
    fn rejects_missing_tag() {
        assert!(RiotId::parse("NoTagHere").is_none());
        assert!(RiotId::parse("Name#").is_none());
    }

    #[test]
    fn key_ignores_case_and_spaces() {
        let a = RiotId::parse("Hide on matcha#OwO").unwrap();
        let b = RiotId::parse("hideonmatcha#owo").unwrap();
        assert_eq!(a.key(), b.key());
    }
}
