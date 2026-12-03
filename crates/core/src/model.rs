use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// One story, in the exact shape the website reads from news.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Story {
    pub title: String,
    pub link: String,
    pub source: String,
    pub summary: String,
    /// Short description read from the article page at collection time. Empty if none.
    #[serde(default)]
    pub description: String,
    pub published: String,
    #[serde(default)]
    pub outlets: u32,
    #[serde(default)]
    pub also_covered_by: Vec<String>,
    #[serde(default)]
    pub sentiment: String,
}

/// A raw item as parsed from a feed, before grouping.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub items: Vec<RawItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawItem {
    pub title: String,
    pub link: String,
    pub source: String,
    pub summary: String,
    pub published: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectorOut {
    pub id: String,
    pub name: String,
    pub stories: IndexMap<String, Vec<Story>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsFile {
    pub generated_at: String,
    pub offline_sample: bool,
    pub regions: IndexMap<String, String>,
    pub sectors: Vec<SectorOut>,
}
