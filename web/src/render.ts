import { ago, esc, matches, MOOD_LABEL, moodCounts } from './logic';
import { odo } from './odometer';
import type { MoodFilter, News, SavedStory, State, Story } from './types';

const BOOKMARK = (filled: boolean) =>
  `<svg viewBox="0 0 24 24" fill="${filled ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3h12a1 1 0 0 1 1 1v17l-7-4.5L5 21V4a1 1 0 0 1 1-1z"/></svg>`;

export interface Ctx {
  data: News;
  state: State;
  saved: Record<string, SavedStory>;
  justSaved: string;
}

function card(c: Ctx, s: Story | SavedStory, sector: string, region: string, savedView: boolean, idx: number): string {
  const isSaved = Boolean(c.saved[s.link]);
  const outlets =
    s.outlets > 1
      ? `Covered by ${s.outlets} outlets${s.also_covered_by.length ? `: ${s.also_covered_by.map(esc).join(', ')}` : ''}`
      : 'Single source';
  const label = isSaved ? 'Remove bookmark' : 'Save for later';
  const where = savedView ? `${esc(sector)} · ${esc(c.data.regions[region] ?? region)} · ` : '';
  return `<article class="card rv" style="--d:${Math.min(idx % 6, 5) * 70}ms">
    <div class="top"><span class="tag ${s.sentiment}"><i></i>${MOOD_LABEL[s.sentiment]}</span><span>${esc(s.source)} · ${ago(s.published)}</span>
      <button class="star ${isSaved ? 'on' : ''} ${c.justSaved === s.link ? 'pop' : ''}" title="${label}" aria-label="${label}" aria-pressed="${isSaved}" data-link="${esc(s.link)}">${BOOKMARK(isSaved)}</button></div>
    <h3><a href="${esc(s.link)}" target="_blank" rel="noopener">${esc(s.title)}</a></h3>
    ${s.summary ? `<p>${esc(s.summary)}</p>` : ''}
    <div class="meta">${where}${outlets}</div>
  </article>`;
}

export function renderBar(c: Ctx): { seg: string; tabs: string } {
  const { data, state, saved } = c;
  const seg = Object.entries(data.regions)
    .map(([k, v]) => `<button class="${k === state.region ? 'on' : ''}" data-region="${esc(k)}" aria-pressed="${k === state.region}">${esc(v)}</button>`)
    .join('');
  const n = Object.keys(saved).length;
  const tab = (id: string, name: string, extra = '') =>
    `<button data-view="${esc(id)}" class="${state.view === id ? 'on' : ''}">${name}${extra}</button>`;
  const tabs =
    tab('overview', 'Overview') +
    tab('saved', 'Saved', `<span class="ct">${odo(n, 'tab-saved')}</span>`) +
    data.sectors
      .map((s) => tab(s.id, esc(s.name), `<span class="ct">${odo((s.stories[state.region] ?? []).length, `tab-${s.id}`)}</span>`))
      .join('');
  return { seg, tabs };
}

function tools(c: Ctx): string {
  const f: MoodFilter[] = ['all', 'positive', 'negative', 'neutral'];
  return `<div class="tools"><input id="q" type="search" placeholder="Search headlines" aria-label="Search headlines" value="${esc(c.state.query)}">
    <div class="chips" role="group" aria-label="Mood">${f
      .map((x) => `<button class="${c.state.filter === x ? 'on' : ''}" data-filter="${x}" aria-pressed="${c.state.filter === x}">${x === 'all' ? 'All' : MOOD_LABEL[x]}</button>`)
      .join('')}</div></div>`;
}

const words = (text: string) =>
  text
    .split(' ')
    .map((w, i) => `<span class="w" style="--i:${i}">${esc(w)}</span>`)
    .join(' ');

function overview(c: Ctx): string {
  const { data, state } = c;
  const region = state.region;
  const totals = { positive: 0, neutral: 0, negative: 0 };
  const outlets = new Set<string>();
  const rows = data.sectors
    .map((s) => {
      const list = s.stories[region] ?? [];
      const m = moodCounts(list);
      totals.positive += m.positive;
      totals.neutral += m.neutral;
      totals.negative += m.negative;
      list.forEach((x) => outlets.add(x.source));
      const t = list.length;
      const d = t || 1;
      return `<button class="row" data-view="${esc(s.id)}"><span class="name">${esc(s.name)}</span>
      <span class="track" title="${m.positive} positive, ${m.neutral} neutral, ${m.negative} negative">
      <i style="--w:${(m.positive / d) * 100}%"></i><i style="--w:${(m.neutral / d) * 100}%"></i><i style="--w:${(m.negative / d) * 100}%"></i></span>
      <span class="num">${odo(t, `row-${s.id}`)}</span></button>`;
    })
    .join('');
  const all = totals.positive + totals.neutral + totals.negative;
  const date = new Date(data.generated_at).toLocaleDateString('en-IN', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'Asia/Kolkata' });
  const regionName = data.regions[region] ?? region;
  let html = `<section class="hero"><div class="hero-inner" id="heroInner">
    <p class="eyebrow">${esc(date)}</p>
    <h1>${words(`The ${regionName} briefing.`)}</h1>
    <p class="lede">Every sector, ranked by how many outlets are covering it.</p>
    <div class="stats">
      <div class="stat"><b>${odo(all, 'st-stories')}</b><span>stories</span></div>
      <div class="stat"><b>${odo(data.sectors.length, 'st-sectors')}</b><span>sectors</span></div>
      <div class="stat"><b>${odo(outlets.size, 'st-outlets')}</b><span>outlets</span></div>
    </div></div></section>
  <section class="mood rv"><h2>Mood of the news</h2><p class="sub">How each sector reads today. Select a sector to open it.</p>${rows}
  <div class="legend"><span><i style="background:var(--pos)"></i>Positive ${odo(totals.positive, 'lg-pos')}</span><span><i style="background:var(--neu)"></i>Neutral ${odo(totals.neutral, 'lg-neu')}</span><span><i style="background:var(--neg)"></i>Negative ${odo(totals.negative, 'lg-neg')}</span></div></section>`;
  html += data.sectors
    .map((s) => {
      const list = s.stories[region] ?? [];
      const top = list.slice(0, 3);
      if (!top.length) return '';
      return `<section class="sec"><div class="sec-head"><h2>${esc(s.name)}</h2><button class="link" data-view="${esc(s.id)}">See all ${odo(list.length, `all-${s.id}`)}</button></div><div class="grid">${top.map((x, i) => card(c, x, s.name, region, false, i)).join('')}</div></section>`;
    })
    .join('');
  return html;
}

function sector(c: Ctx, id: string): string {
  const sec = c.data.sectors.find((s) => s.id === id) ?? c.data.sectors[0];
  if (!sec) return '<div class="empty">No sectors yet.</div>';
  const region = c.state.region;
  const list = (sec.stories[region] ?? []).filter((s) => matches(s, c.state.filter, c.state.query));
  return `<section class="sec" style="padding-top:clamp(40px,7vw,88px)"><h1 class="page-title">${esc(sec.name)}</h1><p class="sub">${esc(c.data.regions[region] ?? region)} stories, ranked by how many outlets are covering them.</p>${tools(c)}${
    list.length
      ? `<div class="grid">${list.map((x, i) => card(c, x, sec.name, region, false, i)).join('')}</div>`
      : '<div class="empty">No stories match. Try another mood, or switch region.</div>'
  }</section>`;
}

function savedView(c: Ctx): string {
  const list = Object.values(c.saved).filter((s) => matches(s, c.state.filter, c.state.query));
  return `<section class="sec" style="padding-top:clamp(40px,7vw,88px)"><h1 class="page-title">Saved</h1><p class="sub">Kept in this browser, on this device.</p>${tools(c)}${
    list.length
      ? `<div class="grid">${list.map((x, i) => card(c, x, x._sector, x._region, true, i)).join('')}</div>`
      : '<div class="empty">Nothing saved yet. Use the bookmark on any story to keep it here.</div>'
  }</section>`;
}

export function renderMain(c: Ctx): string {
  if (c.state.view === 'overview') return overview(c);
  if (c.state.view === 'saved') return savedView(c);
  return sector(c, c.state.view);
}

export function footerText(data: News): string {
  const d = new Date(data.generated_at);
  return `Updated ${d.toLocaleString('en-IN', { dateStyle: 'long', timeStyle: 'short', timeZone: 'Asia/Kolkata' })} IST. Headlines link to the original publishers.`;
}
