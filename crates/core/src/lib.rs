//! Shared news engine. No network and no file access in here, so the same code
//! runs natively (daily ingest) and in the browser (WebAssembly).

pub mod dedupe;
pub mod matching;
pub mod model;
pub mod preview;
pub mod rss;
pub mod text;
pub mod trending;

pub use model::{Feed, NewsFile, SectorOut, Story};
