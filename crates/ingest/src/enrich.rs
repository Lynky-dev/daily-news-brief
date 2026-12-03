//! Adds a short description to each kept story and swaps Google News redirect links for the real
//! article address. Runs in parallel with hard time limits. Any failure just leaves a story as it was.

use briefing_core::preview::{
    batchexecute_body, decode_google_article_id, extract_description, extract_sig_ts, google_article_id, parse_batchexecute,
};
use briefing_core::matching::{usable_link, Pool};
use briefing_core::model::RawItem;
use briefing_core::preview::{shorten, MAX_DESC};
use briefing_core::rss::parse_feed;
use briefing_core::{NewsFile, Story};
use std::{
    collections::HashMap,
    io::Read,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc, Arc, Mutex,
    },
    thread::{self, sleep},
    time::{Duration, Instant},
};

static DEBUG_LEFT: AtomicUsize = AtomicUsize::new(4);

/// Print the first few failure reasons so a bad run explains itself in the log.
fn dbg(msg: impl FnOnce() -> String) {
    if DEBUG_LEFT.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok() {
        eprintln!("enrich debug: {}", msg());
    }
}

const WORKERS: usize = 12;
const BUDGET: Duration = Duration::from_secs(150);
/// Gap between Google lookups, and how many blocks (HTTP 429) we tolerate before leaving Google alone.
const GOOGLE_GAP: Duration = Duration::from_millis(600);
const MAX_BLOCKS: usize = 6;
/// Bing is left alone after this many failed or empty answers in a row.
const MAX_BING_FAILS: usize = 8;
/// Gap between per-headline Bing lookups, and time allowed for the feed and headline stages.
const BING_GAP: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 250 });
const POOL_BUDGET: Duration = Duration::from_secs(40);
const TITLE_BUDGET: Duration = Duration::from_secs(60);
const FETCH_WORKERS: usize = 6;

/// Public RSS feeds of major outlets, read as one extra pool of real article links. A feed that is
/// missing or fails is skipped. Reuters is left out on purpose: it has no public feed any more.
pub const OUTLET_FEEDS: &[&str] = &[
    "https://www.thehindu.com/news/national/feeder/default.rss",
    "https://www.thehindu.com/business/feeder/default.rss",
    "https://www.thehindu.com/sci-tech/feeder/default.rss",
    "https://www.thehindu.com/sci-tech/health/feeder/default.rss",
    "https://www.thehindu.com/sci-tech/energy-and-environment/feeder/default.rss",
    "https://www.thehindu.com/news/international/feeder/default.rss",
    "https://www.thehindu.com/education/feeder/default.rss",
    "https://feeds.feedburner.com/ndtvnews-top-stories",
    "https://feeds.feedburner.com/ndtvnews-latest",
    "https://feeds.feedburner.com/ndtvnews-world-news",
    "https://feeds.bbci.co.uk/news/business/rss.xml",
    "https://feeds.bbci.co.uk/news/technology/rss.xml",
    "https://feeds.bbci.co.uk/news/health/rss.xml",
    "https://feeds.bbci.co.uk/news/science_and_environment/rss.xml",
    "https://feeds.bbci.co.uk/news/world/rss.xml",
    "https://feeds.bbci.co.uk/news/world/asia/india/rss.xml",
    "https://indianexpress.com/feed/",
    "https://indianexpress.com/section/business/feed/",
    "https://www.theguardian.com/business/rss",
    "https://www.theguardian.com/technology/rss",
    "https://www.theguardian.com/world/rss",
];

/// Where to look for the real link of a story that still points at Google.
#[derive(Default)]
pub struct Sources {
    /// Bing News RSS for one (sector index, region) section: tried first for that section's stories.
    pub bing_sections: Vec<((usize, String), String)>,
    /// Region -> Bing News RSS address with `{q}` where the headline goes (a search for that story).
    pub bing_title: HashMap<String, String>,
    /// Public outlet feeds, one shared pool for every story.
    pub outlet_feeds: Vec<String>,
}
const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36 daily-news-brief";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(6))).user_agent(UA).build().into()
}

fn read_capped(resp: &mut ureq::http::Response<ureq::Body>, cap: u64) -> String {
    let mut buf = Vec::new();
    let _ = resp.body_mut().as_reader().take(cap).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn get_text(a: &ureq::Agent, url: &str, cap: u64) -> Option<String> {
    let mut r = a.get(url).call().ok()?;
    Some(read_capped(&mut r, cap))
}

/// Why article pages gave no description, counted per run so the log shows what to fix.
type Outcomes = Mutex<HashMap<String, usize>>;

fn note(o: &Outcomes, what: &str) {
    *o.lock().unwrap().entry(what.to_string()).or_insert(0) += 1;
}

/// Short label for a failed request: the HTTP status, or the first words of the error.
fn why(e: &ureq::Error) -> String {
    let t = e.to_string();
    t.strip_prefix("http status: ").map(|c| format!("HTTP {c}")).unwrap_or_else(|| t.chars().take(24).collect())
}

/// Keep Google's servers happy: one lookup every 600 ms across all workers.
fn google_gate(gate: &Mutex<Instant>) {
    pace(gate, GOOGLE_GAP);
}

fn pace(gate: &Mutex<Instant>, gap: Duration) {
    let mut last = gate.lock().unwrap();
    let wait = gap.saturating_sub(last.elapsed());
    if !wait.is_zero() {
        sleep(wait);
    }
    *last = Instant::now();
}

fn resolve_google(a: &ureq::Agent, link: &str, gate: &Mutex<Instant>, blocks: &AtomicUsize) -> Option<String> {
    if let Some(u) = decode_google_article_id(link) {
        return Some(u);
    }
    if blocks.load(SeqCst) >= MAX_BLOCKS {
        return None;
    }
    let id = google_article_id(link)?;
    google_gate(gate);
    let page = match a.get(&format!("https://news.google.com/articles/{id}?hl=en-US&gl=US&ceid=US:en")).call() {
        Ok(mut r) => read_capped(&mut r, 1_500_000),
        Err(e) => {
            if e.to_string().contains("429") {
                blocks.fetch_add(1, SeqCst);
            }
            dbg(|| format!("article page request failed: {e}"));
            return None;
        }
    };
    let Some((sig, ts)) = extract_sig_ts(&page) else {
        dbg(|| format!("no signature in article page ({} bytes, has marker: {}): {:.120}", page.len(), page.contains("data-n-a-sg"), page.replace('\n', " ")));
        return None;
    };
    google_gate(gate);
    let mut r = a
        .post("https://news.google.com/_/DotsSplashUi/data/batchexecute")
        .header("Content-Type", "application/x-www-form-urlencoded;charset=UTF-8")
        .send(batchexecute_body(&id, &ts, &sig))
        .map_err(|e| {
            if e.to_string().contains("429") {
                blocks.fetch_add(1, SeqCst);
            }
            dbg(|| format!("batchexecute request failed: {e}"))
        })
        .ok()?;
    let reply = read_capped(&mut r, 200_000);
    let url = parse_batchexecute(&reply);
    if url.is_none() {
        dbg(|| format!("could not read link from reply: {:.200}", reply.replace('\n', " ")));
    }
    url
}

struct Job {
    at: (usize, String, usize),
    story: Story,
}
struct Done {
    at: (usize, String, usize),
    link: Option<String>,
    desc: Option<String>,
}

fn work(a: &ureq::Agent, job: &Job, gate: &Mutex<Instant>, blocks: &AtomicUsize, outcomes: &Outcomes) -> Done {
    let is_google = job.story.link.contains("news.google.com");
    let link = if is_google { resolve_google(a, &job.story.link, gate, blocks) } else { None };
    let page_url = link.clone().or_else(|| (!is_google).then(|| job.story.link.clone()));
    let desc = page_url.and_then(|u| match a.get(&u).call() {
        Ok(mut r) => {
            let d = extract_description(&read_capped(&mut r, 300_000), &job.story.title);
            note(outcomes, if d.is_some() { "page ok" } else { "page without usable description" });
            d
        }
        Err(e) => {
            note(outcomes, &format!("page {}", why(&e)));
            None
        }
    });
    Done { at: job.at.clone(), link, desc }
}

/// What the live site already knows: title -> (real link, description). Saves repeating work every run.
pub fn load_cache(url: &str) -> std::collections::HashMap<String, (String, String)> {
    let mut map = std::collections::HashMap::new();
    if url.is_empty() {
        return map;
    }
    let Some(text) = get_text(&agent(), url, 8_000_000) else { return map };
    let Ok(prev) = serde_json::from_str::<NewsFile>(&text) else { return map };
    for sec in prev.sectors {
        for list in sec.stories.into_values() {
            for st in list {
                if !st.link.contains("news.google.com") {
                    map.insert(st.title.to_lowercase(), (st.link, st.description));
                }
            }
        }
    }
    map
}

/// Shortest description worth showing, the same bar the page reader uses.
const MIN_DESC: usize = 40;

fn is_google(link: &str) -> bool {
    link.contains("news.google.com")
}

/// Does this story still need a real link or a description?
fn needs_work(s: &Story) -> bool {
    is_google(&s.link) || s.description.is_empty()
}

/// Take the publisher's link (only while the story still points at Google) and a snippet (only while it
/// has no description): the matched item's own, else one from another outlet on the same story.
fn adopt(st: &mut Story, item: Option<&RawItem>, donor: Option<&RawItem>) -> bool {
    let mut changed = false;
    if let (true, Some(i)) = (is_google(&st.link), item) {
        st.link = i.link.trim().to_string();
        changed = true;
    }
    if st.description.is_empty() {
        for src in [item, donor].into_iter().flatten() {
            let d = shorten(&src.summary, MAX_DESC);
            if d.chars().count() >= MIN_DESC {
                st.description = d;
                changed = true;
                break;
            }
        }
    }
    changed
}

fn fetch_feed(a: &ureq::Agent, url: &str) -> Result<Vec<RawItem>, String> {
    let mut r = a.get(url).call().map_err(|e| e.to_string())?;
    parse_feed(read_capped(&mut r, 3_000_000).as_bytes()).map_err(|e| format!("not a feed: {e}"))
}

/// Run `f` over `items` on a few threads. Stops taking new items once the time budget is spent.
fn run_all<T, R>(items: Vec<T>, workers: usize, budget: Duration, f: impl Fn(&ureq::Agent, T) -> R + Send + Sync + 'static) -> Vec<R>
where
    T: Send + 'static,
    R: Send + 'static,
{
    let queue = Arc::new(Mutex::new(items));
    let f = Arc::new(f);
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let handles: Vec<_> = (0..workers)
        .map(|_| {
            let (queue, f, tx) = (queue.clone(), f.clone(), tx.clone());
            thread::spawn(move || {
                let a = agent();
                while start.elapsed() <= budget {
                    let Some(item) = queue.lock().unwrap().pop() else { break };
                    let _ = tx.send(f(&a, item));
                }
            })
        })
        .collect();
    drop(tx);
    let out: Vec<R> = rx.into_iter().collect();
    for h in handles {
        let _ = h.join();
    }
    out
}

type At = (usize, String, usize);

/// Every story that still needs a link or a description: where it is, and its headline.
fn needing_work(file: &NewsFile) -> Vec<(At, String)> {
    let mut v = Vec::new();
    for (si, sec) in file.sectors.iter().enumerate() {
        for (rid, list) in &sec.stories {
            for (i, s) in list.iter().enumerate().filter(|(_, s)| needs_work(s)) {
                v.push(((si, rid.clone(), i), s.title.clone()));
            }
        }
    }
    v
}

fn story_mut<'a>(file: &'a mut NewsFile, at: &At) -> Option<&'a mut Story> {
    file.sectors.get_mut(at.0)?.stories.get_mut(&at.1)?.get_mut(at.2)
}

#[derive(Default)]
struct Tally {
    reused: usize,
    bing_section: usize,
    other_feed: usize,
    bing_title: usize,
    searches: usize,
    searches_empty: usize,
    retries_helped: usize,
    google_links: usize,
    google_descs: usize,
    summary_descs: usize,
    feeds_ok: usize,
    feeds_total: usize,
}

/// Stage 2: match stories that still need a link or description against the Bing section feeds and the outlet feeds.
fn match_from_feeds(file: &mut NewsFile, sources: &Sources, tally: &mut Tally, bing_fails: &AtomicUsize) {
    let jobs: Vec<(Option<(usize, String)>, String)> = sources
        .bing_sections
        .iter()
        .map(|(k, u)| (Some(k.clone()), u.clone()))
        .chain(sources.outlet_feeds.iter().map(|u| (None, u.clone())))
        .collect();
    tally.feeds_total = jobs.len();
    if jobs.is_empty() {
        return;
    }
    let results = run_all(jobs, FETCH_WORKERS, POOL_BUDGET, |a, (k, u)| {
        let r = fetch_feed(a, &u);
        (k, u, r)
    });
    let mut by_section: HashMap<(usize, String), Vec<RawItem>> = HashMap::new();
    let mut shared = Vec::new();
    let mut failed = Vec::new();
    for (key, url, res) in results {
        match res {
            Ok(items) if !items.is_empty() => {
                tally.feeds_ok += 1;
                if key.is_some() {
                    bing_fails.store(0, SeqCst);
                }
                shared.extend(items.iter().cloned());
                if let Some(k) = key {
                    by_section.entry(k).or_default().extend(items);
                }
            }
            other => {
                if key.is_some() {
                    bing_fails.fetch_add(1, SeqCst);
                }
                let why = other.err().unwrap_or_else(|| "no items".into());
                failed.push(format!("{} ({why})", url.split('/').nth(2).unwrap_or(&url)));
            }
        }
    }
    if !failed.is_empty() {
        eprintln!("enrich: feeds that gave nothing: {}", failed.join("; "));
    }
    let sections: HashMap<(usize, String), Pool> = by_section.into_iter().map(|(k, v)| (k, Pool::new(v))).collect();
    let shared = Pool::new(shared);
    for (si, sec) in file.sectors.iter_mut().enumerate() {
        for (rid, list) in sec.stories.iter_mut() {
            let section = sections.get(&(si, rid.clone()));
            for s in list.iter_mut() {
                // The story's own section feed first, then the shared pool of everything else.
                for (pool, in_section) in [(section, true), (Some(&shared), false)] {
                    let Some(p) = pool.filter(|_| needs_work(s)) else { continue };
                    let title = s.title.clone();
                    if adopt(s, p.best(&title), p.best_described(&title, MIN_DESC)) {
                        if in_section {
                            tally.bing_section += 1;
                        } else {
                            tally.other_feed += 1;
                        }
                    }
                }
            }
        }
    }
}

/// Stage 3: search Bing News for the headline of each story that still needs a link or description.
fn match_by_headline(file: &mut NewsFile, sources: &Sources, tally: &mut Tally, bing_fails: &Arc<AtomicUsize>) {
    let jobs: Vec<(At, String, String)> = needing_work(file)
        .into_iter()
        .filter_map(|(at, title)| sources.bing_title.get(&at.1).map(|tpl| (at, title, tpl.clone())))
        .collect();
    if jobs.is_empty() || bing_fails.load(SeqCst) >= MAX_BING_FAILS {
        return;
    }
    let gate = Mutex::new(Instant::now() - Duration::from_secs(1));
    let fails = bing_fails.clone();
    let results = run_all(jobs, FETCH_WORKERS, TITLE_BUDGET, move |a, (at, title, tpl)| {
        if fails.load(SeqCst) >= MAX_BING_FAILS {
            return (at, None, None, Probe::Skipped);
        }
        let ask = |q: &str| {
            pace(&gate, BING_GAP);
            let enc: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
            fetch_feed(a, &tpl.replace("{q}", &enc))
        };
        let mut probe = Probe::Answered;
        let mut res = ask(&title);
        if matches!(&res, Ok(v) if v.is_empty()) && !fails_maxed(&fails) {
            // An empty answer to a long exact headline: try once with just its first words.
            probe = Probe::Retried;
            res = ask(&title.split_whitespace().take(8).collect::<Vec<_>>().join(" "));
        }
        match res {
            Ok(items) if !items.is_empty() => {
                fails.store(0, SeqCst);
                let pool = Pool::new(items);
                (at, pool.best(&title).cloned(), pool.best_described(&title, MIN_DESC).cloned(), probe)
            }
            other => {
                fails.fetch_add(1, SeqCst);
                dbg(|| format!("Bing headline search gave nothing: {}", other.err().unwrap_or_else(|| "no items".into())));
                (at, None, None, if matches!(probe, Probe::Retried) { Probe::RetriedEmpty } else { Probe::Empty })
            }
        }
    });
    for (at, item, donor, probe) in results {
        tally.searches += usize::from(!matches!(probe, Probe::Skipped));
        tally.searches_empty += usize::from(matches!(probe, Probe::Empty | Probe::RetriedEmpty));
        if let Some(s) = story_mut(file, &at) {
            if adopt(s, item.as_ref(), donor.as_ref()) {
                tally.bing_title += 1;
                tally.retries_helped += usize::from(matches!(probe, Probe::Retried));
            }
        }
    }
}

fn fails_maxed(f: &AtomicUsize) -> bool {
    f.load(SeqCst) >= MAX_BING_FAILS
}

/// How a headline search went, for the log.
enum Probe {
    Skipped,
    Answered,
    Retried,
    Empty,
    RetriedEmpty,
}

pub fn enrich(file: &mut NewsFile, cache: &HashMap<String, (String, String)>, sources: &Sources) {
    let start = Instant::now();
    let mut tally = Tally::default();
    let total: usize = file.sectors.iter().map(|s| s.stories.values().map(Vec::len).sum::<usize>()).sum();

    // 1. Reuse what the live site already worked out.
    for sec in file.sectors.iter_mut() {
        for list in sec.stories.values_mut() {
            for st in list.iter_mut().filter(|s| is_google(&s.link)) {
                if let Some((l, d)) = cache.get(&st.title.to_lowercase()) {
                    st.link = l.clone();
                    st.description = d.clone();
                    tally.reused += 1;
                }
            }
        }
    }

    // 2 and 3. Real links from Bing and outlet feeds. Plain feeds first, then one search per leftover.
    let bing_fails = Arc::new(AtomicUsize::new(0));
    if !needing_work(file).is_empty() {
        match_from_feeds(file, sources, &mut tally, &bing_fails);
        match_by_headline(file, sources, &mut tally, &bing_fails);
    }

    // 4. Whatever is left: ask Google (slow, rate limited), and read descriptions from article pages.
    let mut jobs = Vec::new();
    for (si, sec) in file.sectors.iter().enumerate() {
        for (rid, list) in &sec.stories {
            for (i, s) in list.iter().enumerate() {
                if s.description.is_empty() || is_google(&s.link) {
                    jobs.push(Job { at: (si, rid.clone(), i), story: s.clone() });
                }
            }
        }
    }
    let queue = Arc::new(Mutex::new(jobs));
    let gate = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let blocks = Arc::new(AtomicUsize::new(0));
    let outcomes = Arc::new(Outcomes::default());
    let (tx, rx) = mpsc::channel::<Done>();
    let stage = Instant::now();
    let handles: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (queue, gate, blocks, outcomes, tx) = (queue.clone(), gate.clone(), blocks.clone(), outcomes.clone(), tx.clone());
            thread::spawn(move || {
                let a = agent();
                while stage.elapsed() <= BUDGET {
                    let Some(job) = queue.lock().unwrap().pop() else { break };
                    let _ = tx.send(work(&a, &job, &gate, &blocks, &outcomes));
                }
            })
        })
        .collect();
    drop(tx);
    for d in rx {
        if let Some(s) = story_mut(file, &d.at) {
            if let Some(l) = d.link.filter(|l| usable_link(l)) {
                s.link = l;
                tally.google_links += 1;
            }
            if let Some(t) = d.desc {
                s.description = t;
                tally.google_descs += 1;
            }
        }
    }
    for h in handles {
        let _ = h.join();
    }

    // 5. A feed snippet is better than no description at all.
    for sec in file.sectors.iter_mut() {
        for list in sec.stories.values_mut() {
            for s in list.iter_mut().filter(|s| s.description.is_empty() && !is_google(&s.link)) {
                let d = shorten(&s.summary, MAX_DESC);
                if d.chars().count() >= MIN_DESC {
                    s.description = d;
                    tally.summary_descs += 1;
                }
            }
        }
    }

    let (mut real, mut described) = (0usize, 0usize);
    let mut bare: HashMap<String, usize> = HashMap::new();
    for sec in &file.sectors {
        for s in sec.stories.values().flatten() {
            real += usize::from(!is_google(&s.link));
            described += usize::from(!s.description.is_empty());
            if s.description.is_empty() {
                let host = s.link.split('/').nth(2).unwrap_or("?").trim_start_matches("www.").to_string();
                *bare.entry(host).or_insert(0) += 1;
            }
        }
    }
    let top = |m: &HashMap<String, usize>, n: usize| {
        let mut v: Vec<_> = m.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.into_iter().take(n).map(|(k, c)| format!("{k} {c}")).collect::<Vec<_>>().join(", ")
    };
    eprintln!("enrich: page reads: {}; still without description: {}", top(&outcomes.lock().unwrap(), 8), top(&bare, 8));
    println!(
        "enrich: reused {}/{total} from live site; newly filled {} (Bing section feeds {}, other feeds {}, Bing headline search {} of {} searches, {} empty, {} saved by retry, Google {}); real links {real}/{total}; described {described}/{total} (page {}, feed snippet {}); feeds ok {}/{}; {:.0}s",
        tally.reused,
        tally.bing_section + tally.other_feed + tally.bing_title + tally.google_links,
        tally.bing_section,
        tally.other_feed,
        tally.bing_title,
        tally.searches,
        tally.searches_empty,
        tally.retries_helped,
        tally.google_links,
        tally.google_descs,
        tally.summary_descs,
        tally.feeds_ok,
        tally.feeds_total,
        start.elapsed().as_secs_f32()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use briefing_core::SectorOut;
    use indexmap::IndexMap;
    use std::io::Write;
    use std::net::TcpListener;

    /// A tiny local web server: path (query ignored) -> body. Returns its address and a request counter.
    fn serve(pages: Vec<(&str, String)>) -> (String, Arc<AtomicUsize>) {
        let pages: Vec<(String, String)> = pages.into_iter().map(|(p, b)| (p.to_string(), b)).collect();
        let hits = Arc::new(AtomicUsize::new(0));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let counter = hits.clone();
        thread::spawn(move || {
            for stream in l.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                counter.fetch_add(1, SeqCst);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
                let resp = match pages.iter().find(|(p, _)| *p == path) {
                    Some((_, b)) => format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (format!("http://{addr}"), hits)
    }

    fn rss(items: &[(&str, &str, &str)]) -> String {
        let body: String = items.iter().map(|(t, l, d)| format!("<item><title>{t}</title><link>{l}</link><description>{d}</description><pubDate>Thu, 03 Dec 2026 08:00:00 GMT</pubDate></item>")).collect();
        format!("<?xml version=\"1.0\"?><rss><channel>{body}</channel></rss>")
    }

    fn story(title: &str, link: String) -> Story {
        Story { title: title.into(), link, source: "T".into(), summary: String::new(), description: String::new(), published: "2026-12-03T00:00:00+00:00".into(), outlets: 1, also_covered_by: vec![], sentiment: String::new() }
    }

    fn google(id: &str) -> String {
        format!("https://news.google.com/rss/articles/{id}?oc=5")
    }

    fn file_with(india: Vec<Story>, world: Vec<Story>) -> NewsFile {
        let mut stories = IndexMap::new();
        stories.insert("india".to_string(), india);
        stories.insert("world".to_string(), world);
        NewsFile { generated_at: String::new(), offline_sample: false, regions: IndexMap::new(), sectors: vec![SectorOut { id: "e".into(), name: "E".into(), stories }] }
    }

    #[test]
    fn adds_descriptions_and_survives_failures() {
        let (base, _) = serve(vec![
            ("/good", r#"<meta property="og:description" content="Solar capacity doubled this quarter, officials said, driven by rooftop installs.">"#.into()),
            ("/echo", r#"<meta property="og:description" content="Same as headline">"#.into()),
        ]);
        let mut file = file_with(vec![story("Solar doubles", format!("{base}/good")), story("Other", format!("{base}/missing")), story("Same as headline", format!("{base}/echo"))], vec![]);
        enrich(&mut file, &Default::default(), &Sources::default());
        let l = &file.sectors[0].stories["india"];
        assert!(l[0].description.starts_with("Solar capacity doubled"));
        assert_eq!(l[1].description, "");
        assert_eq!(l[2].description, "");
        assert_eq!(l[0].link, format!("{base}/good"));
    }

    #[test]
    fn section_feed_first_then_outlet_feeds_and_bad_feeds_are_skipped() {
        let (base, _) = serve(vec![
            ("/bing-india", rss(&[("RBI holds repo rate steady at 6.5%", "https://pub.example/rbi", "The central bank kept its policy rate unchanged as inflation cooled in November.")])),
            ("/hindu", rss(&[("Monsoon boosts kharif sowing across eastern states | The Hindu", "https://hindu.example/kharif", "Sowing is ahead of last year in most of the eastern states, officials said.")])),
            ("/garbage", "<html>blocked</html>".into()),
        ]);
        let mut file = file_with(
            vec![
                story("RBI holds repo rate steady at 6.5%", google("A1")),
                story("Monsoon boosts kharif sowing across eastern states", google("A2")),
                story("Cricket final tonight in Mumbai", google("A3")),
                story("Rate hopes rise", google("A4")),
            ],
            vec![],
        );
        let sources = Sources {
            bing_sections: vec![((0, "india".into()), format!("{base}/bing-india"))],
            bing_title: HashMap::new(),
            outlet_feeds: vec![format!("{base}/hindu"), format!("{base}/gone"), format!("{base}/garbage")],
        };
        let mut t = Tally::default();
        match_from_feeds(&mut file, &sources, &mut t, &AtomicUsize::new(0));
        let l = &file.sectors[0].stories["india"];
        assert_eq!(l[0].link, "https://pub.example/rbi");
        assert!(l[0].description.starts_with("The central bank kept its policy rate"));
        assert_eq!(l[1].link, "https://hindu.example/kharif");
        assert!(l[1].description.starts_with("Sowing is ahead"));
        assert!(is_google(&l[2].link) && l[2].description.is_empty()); // no match: left for later stages
        assert!(is_google(&l[3].link)); // too few shared words to count as the same story
        assert_eq!((t.bing_section, t.other_feed, t.feeds_ok, t.feeds_total), (1, 1, 2, 4));
    }

    #[test]
    fn headline_search_matches_per_region_and_skips_regions_without_bing() {
        let (base, _) = serve(vec![("/search", rss(&[("Unrelated cricket result today", "https://x.example/c", ""), ("Solar tender opens in Gujarat for 500 MW", "https://pub.example/solar", "Bids open next week for a 500 MW solar project with storage in Gujarat.")]))]);
        let mut file = file_with(vec![story("Solar tender opens in Gujarat for 500 MW", google("B1"))], vec![story("Solar tender opens in Gujarat for 500 MW", google("B2"))]);
        let sources = Sources { bing_title: HashMap::from([("india".to_string(), format!("{base}/search?q={{q}}"))]), ..Default::default() };
        let mut t = Tally::default();
        match_by_headline(&mut file, &sources, &mut t, &Arc::new(AtomicUsize::new(0)));
        assert_eq!(file.sectors[0].stories["india"][0].link, "https://pub.example/solar");
        assert!(file.sectors[0].stories["india"][0].description.starts_with("Bids open next week"));
        assert!(is_google(&file.sectors[0].stories["world"][0].link));
        assert_eq!(t.bing_title, 1);
    }

    #[test]
    fn borrows_a_snippet_from_another_outlet_and_fills_stories_that_already_have_a_link() {
        let (base, _) = serve(vec![(
            "/search",
            rss(&[
                ("Port volumes hit a record high this month", "https://a.example/bare", ""),
                ("Port volumes hit a record high this month, ministry says", "https://b.example/told", "Container volumes at major ports reached a record in November, officials said."),
            ]),
        )]);
        let mut linked = story("Port volumes hit a record high this month", "https://own.example/ports".into());
        linked.summary = "short".into();
        let mut file = file_with(vec![story("Port volumes hit a record high this month", google("F1")), linked], vec![]);
        let sources = Sources { bing_title: HashMap::from([("india".to_string(), format!("{base}/search?q={{q}}"))]), ..Default::default() };
        let mut t = Tally::default();
        match_by_headline(&mut file, &sources, &mut t, &Arc::new(AtomicUsize::new(0)));
        let l = &file.sectors[0].stories["india"];
        // Google story: link from the best match, snippet from the outlet that had one
        assert_eq!(l[0].link, "https://a.example/bare");
        assert!(l[0].description.starts_with("Container volumes"));
        // already had a real link: keeps it, only gains a description
        assert_eq!(l[1].link, "https://own.example/ports");
        assert!(l[1].description.starts_with("Container volumes"));
        assert_eq!(t.bing_title, 2);
    }

    #[test]
    fn empty_answer_to_a_long_headline_is_retried_with_its_first_words() {
        let title = "Port volumes hit a record high this month as shipping lines add capacity at several terminals";
        let feed = rss(&[(title, "https://pub.example/ports", "Container volumes at major ports reached a record in November, officials said.")]);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
                // Long queries get an empty feed, short ones the real one.
                let body = if line.len() > 80 { rss(&[]) } else { feed.clone() };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        let mut file = file_with(vec![story(title, google("G1"))], vec![]);
        let sources = Sources { bing_title: HashMap::from([("india".to_string(), format!("{base}/search?q={{q}}"))]), ..Default::default() };
        let mut t = Tally::default();
        match_by_headline(&mut file, &sources, &mut t, &Arc::new(AtomicUsize::new(0)));
        assert_eq!(file.sectors[0].stories["india"][0].link, "https://pub.example/ports");
        assert_eq!((t.searches, t.searches_empty, t.retries_helped, t.bing_title), (1, 0, 1, 1));
    }

    #[test]
    fn headline_search_stops_after_repeated_failures() {
        let (base, hits) = serve(vec![]); // every request is a 404
        let many: Vec<Story> = (0..60).map(|i| story(&format!("Distinct headline number {i} about something"), google(&format!("C{i}")))).collect();
        let mut file = file_with(many, vec![]);
        let sources = Sources { bing_title: HashMap::from([("india".to_string(), format!("{base}/search?q={{q}}"))]), ..Default::default() };
        let mut t = Tally::default();
        match_by_headline(&mut file, &sources, &mut t, &Arc::new(AtomicUsize::new(0)));
        let n = hits.load(SeqCst);
        assert!((MAX_BING_FAILS..=MAX_BING_FAILS + FETCH_WORKERS).contains(&n), "asked Bing {n} times");
        assert_eq!(t.bing_title, 0);
        // already marked as blocked: no request at all
        let before = hits.load(SeqCst);
        match_by_headline(&mut file, &sources, &mut t, &Arc::new(AtomicUsize::new(MAX_BING_FAILS)));
        assert_eq!(hits.load(SeqCst), before);
    }

    #[test]
    fn full_run_uses_feeds_then_page_then_snippet_without_touching_google() {
        // The article page is served separately so the feed can point at it.
        let (pages, _) = serve(vec![("/page", r#"<meta property="og:description" content="Crude steel production rose eight percent as road and rail projects absorbed more supply.">"#.into())]);
        let (feeds, _) = serve(vec![
            ("/bing-india", rss(&[("Steel output climbs on infrastructure demand", &format!("{pages}/page"), "")])),
            ("/search", rss(&[("Port volumes hit a record high this month", "https://pub.example/ports", "Container volumes at major ports reached a record in November, the shipping ministry said.")])),
        ]);
        let mut file = file_with(vec![story("Steel output climbs on infrastructure demand", google("D1")), story("Port volumes hit a record high this month", google("D2"))], vec![]);
        let sources = Sources {
            bing_sections: vec![((0, "india".into()), format!("{feeds}/bing-india"))],
            bing_title: HashMap::from([("india".to_string(), format!("{feeds}/search?q={{q}}"))]),
            outlet_feeds: vec![],
        };
        enrich(&mut file, &Default::default(), &sources);
        let l = &file.sectors[0].stories["india"];
        // found in the section feed (no snippet there), so the description comes from the article page
        assert_eq!(l[0].link, format!("{pages}/page"));
        assert!(l[0].description.starts_with("Crude steel production rose"));
        // not in the section feed, found by headline search, snippet used as the description
        assert_eq!(l[1].link, "https://pub.example/ports");
        assert!(l[1].description.starts_with("Container volumes"));
    }

    #[test]
    fn reuse_from_live_site_skips_every_lookup() {
        let (base, hits) = serve(vec![]);
        let mut file = file_with(vec![story("Power demand peaks", google("E1"))], vec![]);
        let cache = HashMap::from([("power demand peaks".to_string(), ("https://pub.example/power".to_string(), "Peak demand hit a new high in the first week of December.".to_string()))]);
        let sources = Sources { bing_sections: vec![((0, "india".into()), format!("{base}/bing"))], ..Default::default() };
        enrich(&mut file, &cache, &sources);
        let s = &file.sectors[0].stories["india"][0];
        assert_eq!((s.link.as_str(), s.description.as_str()), ("https://pub.example/power", "Peak demand hit a new high in the first week of December."));
        assert_eq!(hits.load(SeqCst), 0);
    }
}
