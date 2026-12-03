use crate::model::RawItem;
use crate::text::{clean, split_source};
use chrono::{DateTime, Utc};

fn child_text(node: roxmltree::Node, name: &str) -> Option<String> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .map(|c| c.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>())
}

/// Parse one RSS document into raw items. Items without a title or link are skipped.
pub fn parse_feed(xml: &[u8]) -> Result<Vec<RawItem>, String> {
    let text = String::from_utf8_lossy(xml);
    let doc = roxmltree::Document::parse(&text).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for it in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "item") {
        let title = clean(&child_text(it, "title").unwrap_or_default());
        let link = child_text(it, "link").unwrap_or_default().trim().to_string();
        if title.is_empty() || link.is_empty() {
            continue;
        }
        let source = clean(&child_text(it, "source").unwrap_or_default());
        let (title, source) = split_source(&title, &source);
        let mut desc = clean(&child_text(it, "description").unwrap_or_default());
        let head: String = title.to_lowercase().chars().take(40).collect();
        if desc.to_lowercase().starts_with(&head) || desc.chars().count() < 25 {
            desc.clear();
        }
        let published = child_text(it, "pubDate")
            .and_then(|d| DateTime::parse_from_rfc2822(d.trim()).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);
        items.push(RawItem {
            title,
            link,
            source: if source.is_empty() { "News".into() } else { source },
            summary: desc.chars().take(260).collect(),
            published,
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?><rss><channel>
<item><title>Rates held steady - Mint</title><link>https://e.com/1</link>
<description>&lt;a href="x"&gt;Rates held steady&lt;/a&gt;&amp;nbsp;&amp;nbsp;Mint</description>
<pubDate>Mon, 30 Nov 2026 13:22:05 GMT</pubDate><source url="https://mint">Mint</source></item>
<item><title></title><link>https://e.com/2</link></item>
<item><title>Solar capacity doubles</title><link> https://e.com/3 </link>
<description>India added record solar capacity this quarter, officials said on Monday.</description>
<pubDate>Mon, 30 Nov 2026 10:00:00 +0530</pubDate></item>
</channel></rss>"#;

    #[test]
    fn parses_items_and_skips_empty() {
        let items = parse_feed(XML.as_bytes()).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Rates held steady");
        assert_eq!(items[0].source, "Mint");
        assert_eq!(items[0].summary, "");
        assert_eq!(items[0].published.to_rfc3339(), "2026-11-30T13:22:05+00:00");
        assert_eq!(items[1].link, "https://e.com/3");
        assert_eq!(items[1].source, "News");
        assert!(items[1].summary.starts_with("India added record"));
        assert_eq!(items[1].published.to_rfc3339(), "2026-11-30T04:30:00+00:00");
    }
    #[test]
    fn bad_xml_is_an_error() {
        assert!(parse_feed(b"<rss><item>").is_err());
    }
}
