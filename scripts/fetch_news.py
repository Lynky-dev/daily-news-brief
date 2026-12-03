#!/usr/bin/env python3
"""Fetch daily news per sector (India + World) from free Google News RSS feeds.

Standard library only, so it runs on GitHub Actions with no installs and no cost.
Usage:
  python scripts/fetch_news.py                 # live fetch -> docs/data/news.json
  python scripts/fetch_news.py --offline DIR   # read DIR/<sector>_<region>.xml (for testing)
"""
import argparse
import html
import json
import re
import sys
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from datetime import datetime, timedelta, timezone
from email.utils import parsedate_to_datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IST = timezone(timedelta(hours=5, minutes=30))

POSITIVE = set("""surge soar rise rises gain gains growth grow record boost boosts win wins wins approve approved
approves launch launches breakthrough profit profits expand expands expansion invest invests investment
success improve improves recovery recover rally upgrade secure secures partnership milestone cure
innovation strong stronger jump jumps hike beats beat top best opens""".split())
NEGATIVE = set("""fall falls drop drops plunge plunges crash crashes loss losses cut cuts layoff layoffs
ban bans fraud scam probe probes lawsuit sue sues recall warn warns warning risk risks crisis fear fears
decline declines slump shortage strike attack hack breach fail fails failure delay delays fine fined
collapse deficit threat threatens conflict war shut shutdown inflation default slowdown weak weaker""".split())
STOP = set("the a an of in on for to and or at by with as is are be from after over new says say".split())


def clean(text):
    text = html.unescape(re.sub(r"<[^>]+>", " ", text or ""))
    return re.sub(r"\s+", " ", text).strip()


def split_source(title, source):
    """Google News titles look like 'Headline - Outlet'."""
    if " - " in title:
        head, tail = title.rsplit(" - ", 1)
        if len(tail) < 40:
            return head.strip(), source or tail.strip()
    return title.strip(), source


def tokens(title):
    return {w for w in re.findall(r"[a-z0-9]+", title.lower()) if w not in STOP and len(w) > 2}


def sentiment(text):
    words = re.findall(r"[a-z]+", text.lower())
    pos = sum(w in POSITIVE for w in words)
    neg = sum(w in NEGATIVE for w in words)
    if pos > neg:
        return "positive"
    if neg > pos:
        return "negative"
    return "neutral"


def parse_feed(xml_bytes):
    items = []
    root = ET.fromstring(xml_bytes)
    for it in root.iter("item"):
        title = clean(it.findtext("title"))
        link = (it.findtext("link") or "").strip()
        if not title or not link:
            continue
        src_el = it.find("source")
        source = clean(src_el.text) if src_el is not None and src_el.text else ""
        title, source = split_source(title, source)
        desc = clean(it.findtext("description"))
        # Google News descriptions repeat the headline + outlet; drop that so we don't show it twice
        if desc.lower().startswith(title.lower()[:40]) or len(desc) < 25:
            desc = ""
        try:
            when = parsedate_to_datetime(it.findtext("pubDate")).astimezone(timezone.utc)
        except Exception:
            when = datetime.now(timezone.utc)
        items.append({"title": title, "link": link, "source": source or "News", "summary": desc[:260],
                      "published": when.isoformat()})
    return items


def merge_duplicates(items):
    """Group near-identical headlines; the number of outlets covering a story drives ranking."""
    groups = []
    for it in sorted(items, key=lambda x: x["published"], reverse=True):
        tk = tokens(it["title"])
        for g in groups:
            inter = len(tk & g["tk"])
            union = len(tk | g["tk"]) or 1
            if inter / union >= 0.5:
                g["outlets"].add(it["source"])
                break
        else:
            groups.append({"item": it, "tk": tk, "outlets": {it["source"]}})
    out = []
    for g in groups:
        it = dict(g["item"])
        it["outlets"] = len(g["outlets"])
        it["also_covered_by"] = sorted(g["outlets"] - {it["source"]})[:3]
        out.append(it)
    out.sort(key=lambda x: (x["outlets"], x["published"]), reverse=True)
    return out


def fetch(url, retries=3):
    for n in range(retries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0 (newsboard)"})
            with urllib.request.urlopen(req, timeout=25) as r:
                return r.read()
        except Exception as e:
            print(f"  retry {n + 1} for {url[:70]}: {e}", file=sys.stderr)
            time.sleep(2 * (n + 1))
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--offline", help="folder of <sector>_<region>.xml files")
    ap.add_argument("--out", default=str(ROOT / "docs" / "data" / "news.json"))
    args = ap.parse_args()

    cfg = json.loads((ROOT / "scripts" / "sectors.json").read_text())
    limit = cfg["stories_per_section"]
    result = {"generated_at": datetime.now(IST).isoformat(), "offline_sample": bool(args.offline),
              "regions": {k: v["label"] for k, v in cfg["regions"].items()}, "sectors": []}
    failed = 0

    for sec in cfg["sectors"]:
        entry = {"id": sec["id"], "name": sec["name"], "stories": {}}
        for rid, reg in cfg["regions"].items():
            if args.offline:
                p = Path(args.offline) / f"{sec['id']}_{rid}.xml"
                raw = p.read_bytes() if p.exists() else None
            else:
                q = urllib.parse.quote_plus(f"({sec['query']}) when:1d {reg['extra']}".strip())
                raw = fetch(f"https://news.google.com/rss/search?q={q}&{reg['params']}")
            items = []
            if raw:
                try:
                    items = parse_feed(raw)
                except ET.ParseError as e:
                    print(f"  bad XML for {sec['id']}/{rid}: {e}", file=sys.stderr)
            if not items:
                failed += 1
            top = merge_duplicates(items)[:limit]
            for s in top:
                s["sentiment"] = sentiment(s["title"] + " " + s["summary"])
            entry["stories"][rid] = top
            print(f"{sec['name']:<20} {rid:<6} {len(items):>3} fetched -> {len(top)} kept")
        result["sectors"].append(entry)
        if not args.offline:
            time.sleep(1)  # be polite to the feed server

    total = sum(len(s["stories"][r]) for s in result["sectors"] for r in s["stories"])
    if total == 0:
        # keep yesterday's file rather than publishing an empty page
        print("No stories fetched at all; leaving existing news.json untouched.", file=sys.stderr)
        sys.exit(1)
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, ensure_ascii=False, indent=1))
    print(f"Wrote {out} ({total} stories, {failed} empty sections)")


if __name__ == "__main__":
    main()
