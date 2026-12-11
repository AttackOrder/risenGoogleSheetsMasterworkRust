//! Turns whatever a captain pastes (op.gg profile links, multi-search links in any site
//! language, lobby chat pastes, plain `Name#Tag` lists) into a list of Riot IDs.

use crate::riot_id::RiotId;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    #[error("no accounts found in `{0}`")]
    Empty(String),
    #[error("`{0}` is not a valid Riot ID (expected Name#Tag)")]
    BadRiotId(String),
    #[error("`{link}` is an op.gg link for region `{found}`, but this league only accepts `{expected}` accounts")]
    WrongRegion { link: String, found: String, expected: String },
    #[error("`{0}` is an old op.gg link without a tag line; send Name#Tag or a current op.gg link instead")]
    LegacyNoTag(String),
    #[error("`{0}` is not an op.gg profile or multi-search link")]
    UnsupportedLink(String),
}

static URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(https?://)?([a-z0-9-]+\.)*op\.gg(/[^\s<>]*)?").unwrap());

/// "X joined the lobby" in the client languages NA players commonly use.
static LOBBY_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*(joined the lobby|left the lobby|a rejoint le salon|a quitté le salon|se ha unido a la sala|ha entrado en la sala|se unió a la sala|hat die lobby betreten|è entrato nella lobby|entrou no saguão|entrou na sala|dołączył do poczekalni|lobiye katıldı|присоединился к лобби)\s*\.?\s*$",
    )
    .unwrap()
});

/// Two-letter (or `pt-br` style) language prefixes op.gg puts in front of its paths.
static LANG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]{2}(-[a-z]{2,4})?$").unwrap());

const PATH_KEYWORDS: &[&str] = &["lol", "summoners", "summoner", "multisearch", "multi"];

/// Characters left unescaped when building op.gg URLs.
const URL_SAFE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

/// Parses one player's input into their accounts (first account = the one shown on the sheet).
///
/// `region` is the op.gg region the league accepts, e.g. `na`.
pub fn parse_player_input(input: &str, region: &str) -> Result<Vec<RiotId>, InputError> {
    let cleaned = normalize_text(input);
    let mut accounts = Vec::new();
    let mut rest = String::new();
    let mut last = 0;
    for m in URL_RE.find_iter(&cleaned) {
        // A comma or full stop right after a link separates entries; it isn't part of the link.
        let link = m.as_str().trim_end_matches([',', ';', '.', ')', '|']);
        rest.push_str(&cleaned[last..m.start()]);
        rest.push('\n');
        accounts.extend(parse_link(link, region)?);
        last = m.start() + link.len();
    }
    rest.push_str(&cleaned[last..]);
    for entry in split_entries(&rest) {
        accounts.push(RiotId::parse(&entry).ok_or_else(|| InputError::BadRiotId(entry.clone()))?);
    }

    let mut seen = std::collections::HashSet::new();
    accounts.retain(|a| seen.insert(a.key()));
    if accounts.is_empty() {
        return Err(InputError::Empty(input.trim().to_string()));
    }
    Ok(accounts)
}

/// A multi-search link for these accounts, e.g. for the "op gg" column.
pub fn multisearch_url(accounts: &[RiotId], region: &str) -> String {
    let list: Vec<String> = accounts
        .iter()
        .map(|a| utf8_percent_encode(&a.to_string(), URL_SAFE).to_string())
        .collect();
    format!("https://op.gg/lol/multisearch/{}?summoners={}", region.to_lowercase(), list.join("%2C"))
}

/// A single-account profile link.
pub fn profile_url(account: &RiotId, region: &str) -> String {
    format!(
        "https://op.gg/lol/summoners/{}/{}-{}",
        region.to_lowercase(),
        utf8_percent_encode(&account.game_name, URL_SAFE),
        utf8_percent_encode(&account.tag_line, URL_SAFE)
    )
}

fn normalize_text(input: &str) -> String {
    input
        .chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '<' | '>' | '`'))
        .map(|c| if c == '＃' { '#' } else { c })
        .collect::<String>()
        .replace("\\#", "#")
}

fn split_entries(text: &str) -> Vec<String> {
    text.split([',', '\n', '\r', ';', '|'])
        .map(|part| LOBBY_SUFFIX.replace(part.trim(), "").trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn parse_link(link: &str, region: &str) -> Result<Vec<RiotId>, InputError> {
    let unsupported = || InputError::UnsupportedLink(link.to_string());
    let with_scheme = if link.to_ascii_lowercase().starts_with("http") {
        link.to_string()
    } else {
        format!("https://{link}")
    };
    let url = Url::parse(&with_scheme).map_err(|_| unsupported())?;
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    // Old-style links put the region in the subdomain: na.op.gg/...
    let subdomain_region = host
        .strip_suffix("op.gg")
        .map(|p| p.trim_end_matches('.').to_string())
        .filter(|p| !p.is_empty() && p != "www");

    let mut segs: Vec<String> = url
        .path_segments()
        .map(|s| {
            s.filter(|x| !x.is_empty())
                .map(|x| percent_decode_str(x).decode_utf8_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    if let Some(first) = segs.first().map(|s| s.to_ascii_lowercase()) {
        if LANG.is_match(&first) && !PATH_KEYWORDS.contains(&first.as_str()) {
            segs.remove(0); // language prefix such as /fr/ or /pt-br/
        }
    }
    if segs.first().is_some_and(|s| s.eq_ignore_ascii_case("lol")) {
        segs.remove(0);
    }
    let kind = segs.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();

    match kind.as_str() {
        "summoners" | "summoner" => {
            let rest = &segs[1..];
            let legacy = rest.iter().any(|s| s.to_ascii_lowercase().starts_with("username="))
                || url.query_pairs().any(|(k, _)| k.eq_ignore_ascii_case("username"));
            if legacy {
                return Err(InputError::LegacyNoTag(link.to_string()));
            }
            let (found_region, name_tag) = match rest {
                [] => return Err(unsupported()),
                [name_tag] => (subdomain_region, name_tag.clone()),
                [reg, name_tag, ..] => (Some(reg.clone()), name_tag.clone()),
            };
            check_region(found_region, region, link)?;
            let (name, tag) = name_tag
                .rsplit_once('-')
                .ok_or_else(|| InputError::LegacyNoTag(link.to_string()))?;
            let id = RiotId::from_parts(name, tag).ok_or_else(|| InputError::BadRiotId(name_tag.clone()))?;
            Ok(vec![id])
        }
        "multisearch" | "multi" => {
            let found_region = segs.get(1).filter(|s| !s.contains('=')).cloned().or(subdomain_region);
            check_region(found_region, region, link)?;
            let mut list = url
                .query_pairs()
                .find(|(k, _)| k.eq_ignore_ascii_case("summoners") || k.eq_ignore_ascii_case("query"))
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            if list.is_empty() {
                // Legacy: /multi/query=a,b
                if let Some(seg) = segs.iter().find(|s| s.to_ascii_lowercase().starts_with("query=")) {
                    list = seg[6..].replace('+', " ");
                }
            }
            let entries = split_entries(&normalize_text(&list));
            if entries.is_empty() {
                return Err(InputError::Empty(link.to_string()));
            }
            entries
                .into_iter()
                .map(|e| RiotId::parse(&e).ok_or(InputError::BadRiotId(e)))
                .collect()
        }
        _ => Err(unsupported()),
    }
}

fn check_region(found: Option<String>, expected: &str, link: &str) -> Result<(), InputError> {
    match found {
        Some(r) if !r.eq_ignore_ascii_case(expected) => Err(InputError::WrongRegion {
            link: link.to_string(),
            found: r,
            expected: expected.to_lowercase(),
        }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(input: &str) -> Vec<String> {
        parse_player_input(input, "na").unwrap().iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn plain_riot_id() {
        assert_eq!(names("Hide on matcha #OwO"), vec!["Hide on matcha#OwO"]);
    }

    #[test]
    fn comma_separated_riot_ids() {
        assert_eq!(names("SCK#goat, guo#1303"), vec!["SCK#goat", "guo#1303"]);
    }

    #[test]
    fn current_profile_link() {
        assert_eq!(names("https://op.gg/lol/summoners/na/Hide%20on%20matcha-OwO"), vec!["Hide on matcha#OwO"]);
        assert_eq!(names("https://www.op.gg/summoners/na/DShott-NA1"), vec!["DShott#NA1"]);
    }

    #[test]
    fn french_and_other_language_links() {
        assert_eq!(names("https://op.gg/fr/lol/summoners/na/Chosen-SKT"), vec!["Chosen#SKT"]);
        assert_eq!(names("https://op.gg/pt-br/lol/summoners/na/Chosen-SKT"), vec!["Chosen#SKT"]);
        assert_eq!(
            names("https://op.gg/fr/lol/multisearch/na?summoners=TristanW%C3%A2h%23%C3%89tron%2CSpidey%23E616"),
            vec!["TristanWâh#Étron", "Spidey#E616"]
        );
    }

    #[test]
    fn multisearch_links() {
        assert_eq!(
            names("http://na.op.gg/multisearch/na?summoners=SCK%23goat%2Cguo%231303%2CHideonmatcha%23OwO%2C"),
            vec!["SCK#goat", "guo#1303", "Hideonmatcha#OwO"]
        );
        assert_eq!(
            names("https://op.gg/multisearch/na?summoners=Korean+Flamer%23%EA%B9%80%EC%BD%94%ED%94%8C"),
            vec!["Korean Flamer#김코플"]
        );
    }

    #[test]
    fn lobby_paste_inside_multisearch() {
        let link = "https://op.gg/lol/multisearch/na?summoners=Brungus%20%2369420%20joined%20the%20lobby%0AFangus%238093%20a%20rejoint%20le%20salon";
        assert_eq!(names(link), vec!["Brungus#69420", "Fangus#8093"]);
    }

    #[test]
    fn link_wrapped_in_discord_brackets_and_no_scheme() {
        assert_eq!(names("<https://op.gg/lol/summoners/na/Kurgan-NA1>"), vec!["Kurgan#NA1"]);
        assert_eq!(names("op.gg/lol/summoners/na/Kurgan-NA1"), vec!["Kurgan#NA1"]);
    }

    #[test]
    fn mixed_link_and_ids_deduplicated() {
        assert_eq!(
            names("https://op.gg/lol/summoners/na/Kurgan-NA1, kurgan#na1, Alt#NA2"),
            vec!["Kurgan#NA1", "Alt#NA2"]
        );
    }

    #[test]
    fn wrong_region_rejected() {
        let err = parse_player_input("https://op.gg/lol/summoners/euw/Caps-EUW", "na").unwrap_err();
        assert!(matches!(err, InputError::WrongRegion { .. }));
        let err = parse_player_input("https://euw.op.gg/multisearch/euw?summoners=a%23b12", "na").unwrap_err();
        assert!(matches!(err, InputError::WrongRegion { .. }));
    }

    #[test]
    fn legacy_link_without_tag_rejected() {
        let err = parse_player_input("https://na.op.gg/summoner/userName=Doublelift", "na").unwrap_err();
        assert!(matches!(err, InputError::LegacyNoTag(_)));
    }

    #[test]
    fn garbage_rejected() {
        assert!(parse_player_input("hello there", "na").is_err());
        assert!(parse_player_input("   ", "na").is_err());
        assert!(parse_player_input("https://op.gg/lol/champions", "na").is_err());
    }

    #[test]
    fn builds_links() {
        let accounts = parse_player_input("Hide on matcha#OwO, guo#1303", "na").unwrap();
        let url = multisearch_url(&accounts, "na");
        assert_eq!(url, "https://op.gg/lol/multisearch/na?summoners=Hide%20on%20matcha%23OwO%2Cguo%231303");
        assert_eq!(parse_player_input(&url, "na").unwrap(), accounts);
        assert_eq!(profile_url(&accounts[0], "na"), "https://op.gg/lol/summoners/na/Hide%20on%20matcha-OwO");
    }
}
