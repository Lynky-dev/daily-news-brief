//! Article previews: pull a short description out of a page, and un-wrap Google News links.
//! Parsing only. No network in here.

use regex::Regex;
use std::sync::OnceLock;

use crate::text::clean;

pub const MAX_DESC: usize = 280;

fn meta_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(?is)<meta\s[^>]*>"#).unwrap())
}
fn attr_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"(?is)([a-z:_-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap())
}

fn attrs(tag: &str) -> Vec<(String, String)> {
    attr_re()
        .captures_iter(tag)
        .map(|c| (c[1].to_lowercase(), c.get(2).or(c.get(3)).map(|m| m.as_str()).unwrap_or("").to_string()))
        .collect()
}

/// Cut at a word or sentence boundary, never mid-word.
pub fn shorten(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.chars().count() <= max {
        return t.to_string();
    }
    let cut: String = t.chars().take(max).collect();
    if let Some(i) = cut.rfind(['.', '!', '?']) {
        if i >= max / 3 {
            return cut[..=i].to_string();
        }
    }
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end_matches([',', ';', ':', '-', ' ']))
}

/// Best short description from page HTML: og:description, twitter:description, then meta description.
/// Returns None when it is missing, too short, or just repeats the headline.
pub fn extract_description(html: &str, title: &str) -> Option<String> {
    let head = &html[..html.len().min(200_000)];
    let (mut og, mut tw, mut plain) = (None, None, None);
    for m in meta_re().find_iter(head) {
        let a = attrs(m.as_str());
        let key = a.iter().find(|(k, _)| k == "property" || k == "name").map(|(_, v)| v.to_lowercase());
        let content = a.iter().find(|(k, _)| k == "content").map(|(_, v)| v.clone());
        if let (Some(k), Some(c)) = (key, content) {
            match k.as_str() {
                "og:description" if og.is_none() => og = Some(c),
                "twitter:description" if tw.is_none() => tw = Some(c),
                "description" if plain.is_none() => plain = Some(c),
                _ => {}
            }
        }
    }
    let t = clean(title).to_lowercase();
    for cand in [og, tw, plain].into_iter().flatten() {
        let d = clean(&cand);
        let low = d.to_lowercase();
        if d.chars().count() < 40 || low == t || low.starts_with(&t) || d.contains("http") {
            continue;
        }
        return Some(shorten(&d, MAX_DESC));
    }
    None
}

/// Old-style Google News article ids carry the real URL inside plain base64. Decode it offline.
pub fn decode_google_article_id(link: &str) -> Option<String> {
    let id = google_article_id(link)?;
    let bytes = b64url_decode(&id)?;
    let text = String::from_utf8_lossy(&bytes);
    let start = text.find("http")?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c.is_control() || c == '\u{fffd}').unwrap_or(rest.len());
    let url = &rest[..end];
    let ok = (url.starts_with("https://") || url.starts_with("http://")) && !url.contains("news.google.com") && url.len() > 12;
    ok.then(|| url.to_string())
}

pub fn google_article_id(link: &str) -> Option<String> {
    let u = url::Url::parse(link).ok()?;
    if u.host_str()? != "news.google.com" {
        return None;
    }
    let mut seg = u.path_segments()?;
    let first = seg.next()?;
    let id = if first == "rss" { (seg.next()? == "articles").then(|| seg.next()).flatten()? } else if first == "articles" || first == "read" { seg.next()? } else { return None };
    Some(id.to_string())
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The article page has data-n-a-sg (signature) and data-n-a-ts (timestamp) needed by the decoder call.
pub fn extract_sig_ts(html: &str) -> Option<(String, String)> {
    let grab = |name: &str| {
        let i = html.find(name)?;
        let rest = &html[i + name.len()..];
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let q = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let rest = &rest[1..];
        Some(rest[..rest.find(q)?].to_string())
    };
    Some((grab("data-n-a-sg")?, grab("data-n-a-ts")?))
}

/// Body for the batchexecute call that turns a new-style Google News id into the real URL.
pub fn batchexecute_body(id: &str, ts: &str, sig: &str) -> String {
    let inner = serde_json::json!([
        "garturlreq",
        [["X", "X", ["X", "X"], null, null, 1, 1, "US:en", null, 1, null, null, null, null, null, 0, 1], "X", "X", 1, [1, 1, 1], 1, 1, null, 0, 0, null, 0],
        id,
        ts.parse::<i64>().unwrap_or(0),
        sig
    ])
    .to_string();
    let req = serde_json::json!([[["Fbv4je", inner, null, "generic"]]]).to_string();
    format!("f.req={}", crate::trending::percent_encode(&req))
}

/// Read the real URL out of the batchexecute reply.
pub fn parse_batchexecute(resp: &str) -> Option<String> {
    let marker = "garturlres";
    let i = resp.find(marker)?;
    // The reply nests JSON inside JSON strings; the URL is the first https value after the marker.
    let rest = &resp[i + marker.len()..];
    let rest = rest.replace("\\\\\\\"", "\"").replace("\\\"", "\"");
    let s = rest.find("\"http")? + 1;
    let tail = &rest[s..];
    let url = &tail[..tail.find('"')?];
    let mut url = url.to_string();
    for (esc, plain) in [("u003d", "="), ("u0026", "&"), ("/", "/")] {
        url = url.replace(&format!("\\\\{esc}"), plain).replace(&format!("\\{esc}"), plain);
    }
    let ok = (url.starts_with("https://") || url.starts_with("http://")) && !url.contains("news.google.com");
    ok.then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_prefers_og_and_skips_headline_echo() {
        let html = r#"<html><head><meta name="description" content="Plain fallback text that is long enough to be a real description."><meta property="og:description" content="Rates were held steady on Friday as the central bank watched inflation &amp; growth closely."></head>"#;
        let d = extract_description(html, "Rates held steady").unwrap();
        assert!(d.starts_with("Rates were held steady on Friday as the central bank watched inflation & growth"));
        let echo = r#"<meta property="og:description" content="Rates held steady - read the full story on our site today">"#;
        assert_eq!(extract_description(echo, "Rates held steady"), None);
        assert_eq!(extract_description("<meta property=og:description content=x>", "t"), None);
        assert_eq!(extract_description("<p>nothing</p>", "t"), None);
    }

    #[test]
    fn shortens_at_sentence_or_word() {
        let long = "First sentence is here. Second sentence goes on and on and on without stopping for a very long time indeed so it must be cut somewhere sensible, yes.";
        assert_eq!(shorten(long, 60), "First sentence is here.");
        let words = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
        let s = shorten(words, 25);
        assert!(s.ends_with('…') && s.chars().count() <= 26 && !s.contains("zet"));
        assert_eq!(shorten("short", 50), "short");
    }

    #[test]
    fn decodes_old_google_ids_offline() {
        // protobuf-ish prefix + url, base64url encoded
        let raw = b"\x08\x13\x22\x20https://example.com/news/story-1\xd2\x01\x00";
        let enc = {
            const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
            let mut o = String::new();
            for ch in raw.chunks(3) {
                let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
                for k in 0..=ch.len() {
                    o.push(T[((n >> (18 - 6 * k)) & 63) as usize] as char);
                }
            }
            o
        };
        let link = format!("https://news.google.com/rss/articles/{enc}?oc=5");
        assert_eq!(decode_google_article_id(&link).as_deref(), Some("https://example.com/news/story-1"));
        assert_eq!(decode_google_article_id("https://example.com/a"), None);
        assert_eq!(google_article_id("https://news.google.com/rss/articles/ABC?oc=5").as_deref(), Some("ABC"));
    }

    #[test]
    fn batchexecute_round_trip() {
        let body = batchexecute_body("ID1", "1700000000", "SIG");
        assert!(body.starts_with("f.req=%5B%5B%5B%22Fbv4je%22"));
        assert!(body.contains("garturlreq"));
        let resp = r#")]}'

[["wrb.fr","Fbv4je","[\"garturlres\",\"https://example.com/a?x=1\\u0026y=2\",1]",null,null,null,"generic"]]"#;
        assert_eq!(parse_batchexecute(resp).as_deref(), Some("https://example.com/a?x=1&y=2"));
        assert_eq!(parse_batchexecute("nothing here"), None);
    }

    #[test]
    fn finds_signature_and_timestamp() {
        let html = r#"<c-wiz><div data-n-a-sg="SIG123" data-n-a-ts='1700000001' jsname="x"></div></c-wiz>"#;
        assert_eq!(extract_sig_ts(html), Some(("SIG123".into(), "1700000001".into())));
        assert_eq!(extract_sig_ts("<p></p>"), None);
    }
}
