//! Daily news collector. Live: fetches Google News RSS per sector and region.
//! Offline: reads <sector>_<region>.xml from a folder (for tests).

mod enrich;

use briefing_core::{
    dedupe::merge_duplicates,
    rss::parse_feed,
    text::sentiment,
    trending::{parse_bluesky_topics, parse_google_trends_rss, parse_mastodon_links, TrendGroup, TrendItem, TrendingFile},
    NewsFile, SectorOut,
};
use chrono::{FixedOffset, Utc};
use clap::Parser;
use indexmap::IndexMap;
use serde::Deserialize;
use std::{fs, path::PathBuf, process::ExitCode, thread::sleep, time::Duration};

#[derive(Parser)]
#[command(about = "Build docs/data/news.json from free news feeds")]
struct Args {
    /// Folder of <sector>_<region>.xml files (skips the network)
    #[arg(long)]
    offline: Option<PathBuf>,
    #[arg(long, default_value = "docs/data/news.json")]
    out: PathBuf,
    #[arg(long, default_value = "scripts/sectors.json")]
    config: PathBuf,
    /// Address of the currently published news.json, used to reuse earlier previews. Optional.
    #[arg(long, default_value = "")]
    previous_url: String,
    #[arg(long, default_value = "docs/data/trending.json")]
    trending_out: PathBuf,
}

#[derive(Deserialize)]
struct Config {
    stories_per_section: usize,
    regions: IndexMap<String, Region>,
    sectors: Vec<SectorCfg>,
}
#[derive(Deserialize)]
struct Region {
    label: String,
    params: String,
    #[serde(default)]
    extra: String,
    /// Bing market (e.g. en-IN) for the backup source. Empty = no backup.
    #[serde(default)]
    bing: String,
}
#[derive(Deserialize)]
struct SectorCfg {
    id: String,
    name: String,
    query: String,
}

/// Fewer than this many Google results triggers the Bing backup for that section.
const MIN_PRIMARY: usize = 3;

fn fetch(url: &str) -> Option<Vec<u8>> {
    for n in 0..3u64 {
        let res = ureq::get(url)
            .header("User-Agent", "Mozilla/5.0 (daily-news-brief)")
            .call()
            .map_err(|e| e.to_string())
            .and_then(|mut r| r.body_mut().read_to_vec().map_err(|e| e.to_string()));
        match res {
            Ok(bytes) => return Some(bytes),
            Err(e) => {
                eprintln!("  retry {} for {:.70}: {e}", n + 1, url);
                sleep(Duration::from_secs(2 * (n + 1)));
            }
        }
    }
    None
}

type Parser_ = fn(&[u8], usize) -> Result<Vec<TrendItem>, String>;

/// Free, key-less trend sources. A source that fails is skipped; it never fails the run.
fn collect_trending() -> TrendingFile {
    let sources: [(&str, &str, &str, &str, Parser_); 4] = [
        ("google-in", "Searching in India", "india", "https://trends.google.com/trending/rss?geo=IN", parse_google_trends_rss),
        ("google-us", "Searching worldwide", "world", "https://trends.google.com/trending/rss?geo=US", parse_google_trends_rss),
        ("bluesky", "Talked about on Bluesky", "all", "https://public.api.bsky.app/xrpc/app.bsky.unspecced.getTrendingTopics?limit=10", parse_bluesky_topics),
        ("mastodon", "Shared on Mastodon", "all", "https://mastodon.social/api/v1/trends/links?limit=10", parse_mastodon_links),
    ];
    let mut groups = vec![];
    for (id, label, region, url, parse) in sources {
        let items = fetch(url).map(|b| parse(&b, 8)).unwrap_or_else(|| Err("no response".into()));
        match items {
            Ok(items) if !items.is_empty() => {
                println!("trending {id:<10} {} items", items.len());
                groups.push(TrendGroup { id: id.into(), label: label.into(), region: region.into(), items });
            }
            Ok(_) => eprintln!("trending {id}: empty"),
            Err(e) => eprintln!("trending {id}: {e}"),
        }
    }
    let ist = FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
    TrendingFile { generated_at: Utc::now().with_timezone(&ist).to_rfc3339(), groups }
}

fn main() -> ExitCode {
    let args = Args::parse();
    let cfg: Config = match fs::read_to_string(&args.config).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Cannot read {}: {e}", args.config.display());
            return ExitCode::from(2);
        }
    };
    let ist = FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
    let mut file = NewsFile {
        generated_at: Utc::now().with_timezone(&ist).to_rfc3339(),
        offline_sample: args.offline.is_some(),
        regions: cfg.regions.iter().map(|(k, v)| (k.clone(), v.label.clone())).collect(),
        sectors: vec![],
    };
    let (mut total, mut failed) = (0usize, 0usize);

    for sec in &cfg.sectors {
        let mut entry = SectorOut { id: sec.id.clone(), name: sec.name.clone(), stories: IndexMap::new() };
        for (rid, reg) in &cfg.regions {
            let raw = match &args.offline {
                Some(dir) => fs::read(dir.join(format!("{}_{}.xml", sec.id, rid))).ok(),
                None => {
                    let q = format!("({}) when:1d {}", sec.query, reg.extra);
                    let enc: String = url::form_urlencoded::byte_serialize(q.trim().as_bytes()).collect();
                    fetch(&format!("https://news.google.com/rss/search?q={enc}&{}", reg.params))
                }
            };
            let mut items = match raw.map(|b| parse_feed(&b)) {
                Some(Ok(items)) => items,
                Some(Err(e)) => {
                    eprintln!("  bad XML for {}/{rid}: {e}", sec.id);
                    vec![]
                }
                None => vec![],
            };
            // Backup source: when Google gives too little, add Bing News (free, no key).
            if args.offline.is_none() && items.len() < MIN_PRIMARY && !reg.bing.is_empty() {
                let q = format!("({}) {}", sec.query, reg.extra);
                let enc: String = url::form_urlencoded::byte_serialize(q.trim().as_bytes()).collect();
                let url = format!("https://www.bing.com/news/search?q={enc}&format=rss&setmkt={}", reg.bing);
                if let Some(Ok(extra)) = fetch(&url).map(|b| parse_feed(&b)) {
                    let cutoff = Utc::now() - chrono::Duration::hours(48);
                    let extra: Vec<_> = extra.into_iter().filter(|i| i.published > cutoff).collect();
                    println!("  backup {}/{rid}: +{} from Bing", sec.id, extra.len());
                    items.extend(extra);
                }
            }
            if items.is_empty() {
                failed += 1;
            }
            let fetched = items.len();
            let mut top = merge_duplicates(items);
            top.truncate(cfg.stories_per_section);
            for s in top.iter_mut() {
                s.sentiment = sentiment(&format!("{} {}", s.title, s.summary)).to_string();
            }
            println!("{:<20} {:<6} {:>3} fetched -> {} kept", sec.name, rid, fetched, top.len());
            total += top.len();
            entry.stories.insert(rid.clone(), top);
        }
        file.sectors.push(entry);
        if args.offline.is_none() {
            sleep(Duration::from_secs(1)); // be polite to the feed server
        }
    }

    // India and World must differ. Report how many stories appear in both.
    let mut shared = 0usize;
    for sec in &file.sectors {
        let mut seen = std::collections::HashSet::new();
        for list in sec.stories.values() {
            for st in list {
                if !seen.insert(st.title.to_lowercase()) {
                    shared += 1;
                }
            }
        }
    }
    println!("overlap: {shared} stories appear in more than one region");

    // Safety net: never publish a mostly-empty site. A failed run keeps the last good deploy live.
    let sections = cfg.sectors.len() * cfg.regions.len();
    if total == 0 || (args.offline.is_none() && failed * 2 > sections) {
        eprintln!("Only {} of {sections} sections have stories; refusing to publish.", sections - failed);
        return ExitCode::FAILURE;
    }
    if args.offline.is_none() {
        let mut sources = enrich::Sources { outlet_feeds: enrich::OUTLET_FEEDS.iter().map(|u| u.to_string()).collect(), ..Default::default() };
        for (rid, reg) in cfg.regions.iter().filter(|(_, r)| !r.bing.is_empty()) {
            sources.bing_title.insert(rid.clone(), format!("https://www.bing.com/news/search?q={{q}}&format=rss&setmkt={}", reg.bing));
            for (si, sec) in cfg.sectors.iter().enumerate() {
                let q: String = url::form_urlencoded::byte_serialize(format!("({}) {}", sec.query, reg.extra).trim().as_bytes()).collect();
                sources.bing_sections.push(((si, rid.clone()), format!("https://www.bing.com/news/search?q={q}&format=rss&setmkt={}", reg.bing)));
            }
        }
        enrich::enrich(&mut file, &enrich::load_cache(&args.previous_url), &sources);
    }
    if let Some(dir) = args.out.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(&file, &mut ser).unwrap();
    if let Err(e) = fs::write(&args.out, buf) {
        eprintln!("Cannot write {}: {e}", args.out.display());
        return ExitCode::from(2);
    }
    println!("Wrote {} ({total} stories, {failed} empty sections)", args.out.display());

    if args.offline.is_none() {
        let t = collect_trending();
        if t.groups.is_empty() {
            eprintln!("No trending sources answered; the site simply hides the strip.");
        } else if let Ok(text) = serde_json::to_string(&t) {
            if let Some(dir) = args.trending_out.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(&args.trending_out, text);
            println!("Wrote {} ({} groups)", args.trending_out.display(), t.groups.len());
        }
    }
    ExitCode::SUCCESS
}
