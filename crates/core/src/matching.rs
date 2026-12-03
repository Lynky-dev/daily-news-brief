//! Finds the same story in another feed. Used to swap a Google News redirect for the publisher's own
//! link (and to borrow its description) by comparing headlines. Parsing only. No network in here.

use crate::dedupe::jaccard;
use crate::model::RawItem;
use crate::text::tokens;
use std::collections::HashSet;

/// Same bar as grouping duplicate headlines: at least half of the words in common...
pub const MIN_SIMILARITY: f64 = 0.5;
/// ...and never fewer than this many shared words, so two short generic headlines cannot pair up.
pub const MIN_SHARED: usize = 3;

/// "Headline | Outlet" or "Headline – Outlet" -> "Headline". Leaves long tails alone.
pub fn strip_outlet(title: &str) -> String {
    let t = title.trim();
    let cut = [" | ", " – ", " — ", " - "].iter().filter_map(|sep| t.rfind(sep).map(|i| (i, sep.len()))).max_by_key(|(i, _)| *i);
    match cut {
        Some((i, n)) if t[i + n..].chars().count() < 40 && i > 0 => t[..i].trim().to_string(),
        _ => t.to_string(),
    }
}

/// A real publisher address: http(s), and not a Google or Bing wrapper.
pub fn usable_link(link: &str) -> bool {
    let l = link.trim();
    (l.starts_with("https://") || l.starts_with("http://")) && !l.contains("news.google.com") && !l.contains("bing.com/news/apiclick")
}

/// A set of feed items that stories can be matched against.
#[derive(Default)]
pub struct Pool {
    items: Vec<(HashSet<String>, RawItem)>,
}

impl Pool {
    /// Items without a usable publisher link are dropped; they could never improve a story.
    pub fn new(items: Vec<RawItem>) -> Self {
        let items = items.into_iter().filter(|i| usable_link(&i.link)).map(|i| (tokens(&strip_outlet(&i.title)), i)).collect();
        Pool { items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The most similar item, if it clears both bars. The first one wins a tie.
    pub fn best(&self, title: &str) -> Option<&RawItem> {
        self.scan(title, 0)
    }

    /// The most similar item that also carries a snippet of at least `min_chars`: the same story as
    /// told by another outlet, used when the best match has no snippet of its own.
    pub fn best_described(&self, title: &str, min_chars: usize) -> Option<&RawItem> {
        self.scan(title, min_chars)
    }

    fn scan(&self, title: &str, min_summary: usize) -> Option<&RawItem> {
        let tk = tokens(&strip_outlet(title));
        let mut best: Option<(f64, &RawItem)> = None;
        for (ptk, item) in &self.items {
            if tk.intersection(ptk).count() < MIN_SHARED || item.summary.chars().count() < min_summary {
                continue;
            }
            let score = jaccard(&tk, ptk);
            if score >= MIN_SIMILARITY && best.is_none_or(|(b, _)| score > b) {
                best = Some((score, item));
            }
        }
        best.map(|(_, i)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn item(title: &str, link: &str, summary: &str) -> RawItem {
        RawItem { title: title.into(), link: link.into(), source: "S".into(), summary: summary.into(), published: Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap() }
    }

    #[test]
    fn matches_same_story_despite_outlet_suffix_and_wording() {
        let pool = Pool::new(vec![
            item("Cricket final tonight in Mumbai", "https://a.com/cricket", ""),
            item("RBI holds repo rate steady at 6.5% | The Hindu", "https://hindu.com/rbi", "Policy rate unchanged as inflation cools."),
        ]);
        let m = pool.best("RBI holds repo rate steady at 6.5 per cent").unwrap();
        assert_eq!(m.link, "https://hindu.com/rbi");
        assert_eq!(m.summary, "Policy rate unchanged as inflation cools.");
    }

    #[test]
    fn picks_the_closest_of_several_candidates() {
        let pool = Pool::new(vec![
            item("Solar tender opens in Gujarat for 500 MW", "https://a.com/loose", ""),
            item("Solar tender opens in Gujarat for 500 MW with storage", "https://a.com/close", ""),
        ]);
        assert_eq!(pool.best("Solar tender opens in Gujarat for 500 MW with storage").unwrap().link, "https://a.com/close");
    }

    #[test]
    fn described_match_borrows_a_snippet_from_another_outlet() {
        let pool = Pool::new(vec![
            item("Port volumes hit a record high this month", "https://a.com/bare", ""),
            item("Port volumes hit a record high this month, ministry says", "https://b.com/told", "Container volumes at major ports reached a record in November."),
            item("Weather turns cold across the north this week", "https://c.com/other", "A long snippet about something else entirely, not related at all."),
        ]);
        let t = "Port volumes hit a record high this month";
        assert_eq!(pool.best(t).unwrap().link, "https://a.com/bare");
        assert_eq!(pool.best_described(t, 40).unwrap().link, "https://b.com/told");
        assert!(pool.best_described("Weather turns cold across the north", 200).is_none());
    }

    #[test]
    fn rejects_unrelated_and_short_generic_titles() {
        let pool = Pool::new(vec![item("Rate cut hopes rise", "https://a.com/1", ""), item("Monsoon boosts kharif sowing", "https://a.com/2", "")]);
        assert!(pool.best("Cricket final tonight").is_none());
        let tiny = Pool::new(vec![item("Oil prices fall", "https://a.com/3", "")]);
        assert!(tiny.best("Oil prices rise").is_none());
        assert!(Pool::default().best("Anything at all here").is_none());
    }

    #[test]
    fn drops_wrapped_and_non_http_links() {
        let pool = Pool::new(vec![
            item("Budget lifts capital spending sharply", "https://news.google.com/rss/articles/XYZ", ""),
            item("Budget lifts capital spending sharply", "http://www.bing.com/news/apiclick.aspx?x=1", ""),
            item("Budget lifts capital spending sharply", "javascript:alert(1)", ""),
        ]);
        assert!(pool.is_empty());
        assert!(usable_link("https://example.com/a") && !usable_link("ftp://example.com/a"));
    }

    #[test]
    fn strips_outlet_tails_only_when_short() {
        assert_eq!(strip_outlet("Markets rally | Mint"), "Markets rally");
        assert_eq!(strip_outlet("Markets rally – Reuters"), "Markets rally");
        assert_eq!(strip_outlet("Plain headline"), "Plain headline");
        let long_tail = "Part one | this tail is far too long to be an outlet name at all ok";
        assert_eq!(strip_outlet(long_tail), long_tail);
    }
}
