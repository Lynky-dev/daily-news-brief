// "For you": a small recommender that runs entirely in the browser.
// It learns from what a person opens, reads, saves and shares, keeps that on this device only,
// and ranks today's stories by interest, freshness and how many outlets cover them.

import type { Story } from './types';

export type Signal = 'open' | 'dwell' | 'source' | 'save' | 'share' | 'less';

export interface Profile {
  v: 1;
  at: number;
  picked: string[];
  sectors: Record<string, number>;
  outlets: Record<string, number>;
  words: Record<string, number>;
  seen: Record<string, number>;
}

export interface Candidate {
  story: Story;
  sector: string;
}
export interface Ranked extends Candidate {
  reason: string;
}

/** How strongly each action says "I like this" (negative = "less like this"). */
export const WEIGHT: Record<Signal, number> = { open: 1, dwell: 1, source: 3, save: 4, share: 4, less: -3 };
const HALF_LIFE_DAYS = 21;
const MAX_WORDS = 150;
const MAX_OUTLETS = 40;
const MAX_SEEN = 300;

export function emptyProfile(now: number): Profile {
  return { v: 1, at: now, picked: [], sectors: {}, outlets: {}, words: {}, seen: {} };
}

const STOP = new Set(
  'about after again against also been before being between both could does doing down during each from have having here into just more most much only other over said says should some such than that their them then there these they this those through under until very were what when where which while will with would your amid says new news over'.split(' '),
);

export function tokens(title: string): string[] {
  const out = new Set<string>();
  for (const w of title.toLowerCase().split(/[^a-z]+/)) {
    if (w.length >= 4 && !STOP.has(w)) out.add(w);
  }
  return [...out];
}

function scale(o: Record<string, number>, f: number): Record<string, number> {
  const r: Record<string, number> = {};
  for (const [k, v] of Object.entries(o)) {
    const x = v * f;
    if (Math.abs(x) >= 0.05) r[k] = x;
  }
  return r;
}

/** Interests fade with a half-life of three weeks, so the feed follows what you read lately. */
export function decay(p: Profile, now: number): Profile {
  const days = Math.max(0, (now - p.at) / 86_400_000);
  if (days < 0.01) return p;
  const f = Math.pow(0.5, days / HALF_LIFE_DAYS);
  return { ...p, at: now, sectors: scale(p.sectors, f), outlets: scale(p.outlets, f), words: scale(p.words, f) };
}

function top(o: Record<string, number>, n: number): Record<string, number> {
  const e = Object.entries(o);
  if (e.length <= n) return o;
  return Object.fromEntries(e.sort((a, b) => Math.abs(b[1]) - Math.abs(a[1])).slice(0, n));
}

export function learn(p: Profile, c: Candidate, signal: Signal, now: number): Profile {
  const w = WEIGHT[signal];
  const sectors = { ...p.sectors, [c.sector]: (p.sectors[c.sector] ?? 0) + w };
  const outlets = { ...p.outlets, [c.story.source]: (p.outlets[c.story.source] ?? 0) + w * 0.5 };
  const words = { ...p.words };
  for (const t of tokens(c.story.title).slice(0, 8)) words[t] = (words[t] ?? 0) + w * 0.6;
  let seen = p.seen;
  if (signal === 'open' || signal === 'less') {
    seen = { ...p.seen, [c.story.link]: now };
    const keys = Object.keys(seen);
    if (keys.length > MAX_SEEN) {
      seen = Object.fromEntries(Object.entries(seen).sort((a, b) => b[1] - a[1]).slice(0, MAX_SEEN));
    }
  }
  return { ...p, at: now, sectors, outlets: top(outlets, MAX_OUTLETS), words: top(words, MAX_WORDS), seen };
}

/** Topic chips on the For you page. Picking seeds a starting interest; unpicking removes it. */
export function togglePick(p: Profile, sector: string): Profile {
  const on = p.picked.includes(sector);
  const sectors = { ...p.sectors };
  if (on) sectors[sector] = Math.max(0, (sectors[sector] ?? 0) - 3);
  else sectors[sector] = (sectors[sector] ?? 0) + 3;
  return { ...p, picked: on ? p.picked.filter((x) => x !== sector) : [...p.picked, sector], sectors };
}

export function hasInterests(p: Profile): boolean {
  return Object.values(p.sectors).some((v) => Math.abs(v) > 0.01);
}

const clamp = (x: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, x));
const maxAbs = (o: Record<string, number>) => Object.values(o).reduce((m, v) => Math.max(m, Math.abs(v)), 0);

interface Parts {
  sec: number;
  word: number;
  bestWord: string;
  outlet: number;
  fresh: number;
  cov: number;
  seen: boolean;
  score: number;
}

function parts(c: Candidate, p: Profile, now: number, mx: { s: number; w: number; o: number }): Parts {
  const sec = mx.s ? clamp((p.sectors[c.sector] ?? 0) / mx.s, -1, 1) : 0;
  const ws = tokens(c.story.title)
    .map((t) => [t, p.words[t] ?? 0] as const)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 3);
  const avg = ws.length ? ws.reduce((a, [, v]) => a + v, 0) / ws.length : 0;
  const word = mx.w ? clamp(avg / mx.w, -1, 1) : 0;
  const bestWord = ws[0] && ws[0][1] > 0 ? ws[0][0] : '';
  const outlet = mx.o ? clamp((p.outlets[c.story.source] ?? 0) / mx.o, -1, 1) : 0;
  const t = Date.parse(c.story.published);
  const fresh = Number.isNaN(t) ? 0.3 : Math.exp(-Math.max(0, now - t) / 3_600_000 / 12);
  const cov = clamp((c.story.outlets - 1) / 4, 0, 1);
  const seen = Boolean(p.seen[c.story.link]);
  const score = 0.4 * sec + 0.22 * word + 0.08 * outlet + 0.2 * fresh + 0.1 * cov - (seen ? 1.2 : 0);
  return { sec, word, bestWord, outlet, fresh, cov, seen, score };
}

function reasonFor(c: Candidate, x: Parts): string {
  if (x.sec > 0.5) return `Because you like ${c.sector}`;
  if (x.bestWord && x.word > 0.4) return `Matches “${x.bestWord}”`;
  if (x.cov >= 0.5) return `Covered by ${c.story.outlets} outlets`;
  if (x.fresh > 0.6) return 'Just in';
  return `Top in ${c.sector}`;
}

/**
 * Rank candidates for one person. Steps: score each story, then pick greedily with two nudges:
 * no long runs from one sector or outlet, and every fifth slot goes to something outside their
 * usual interests so the feed does not close in on itself.
 */
export function rank(cands: Candidate[], p: Profile, now: number, limit = 30): Ranked[] {
  const seenLinks = new Set<string>();
  const uniq = cands.filter((c) => (seenLinks.has(c.story.link) ? false : (seenLinks.add(c.story.link), true)));
  const mx = { s: maxAbs(p.sectors), w: maxAbs(p.words), o: maxAbs(p.outlets) };
  const pool = uniq.map((c) => ({ c, x: parts(c, p, now, mx) }));
  const personal = hasInterests(p);
  const out: Ranked[] = [];
  while (out.length < limit && pool.length) {
    const recent = out.slice(-3);
    let idx = -1;
    let why = '';
    if (personal && (out.length + 1) % 5 === 0) {
      let best = -Infinity;
      pool.forEach((e, i) => {
        const base = e.x.fresh + e.x.cov;
        if (e.x.sec <= 0.25 && !e.x.seen && base > best) {
          best = base;
          idx = i;
        }
      });
      if (idx >= 0) why = 'Something different';
    }
    if (idx < 0) {
      let best = -Infinity;
      const run = (sector: string) => recent.length >= 3 && recent.slice(-3).every((r) => r.sector === sector);
      const canVary = pool.some((e) => !run(e.c.sector));
      pool.forEach((e, i) => {
        if (canVary && run(e.c.sector)) return; // never more than three in a row from one sector
        let adj = e.x.score;
        adj -= 0.12 * recent.slice(-2).filter((r) => r.sector === e.c.sector).length;
        adj -= 0.05 * recent.filter((r) => r.story.source === e.c.story.source).length;
        if (adj > best) {
          best = adj;
          idx = i;
        }
      });
    }
    const pick = pool.splice(idx, 1)[0];
    if (!pick) break;
    out.push({ ...pick.c, reason: why || reasonFor(pick.c, pick.x) });
  }
  return out;
}
