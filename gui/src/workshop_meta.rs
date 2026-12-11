//! Workshop page metadata for the captured-links list.
//!
//! Steam publishes Open Graph tags on every item page, so one cheap GET gives
//! the real title and preview image. Failures are non-fatal: the list falls
//! back to the workshop ID and Steam's default preview.

use std::io::Read;

use regex::Regex;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
                          AppleWebKit/537.36 (KHTML, like Gecko) \
                          Chrome/131.0.0.0 Safari/537.36";
const MAX_HTML_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct WorkshopMeta {
    pub title: Option<String>,
    pub image: Option<Vec<u8>>,
    pub error: Option<String>,
}

impl WorkshopMeta {
    fn failed(error: String) -> Self {
        Self {
            title: None,
            image: None,
            error: Some(error),
        }
    }
}

/// Fetches title and preview for one workshop item. Blocking; call from a
/// background thread.
pub fn fetch(workshop_id: &str) -> WorkshopMeta {
    if !workshop_id
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        return WorkshopMeta::failed("Not a numeric workshop ID".to_string());
    }

    let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={workshop_id}");
    let response = match ureq::get(&url).set("User-Agent", USER_AGENT).call() {
        Ok(response) => response,
        Err(error) => {
            return WorkshopMeta::failed(format!("Could not load the item page: {error}"))
        }
    };

    let mut bytes = Vec::with_capacity(64 * 1024);
    if let Err(error) = response
        .into_reader()
        .take(MAX_HTML_BYTES)
        .read_to_end(&mut bytes)
    {
        return WorkshopMeta::failed(format!("Could not read the item page: {error}"));
    }
    let html = String::from_utf8_lossy(&bytes).into_owned();

    let title = meta_content(&html, "og:title")
        .or_else(|| meta_content(&html, "twitter:title"))
        .or_else(|| title_tag(&html))
        .map(|title| clean_title(&title));

    let image = meta_content(&html, "og:image")
        .or_else(|| meta_content(&html, "twitter:image"))
        .and_then(|url| fetch_image(&url));

    WorkshopMeta {
        title,
        image,
        error: None,
    }
}

fn fetch_image(url: &str) -> Option<Vec<u8>> {
    let response = ureq::get(url).set("User-Agent", USER_AGENT).call().ok()?;

    if let Some(content_type) = response.header("content-type") {
        if !content_type.to_ascii_lowercase().starts_with("image/") {
            return None;
        }
    }

    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_IMAGE_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// Pulls the `content` attribute from the meta tag carrying `property`.
/// Attribute order varies, so the tag is located first and parsed as a unit.
fn meta_content(html: &str, property: &str) -> Option<String> {
    let lowered = html.to_ascii_lowercase();
    let needle = property.to_ascii_lowercase();
    let mut from = 0;

    while let Some(index) = lowered[from..].find(&needle) {
        let index = from + index;
        let start = lowered[..index].rfind('<')?;
        let end = lowered[index..].find('>')? + index;
        let tag = &html[start..=end];
        if tag.to_ascii_lowercase().contains("meta") {
            if let Some(value) = attribute(tag, "content") {
                return Some(value);
            }
        }
        from = end;
    }

    None
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    static VALUE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let pattern = VALUE.get_or_init(|| {
        Regex::new(r#"(?is)\bcontent\s*=\s*(?:"([^"]*)"|'([^']*)')"#)
            .expect("the built-in meta regex is valid")
    });

    if !tag.to_ascii_lowercase().contains(name) {
        return None;
    }

    let captures = pattern.captures(tag)?;
    let value = captures
        .get(1)
        .or_else(|| captures.get(2))?
        .as_str()
        .trim()
        .to_string();
    if value.is_empty() {
        None
    } else {
        Some(decode_entities(&value))
    }
}

fn title_tag(html: &str) -> Option<String> {
    let lowered = html.to_ascii_lowercase();
    let start = lowered.find("<title")?;
    let open_end = lowered[start..].find('>')? + start;
    let close = lowered[open_end..].find("</title>")? + open_end;
    let title = html[open_end + 1..close].trim();
    if title.is_empty() {
        None
    } else {
        Some(decode_entities(title))
    }
}

/// Steam prefixes workshop titles with `Steam Workshop::`.
fn clean_title(title: &str) -> String {
    let title = title.trim();
    let title = title
        .strip_prefix("Steam Workshop::")
        .unwrap_or(title)
        .trim();
    title
        .strip_suffix(" - Steam Workshop")
        .unwrap_or(title)
        .trim()
        .to_string()
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meta_tags_in_any_attribute_order() {
        let html = r#"<meta content="My Wallpaper" property="og:title">"#;
        assert_eq!(
            meta_content(html, "og:title").as_deref(),
            Some("My Wallpaper")
        );

        let html = r#"<meta property='og:image' content='https://cdn.test/a.jpg'>"#;
        assert_eq!(
            meta_content(html, "og:image").as_deref(),
            Some("https://cdn.test/a.jpg")
        );
    }

    #[test]
    fn strips_steam_title_decorations() {
        assert_eq!(clean_title("Steam Workshop::Neon City"), "Neon City");
        assert_eq!(clean_title("Neon City - Steam Workshop"), "Neon City");
    }

    #[test]
    fn decodes_common_entities() {
        assert_eq!(
            decode_entities("A &amp; B &#39;quoted&#39;"),
            "A & B 'quoted'"
        );
    }
}
