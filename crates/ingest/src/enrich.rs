//! Adds a short description to each kept story and swaps Google News redirect links for the real
//! article address. Runs in parallel with hard time limits. Any failure just leaves a story as it was.

use briefing_core::preview::{
    batchexecute_body, decode_google_article_id, extract_description, extract_sig_ts, google_article_id, parse_batchexecute,
};
use briefing_core::{NewsFile, Story};
use std::{
    io::Read,
    sync::{mpsc, Arc, Mutex},
    thread::{self, sleep},
    time::{Duration, Instant},
};

static DEBUG_LEFT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(4);

/// Print the first few failure reasons so a bad run explains itself in the log.
fn dbg(msg: impl FnOnce() -> String) {
    use std::sync::atomic::Ordering::SeqCst;
    if DEBUG_LEFT.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok() {
        eprintln!("enrich debug: {}", msg());
    }
}

const WORKERS: usize = 12;
const BUDGET: Duration = Duration::from_secs(150);
/// Gap between Google lookups, and how many blocks (HTTP 429) we tolerate before leaving Google alone.
const GOOGLE_GAP: Duration = Duration::from_millis(600);
const MAX_BLOCKS: usize = 6;
static BLOCKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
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

/// Keep Google's servers happy: one lookup every 600 ms across all workers.
fn google_gate(gate: &Mutex<Instant>) {
    let mut last = gate.lock().unwrap();
    let wait = GOOGLE_GAP.saturating_sub(last.elapsed());
    if !wait.is_zero() {
        sleep(wait);
    }
    *last = Instant::now();
}

fn resolve_google(a: &ureq::Agent, link: &str, gate: &Mutex<Instant>) -> Option<String> {
    if let Some(u) = decode_google_article_id(link) {
        return Some(u);
    }
    use std::sync::atomic::Ordering::SeqCst;
    if BLOCKS.load(SeqCst) >= MAX_BLOCKS {
        return None;
    }
    let id = google_article_id(link)?;
    google_gate(gate);
    let page = match a.get(&format!("https://news.google.com/articles/{id}?hl=en-US&gl=US&ceid=US:en")).call() {
        Ok(mut r) => read_capped(&mut r, 1_500_000),
        Err(e) => {
            if e.to_string().contains("429") {
                BLOCKS.fetch_add(1, SeqCst);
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
                BLOCKS.fetch_add(1, SeqCst);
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

fn work(a: &ureq::Agent, job: &Job, gate: &Mutex<Instant>) -> Done {
    let is_google = job.story.link.contains("news.google.com");
    let link = if is_google { resolve_google(a, &job.story.link, gate) } else { None };
    let page_url = link.clone().or_else(|| (!is_google).then(|| job.story.link.clone()));
    let desc = page_url.and_then(|u| get_text(a, &u, 300_000)).and_then(|h| extract_description(&h, &job.story.title));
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

pub fn enrich(file: &mut NewsFile, cache: &std::collections::HashMap<String, (String, String)>) {
    let mut reused = 0usize;
    for sec in file.sectors.iter_mut() {
        for list in sec.stories.values_mut() {
            for st in list.iter_mut() {
                if let Some((l, d)) = cache.get(&st.title.to_lowercase()) {
                    if st.link.contains("news.google.com") {
                        st.link = l.clone();
                        st.description = d.clone();
                        reused += 1;
                    }
                }
            }
        }
    }
    let mut jobs = Vec::new();
    for (si, sec) in file.sectors.iter().enumerate() {
        for (rid, list) in &sec.stories {
            for (i, s) in list.iter().enumerate() {
                if !s.description.is_empty() && !s.link.contains("news.google.com") {
                    continue; // already done (reused from the live site)
                }
                jobs.push(Job { at: (si, rid.clone(), i), story: s.clone() });
            }
        }
    }
    let total = jobs.len();
    let queue = Arc::new(Mutex::new(jobs));
    let gate = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    let (tx, rx) = mpsc::channel::<Done>();
    let start = Instant::now();
    let handles: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (queue, gate, tx) = (queue.clone(), gate.clone(), tx.clone());
            thread::spawn(move || {
                let a = agent();
                loop {
                    if start.elapsed() > BUDGET {
                        break;
                    }
                    let Some(job) = queue.lock().unwrap().pop() else { break };
                    let _ = tx.send(work(&a, &job, &gate));
                }
            })
        })
        .collect();
    drop(tx);
    let (mut resolved, mut described) = (0usize, 0usize);
    for d in rx {
        let (si, rid, i) = d.at;
        if let Some(s) = file.sectors[si].stories.get_mut(&rid).and_then(|l| l.get_mut(i)) {
            if let Some(l) = d.link {
                s.link = l;
                resolved += 1;
            }
            if let Some(t) = d.desc {
                s.description = t;
                described += 1;
            }
        }
    }
    for h in handles {
        let _ = h.join();
    }
    println!("enrich: {reused} reused from live site; {resolved}/{total} new links resolved, {described}/{total} new descriptions, {:.0}s", start.elapsed().as_secs_f32());
}

#[cfg(test)]
mod tests {
    use super::*;
    use briefing_core::SectorOut;
    use indexmap::IndexMap;
    use std::io::Write;
    use std::net::TcpListener;

    fn serve(pages: Vec<(&'static str, &'static str)>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        thread::spawn(move || {
            for stream in l.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = pages.iter().find(|(p, _)| req.starts_with(&format!("GET {p} "))).map(|(_, b)| *b);
                let resp = match body {
                    Some(b) => format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    fn story(title: &str, link: String) -> Story {
        Story { title: title.into(), link, source: "T".into(), summary: String::new(), description: String::new(), published: "2026-12-03T00:00:00+00:00".into(), outlets: 1, also_covered_by: vec![], sentiment: String::new() }
    }

    #[test]
    fn adds_descriptions_and_survives_failures() {
        let base = serve(vec![("/good", r#"<meta property="og:description" content="Solar capacity doubled this quarter, officials said, driven by rooftop installs.">"#), ("/echo", r#"<meta property="og:description" content="Same as headline">"#)]);
        let mut stories = IndexMap::new();
        stories.insert("india".to_string(), vec![story("Solar doubles", format!("{base}/good")), story("Other", format!("{base}/missing")), story("Same as headline", format!("{base}/echo"))]);
        let mut file = NewsFile { generated_at: String::new(), offline_sample: false, regions: IndexMap::new(), sectors: vec![SectorOut { id: "e".into(), name: "E".into(), stories }] };
        enrich(&mut file, &Default::default());
        let l = &file.sectors[0].stories["india"];
        assert!(l[0].description.starts_with("Solar capacity doubled"));
        assert_eq!(l[1].description, "");
        assert_eq!(l[2].description, "");
        assert_eq!(l[0].link, format!("{base}/good"));
    }
}
