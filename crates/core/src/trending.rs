//! "Trending now" from free, open sources. Parsers only: no network in here.
//! Every parser is forgiving: a bad item is skipped, a bad document is an error.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::text::clean;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrendItem {
    pub title: String,
    pub link: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrendGroup {
    pub id: String,
    pub label: String,
    /// "india", "world", or "all" (shown in every region)
    pub region: String,
    pub items: Vec<TrendItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendingFile {
    pub generated_at: String,
    pub groups: Vec<TrendGroup>,
}

/// Only plain web links are allowed through (no javascript: or data: URLs).
pub fn is_web_url(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn num(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

/// Mastodon: GET /api/v1/trends/links (public). Links people are sharing the most.
pub fn parse_mastodon_links(bytes: &[u8], limit: usize) -> Result<Vec<TrendItem>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let arr = v.as_array().ok_or("expected a list")?;
    let mut out = Vec::new();
    for it in arr {
        let url = it["url"].as_str().unwrap_or("").trim();
        let title = clean(it["title"].as_str().unwrap_or(""));
        if title.is_empty() || !is_web_url(url) {
            continue;
        }
        let provider = clean(it["provider_name"].as_str().unwrap_or(""));
        let people = it["history"].as_array().and_then(|h| h.first()).and_then(|d| num(&d["accounts"]));
        let note = match (provider.is_empty(), people) {
            (false, Some(n)) if n > 0 => format!("{provider} · {n} people sharing today"),
            (false, _) => provider,
            (true, Some(n)) if n > 0 => format!("{n} people sharing today"),
            _ => String::new(),
        };
        out.push(TrendItem { title, link: url.to_string(), note });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Bluesky: app.bsky.unspecced.getTrendingTopics (public). Returns { topics: [{ topic, link }] }.
pub fn parse_bluesky_topics(bytes: &[u8], limit: usize) -> Result<Vec<TrendItem>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let arr = v["topics"].as_array().ok_or("expected topics")?;
    let mut out = Vec::new();
    for it in arr {
        let topic = clean(it["topic"].as_str().unwrap_or(""));
        if topic.is_empty() {
            continue;
        }
        let link = match it["link"].as_str() {
            Some(l) if l.starts_with('/') => format!("https://bsky.app{l}"),
            Some(l) if is_web_url(l) => l.to_string(),
            _ => format!("https://bsky.app/search?q={}", percent_encode(&topic)),
        };
        out.push(TrendItem { title: topic, link, note: String::new() });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Google Trends "Trending now" RSS. Each item is a search term with a rough traffic figure.
pub fn parse_google_trends_rss(bytes: &[u8], limit: usize) -> Result<Vec<TrendItem>, String> {
    let text = String::from_utf8_lossy(bytes);
    let doc = roxmltree::Document::parse(&text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for it in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "item") {
        let field = |name: &str| {
            it.children()
                .find(|c| c.is_element() && c.tag_name().name() == name)
                .and_then(|c| c.text())
                .map(clean)
                .unwrap_or_default()
        };
        let title = field("title");
        if title.is_empty() {
            continue;
        }
        let traffic = field("approx_traffic");
        out.push(TrendItem {
            link: format!("https://news.google.com/search?q={}", percent_encode(&title)),
            note: if traffic.is_empty() { String::new() } else { format!("{traffic} searches") },
            title,
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mastodon_links() {
        let js = r#"[
          {"url":"https://example.com/a","title":"Solar &amp; wind overtake coal","provider_name":"Example News","history":[{"day":"1","accounts":"42","uses":"50"}]},
          {"url":"javascript:alert(1)","title":"bad","history":[]},
          {"url":"https://example.com/b","title":"","history":[]},
          {"url":"https://example.com/c","title":"No provider","history":[{"accounts":"0","uses":"0"}]}
        ]"#;
        let items = parse_mastodon_links(js.as_bytes(), 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Solar & wind overtake coal");
        assert_eq!(items[0].note, "Example News · 42 people sharing today");
        assert_eq!(items[1].note, "");
        assert!(parse_mastodon_links(b"{}", 5).is_err());
        assert_eq!(parse_mastodon_links(js.as_bytes(), 1).unwrap().len(), 1);
    }

    #[test]
    fn bluesky_topics() {
        let js = r#"{"topics":[{"topic":"AI agents","link":"/search?q=AI%20agents"},{"topic":"Budget 2027","link":"https://bsky.app/hashtag/budget"},{"topic":"No link"},{"topic":""}]}"#;
        let items = parse_bluesky_topics(js.as_bytes(), 10).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].link, "https://bsky.app/search?q=AI%20agents");
        assert_eq!(items[1].link, "https://bsky.app/hashtag/budget");
        assert_eq!(items[2].link, "https://bsky.app/search?q=No%20link");
    }

    #[test]
    fn google_trends_rss() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:ht="https://trends.google.com/trending/rss" version="2.0"><channel>
          <item><title>Washington Sundar</title><ht:approx_traffic>1M+</ht:approx_traffic></item>
          <item><title></title></item>
          <item><title>Monsoon</title></item></channel></rss>"#;
        let items = parse_google_trends_rss(xml.as_bytes(), 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].note, "1M+ searches");
        assert_eq!(items[0].link, "https://news.google.com/search?q=Washington%20Sundar");
        assert_eq!(items[1].note, "");
        assert!(parse_google_trends_rss(b"<rss>", 5).is_err());
    }

    #[test]
    fn only_web_links() {
        assert!(is_web_url("https://a.b") && is_web_url("http://a.b"));
        assert!(!is_web_url("javascript:x") && !is_web_url("data:text/html,x"));
    }
}
