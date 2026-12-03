# Daily News Brief

A free daily news dashboard for all sectors, with an India and a World view, bookmarks and a Trending now strip.

- `docs/index.html` is the website (served by GitHub Pages from the `docs` folder).
- `scripts/fetch_news.py` collects headlines from Google News RSS (no keys, no cost).
- `.github/workflows/live.yml` runs every 30 minutes, collects news and trends, and publishes to GitHub Pages (Settings > Pages > Source: GitHub Actions). The site re-checks for fresh data every 5 minutes while open.

The first `docs/data/news.json` holds sample stories. The first real run replaces them.

## Working on the site

```
cd web
npm install
npm test          # unit tests
npm run build     # type-checks, then builds into ../docs (keeps docs/data)
```

The Rust collector lives in `crates/` (`cargo test`, `cargo run -p briefing-ingest -- --help`).
