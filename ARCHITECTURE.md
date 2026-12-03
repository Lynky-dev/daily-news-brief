# Architecture

Goal: an advanced, future-proof Rust project that costs nothing to run.

## Why this shape

Free always-on servers do not really exist any more (Fly.io, Heroku and Koyeb have no free tier for new users; Render's free service sleeps and wants a card; Oracle needs a card and has cut its allowance). So nothing here needs a server running all day.

- **Daily job (free):** GitHub Actions runs the Rust collector once a day.
- **Site (free):** GitHub Pages serves static files.
- **Search and trends (free, no server):** the same Rust engine is compiled to WebAssembly and runs inside the visitor's browser over the saved history.
- **Upgrade path:** the engine is a library, so an Axum web server can sit on top of it later if a server is ever wanted. No rewrite.

## Layout

| Part | What it does | Status |
|---|---|---|
| `crates/core` | Parse RSS, merge duplicate stories, mood. No network or files, so it also builds for the browser. | Built, 8 tests |
| `crates/ingest` | Daily collector. Writes `docs/data/news.json`. Output checked identical to the old Python script on 208 sample stories. | Built |
| History and trends | Keep every day in an archive and compute rising and falling topics. | Next |
| `crates/engine-wasm` | Search over all past days and trends, in the browser. | Next |
| `web/` | TypeScript front end (Vite) using the WASM engine, keeping the current design and four styles. | Next |

The old Python collector and workflow stay in place until the Rust collector has run once on GitHub.
