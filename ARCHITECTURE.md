# Architecture

Goal: an advanced, future-proof Rust project that costs nothing to run.

## Why this shape

Free always-on servers do not really exist any more (Fly.io, Heroku and Koyeb have no free tier for new users; Render's free service sleeps and wants a card; Oracle needs a card and has cut its allowance). So nothing here needs a server running all day.

- **Refresh job (free):** GitHub Actions runs the Rust collector every 30 minutes and publishes straight to GitHub Pages. Nothing is committed back, so the repo holds no news history.
- **Site (free):** GitHub Pages serves static files.
- **Today only:** no history is kept. Each run replaces the previous file, and search and filters work on today's stories in the browser.
- **Upgrade path:** the engine is a library, so an Axum web server can sit on top of it later if a server is ever wanted. No rewrite.

## Layout

| Part | What it does | Status |
|---|---|---|
| `crates/core` | Parse RSS, merge duplicate stories, mood. No network or files, so it also builds for the browser. | Built, 8 tests |
| `crates/ingest` | Collector with a Bing News backup per section when Google returns too little, and a safety net that refuses to publish if more than half the sections are empty (the last good site stays live). After picking the top stories it fetches each article's own short description in parallel (time-boxed, failures ignored) and resolves Google redirect links to the real article address, so the site's story panel opens instantly and the Open source button goes straight to the publisher. Writes `docs/data/news.json` and `docs/data/trending.json` (Google Trends, Bluesky, Mastodon: free, no keys). Output checked identical to the old Python script on 208 sample stories. | Built |
| `web/` | TypeScript front end (Vite), keeping the current design and four styles. | Next |

The old Python collector and workflow stay in place until the Rust collector has run once on GitHub.
