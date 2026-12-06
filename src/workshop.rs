//! Parsing of Steam Workshop identifiers.
//!
//! The user may paste a full Steam Community URL, a `steam://` URL, or a raw
//! numeric published-file ID. All accepted forms are normalized to the plain
//! numeric ID that DepotDownloaderMod expects for `-pubfile`.

use std::sync::OnceLock;

use anyhow::{bail, Result};
use regex::Regex;

/// Returns the published-file ID from a URL or raw numeric string.
///
/// Accepted examples:
/// - `123456789`
/// - `https://steamcommunity.com/sharedfiles/filedetails/?id=123456789`
/// - `https://steamcommunity.com/sharedfiles/filedetails/?id=123456789&searchtext=`
/// - `steam://url/CommunityFilePage/123456789`
///
/// Returns `None` when no valid, non-zero ID can be found.
pub fn extract_workshop_id(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    // A raw ID is the most common case. Keeping a dedicated regex makes the
    // accepted syntax explicit and prevents accidental partial matches.
    static RAW_ID: OnceLock<Regex> = OnceLock::new();
    let raw_id = RAW_ID.get_or_init(|| Regex::new(r"^\d{1,20}$").expect("static regex is valid"));
    if raw_id.is_match(input) {
        return normalize_id(input);
    }

    // `[?&]id=` covers the normal Community URL; `communityfilepage/` covers
    // the Steam browser protocol. Both are matched case-insensitively.
    static URL_ID: OnceLock<Regex> = OnceLock::new();
    let url_id = URL_ID.get_or_init(|| {
        Regex::new(r"(?i)(?:[?&]id=|communityfilepage/)(\d{1,20})").expect("static regex is valid")
    });

    let captures = url_id.captures(input)?;
    let matched = captures.get(1)?;
    normalize_id(matched.as_str())
}

/// Extracts a Workshop item ID from a Steam Community item page URL.
///
/// Collections and guides share the same URL shape; they fail later with the
/// normal "no project.json" message instead of being mistaken for a profile.
pub fn item_id_from_url(url: &str) -> Option<String> {
    let lowered = url.to_ascii_lowercase();
    if !lowered.starts_with("https://steamcommunity.com/")
        && !lowered.starts_with("http://steamcommunity.com/")
    {
        return None;
    }
    if !lowered.contains("/sharedfiles/filedetails/") {
        return None;
    }
    extract_workshop_id(url)
}

/// Validates and canonicalizes a numeric workshop ID.
fn normalize_id(digits: &str) -> Option<String> {
    let value = digits.parse::<u64>().ok()?;
    if value == 0 {
        return None;
    }
    Some(value.to_string())
}

/// Ensures an ID is safe to use inside a path before it is passed to the
/// downloader or used to build the staging directory name.
pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || !id.chars().all(|character| character.is_ascii_digit()) {
        bail!("invalid Workshop ID `{id}`: expected only digits");
    }
    if id.parse::<u64>().map(|value| value == 0).unwrap_or(true) {
        bail!("invalid Workshop ID `{id}`: the ID must be a positive number");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_raw_id() {
        assert_eq!(
            extract_workshop_id("123456789").as_deref(),
            Some("123456789")
        );
        assert_eq!(
            extract_workshop_id("  123456789  ").as_deref(),
            Some("123456789")
        );
    }

    #[test]
    fn accepts_community_url() {
        let url = "https://steamcommunity.com/sharedfiles/filedetails/?id=123456789";
        assert_eq!(extract_workshop_id(url).as_deref(), Some("123456789"));
    }

    #[test]
    fn accepts_community_url_with_extra_parameters() {
        let url =
            "https://steamcommunity.com/sharedfiles/filedetails/?id=987654321&searchtext=space";
        assert_eq!(extract_workshop_id(url).as_deref(), Some("987654321"));
    }

    #[test]
    fn accepts_steam_browser_protocol() {
        let url = "steam://url/CommunityFilePage/555555555";
        assert_eq!(extract_workshop_id(url).as_deref(), Some("555555555"));
    }

    #[test]
    fn normalizes_leading_zeroes() {
        assert_eq!(extract_workshop_id("000123").as_deref(), Some("123"));
    }

    #[test]
    fn rejects_invalid_input() {
        assert_eq!(extract_workshop_id(""), None);
        assert_eq!(extract_workshop_id("0"), None);
        assert_eq!(extract_workshop_id("not an id"), None);
        assert_eq!(
            extract_workshop_id("https://steamcommunity.com/sharedfiles/filedetails/?id=abc"),
            None
        );
    }

    #[test]
    fn validates_path_safe_ids() {
        assert!(validate_id("123").is_ok());
        assert!(validate_id("../123").is_err());
        assert!(validate_id("0").is_err());
    }
}
