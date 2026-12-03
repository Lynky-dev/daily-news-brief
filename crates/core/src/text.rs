use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

const POSITIVE: &str = "surge soar rise rises gain gains growth grow record boost boosts win wins wins approve approved \
approves launch launches breakthrough profit profits expand expands expansion invest invests investment \
success improve improves recovery recover rally upgrade secure secures partnership milestone cure \
innovation strong stronger jump jumps hike beats beat top best opens";
const NEGATIVE: &str = "fall falls drop drops plunge plunges crash crashes loss losses cut cuts layoff layoffs \
ban bans fraud scam probe probes lawsuit sue sues recall warn warns warning risk risks crisis fear fears \
decline declines slump shortage strike attack hack breach fail fails failure delay delays fine fined \
collapse deficit threat threatens conflict war shut shutdown inflation default slowdown weak weaker";
const STOP: &str = "the a an of in on for to and or at by with as is are be from after over new says say";

fn set(words: &'static str) -> HashSet<&'static str> {
    words.split_whitespace().collect()
}
fn positive() -> &'static HashSet<&'static str> {
    static S: OnceLock<HashSet<&'static str>> = OnceLock::new();
    S.get_or_init(|| set(POSITIVE))
}
fn negative() -> &'static HashSet<&'static str> {
    static S: OnceLock<HashSet<&'static str>> = OnceLock::new();
    S.get_or_init(|| set(NEGATIVE))
}
fn stop() -> &'static HashSet<&'static str> {
    static S: OnceLock<HashSet<&'static str>> = OnceLock::new();
    S.get_or_init(|| set(STOP))
}
fn tag_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
}

/// Strip tags, decode entities, squeeze whitespace.
pub fn clean(text: &str) -> String {
    let no_tags = tag_re().replace_all(text, " ");
    let decoded = html_escape::decode_html_entities(&no_tags);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Google News titles look like "Headline - Outlet". Returns (headline, outlet).
pub fn split_source(title: &str, source: &str) -> (String, String) {
    if let Some(idx) = title.rfind(" - ") {
        let (head, tail) = (&title[..idx], &title[idx + 3..]);
        if tail.chars().count() < 40 {
            let src = if source.is_empty() { tail.trim() } else { source };
            return (head.trim().to_string(), src.to_string());
        }
    }
    (title.trim().to_string(), source.to_string())
}

/// Lower-case word set used to judge whether two headlines are the same story.
pub fn tokens(title: &str) -> HashSet<String> {
    let lower = title.to_lowercase();
    let mut out = HashSet::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut HashSet<String>| {
        if cur.len() > 2 && !stop().contains(cur.as_str()) {
            out.insert(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    for ch in lower.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            cur.push(ch);
        } else {
            flush(&mut cur, &mut out);
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Simple keyword mood: "positive", "negative" or "neutral".
pub fn sentiment(text: &str) -> &'static str {
    let lower = text.to_lowercase();
    let (mut pos, mut neg) = (0, 0);
    for w in lower.split(|c: char| !c.is_ascii_lowercase()).filter(|w| !w.is_empty()) {
        if positive().contains(w) {
            pos += 1;
        }
        if negative().contains(w) {
            neg += 1;
        }
    }
    match pos.cmp(&neg) {
        std::cmp::Ordering::Greater => "positive",
        std::cmp::Ordering::Less => "negative",
        _ => "neutral",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_markup_and_entities() {
        assert_eq!(clean("<b>Hello</b>   &amp; <i>world</i>\n"), "Hello & world");
    }
    #[test]
    fn splits_outlet_from_title() {
        assert_eq!(split_source("Markets rally - Reuters", ""), ("Markets rally".into(), "Reuters".into()));
        assert_eq!(split_source("Markets rally - Reuters", "Mint"), ("Markets rally".into(), "Mint".into()));
        let long = format!("A - {}", "x".repeat(50));
        assert_eq!(split_source(&long, "").0, long);
    }
    #[test]
    fn tokens_drop_short_and_stop_words() {
        let t = tokens("The RBI says rates up 25 bps");
        assert!(t.contains("rbi") && t.contains("rates") && t.contains("bps"));
        assert!(!t.contains("the") && !t.contains("up") && !t.contains("25"));
    }
    #[test]
    fn sentiment_by_keywords() {
        assert_eq!(sentiment("Profits surge as growth beats forecasts"), "positive");
        assert_eq!(sentiment("Layoffs and losses deepen crisis"), "negative");
        assert_eq!(sentiment("Committee meets on Tuesday"), "neutral");
    }
}
