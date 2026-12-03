use crate::model::{RawItem, Story};
use crate::text::tokens;
use std::collections::{BTreeSet, HashSet};

struct Group {
    item: RawItem,
    tk: HashSet<String>,
    outlets: BTreeSet<String>,
}

/// Word-overlap score between two headlines' word sets: shared words / all words, from 0 to 1.
pub fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    a.intersection(b).count() as f64 / a.union(b).count().max(1) as f64
}

/// Group near-identical headlines (word overlap >= 50%). The number of outlets
/// covering a story drives the ranking, then recency.
pub fn merge_duplicates(items: Vec<RawItem>) -> Vec<Story> {
    let mut sorted = items;
    sorted.sort_by(|a, b| b.published.cmp(&a.published));
    let mut groups: Vec<Group> = Vec::new();
    for it in sorted {
        let tk = tokens(&it.title);
        let mut merged = false;
        for g in groups.iter_mut() {
            if jaccard(&tk, &g.tk) >= 0.5 {
                g.outlets.insert(it.source.clone());
                merged = true;
                break;
            }
        }
        if !merged {
            let mut outlets = BTreeSet::new();
            outlets.insert(it.source.clone());
            groups.push(Group { item: it, tk, outlets });
        }
    }
    let mut out: Vec<(Story, chrono::DateTime<chrono::Utc>)> = groups
        .into_iter()
        .map(|g| {
            let also: Vec<String> = g.outlets.iter().filter(|o| **o != g.item.source).take(3).cloned().collect();
            let story = Story {
                title: g.item.title.clone(),
                link: g.item.link.clone(),
                source: g.item.source.clone(),
                summary: g.item.summary.clone(),
                description: String::new(),
                published: g.item.published.to_rfc3339(),
                outlets: g.outlets.len() as u32,
                also_covered_by: also,
                sentiment: String::new(),
            };
            (story, g.item.published)
        })
        .collect();
    out.sort_by(|a, b| (b.0.outlets, b.1).cmp(&(a.0.outlets, a.1)));
    out.into_iter().map(|(s, _)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn raw(title: &str, source: &str, hour: u32) -> RawItem {
        RawItem {
            title: title.into(),
            link: format!("https://e.com/{source}/{hour}"),
            source: source.into(),
            summary: String::new(),
            published: Utc.with_ymd_and_hms(2026, 12, 1, hour, 0, 0).unwrap(),
        }
    }

    #[test]
    fn groups_same_story_and_ranks_by_outlets() {
        let out = merge_duplicates(vec![
            raw("Reserve Bank holds repo rate steady", "Mint", 8),
            raw("Reserve Bank holds repo rate steady again", "Hindu", 9),
            raw("Reserve Bank holds repo rate", "Reuters", 7),
            raw("Monsoon boosts kharif sowing across states", "ET", 10),
        ]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].outlets, 3);
        assert_eq!(out[0].source, "Hindu");
        assert_eq!(out[0].also_covered_by, vec!["Mint".to_string(), "Reuters".to_string()]);
        assert_eq!(out[1].outlets, 1);
    }
    #[test]
    fn unrelated_stories_stay_separate() {
        let out = merge_duplicates(vec![raw("Solar tender opens", "A", 1), raw("Cricket final tonight", "B", 2)]);
        assert_eq!(out.len(), 2);
    }
}
