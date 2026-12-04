import { ago, esc, isStale, isWebUrl, matches, MOOD_LABEL, previewText, trendGroups } from './logic';
import { odo } from './odometer';
import type { Ranked } from './rank';
import type { MoodFilter, News, SavedStory, State, Story, Trending } from './types';

const BOOKMARK = (filled: boolean) =>
  `<svg viewBox="0 0 24 24" fill="${filled ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3h12a1 1 0 0 1 1 1v17l-7-4.5L5 21V4a1 1 0 0 1 1-1z"/></svg>`;

export interface Ctx {
  data: News;
  state: State;
  saved: Record<string, SavedStory>;
  justSaved: string;
  trending: Trending | null;
  feed: Ranked[];
  hasProfile: boolean;
  picked: string[];
}

function card(c: Ctx, s: Story | SavedStory, sector: string, region: string, savedView: boolean, idx: number, reason = ''): string {
  const isSaved = Boolean(c.saved[s.link]);
  const outlets =
    s.outlets > 1
      ? `Covered by ${s.outlets} outlets${s.also_covered_by.length ? `: ${s.also_covered_by.map(esc).join(', ')}` : ''}`
      : 'Single source';
  const label = isSaved ? 'Remove bookmark' : 'Save for later';
  const where = savedView ? `${esc(sector)} · ${esc(c.data.regions[region] ?? region)} · ` : '';
  const text = previewText(s);
  return `<article class="card rv" style="--d:${Math.min(idx % 6, 5) * 70}ms" data-open="${esc(s.link)}">
    <div class="top"><span class="tag ${s.sentiment}"><i></i>${MOOD_LABEL[s.sentiment]}</span><span>${esc(s.source)} · ${ago(s.published)}</span>
      <button class="star ${isSaved ? 'on' : ''} ${c.justSaved === s.link ? 'pop' : ''}" title="${label}" aria-label="${label}" aria-pressed="${isSaved}" data-link="${esc(s.link)}">${BOOKMARK(isSaved)}</button></div>
    ${reason ? `<div class="why">${esc(reason)}</div>` : ''}
    <h3><button class="open" data-open="${esc(s.link)}" aria-haspopup="dialog">${esc(s.title)}</button></h3>
    ${text ? `<p>${esc(text)}</p>` : ''}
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
    `<button data-view="${esc(id)}" class="${state.view === id ? 'on' : ''}"${state.view === id ? ' aria-current="page"' : ''}>${name}${extra}</button>`;
  const tabs =
    tab('foryou', 'For you') +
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

function trendingStrip(c: Ctx): string {
  const groups = trendGroups(c.trending, c.state.region);
  if (!groups.length) return '';
  const cols = groups
    .map(
      (g) => `<div class="tcol"><h3>${esc(g.label)}</h3><ol>${g.items
        .filter((i) => isWebUrl(i.link))
        .map((i) => `<li><a href="${esc(i.link)}" target="_blank" rel="noopener noreferrer">${esc(i.title)}</a>${i.note ? `<span>${esc(i.note)}</span>` : ''}</li>`)
        .join('')}</ol></div>`,
    )
    .join('');
  return `<section class="sec trend"><div class="sec-head"><h2>Trending now</h2><span class="stamp">${c.trending ? `Checked ${ago(c.trending.generated_at)}` : ''}</span></div><div class="tgrid">${cols}</div></section>`;
}

function overview(c: Ctx): string {
  const { data, state } = c;
  const region = state.region;
  const outlets = new Set<string>();
  let all = 0;
  for (const s of data.sectors) {
    const list = s.stories[region] ?? [];
    all += list.length;
    list.forEach((x) => outlets.add(x.source));
  }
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
    </div></div></section>`;
  html += trendingStrip(c);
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

function forYou(c: Ctx): string {
  const region = c.state.region;
  const chips = c.data.sectors
    .map((s) => `<button class="pick ${c.picked.includes(s.name) ? 'on' : ''}" data-pick="${esc(s.name)}" aria-pressed="${c.picked.includes(s.name)}">${esc(s.name)}</button>`)
    .join('');
  const list = c.feed.filter((x) => matches(x.story, c.state.filter, c.state.query));
  const note = c.hasProfile
    ? '<button class="link" data-reset>Reset what it has learned</button>'
    : '<span>Nothing learned yet. Pick a few topics, or just read some stories.</span>';
  return `<section class="sec" style="padding-top:clamp(40px,7vw,88px)"><h1 class="page-title">For you</h1><p class="sub">${esc(c.data.regions[region] ?? region)} stories picked from what you open, save and share. It learns on this device only.</p>
    <div class="pickbar"><div class="pick-row" role="group" aria-label="Topics you like">${chips}</div><div class="pick-note">${note}</div></div>
    ${tools(c)}${
      list.length
        ? `<div class="grid">${list.map((x, i) => card(c, x.story, x.sector, region, false, i, x.reason)).join('')}</div><div class="more"><button class="btn" data-refresh>Show a fresh mix</button></div>`
        : '<div class="empty">No stories match. Try another mood, or switch region.</div>'
    }</section>`;
}

export function renderMain(c: Ctx): string {
  if (c.state.view === 'foryou') return forYou(c);
  if (c.state.view === 'overview') return overview(c);
  if (c.state.view === 'saved') return savedView(c);
  return sector(c, c.state.view);
}

export function footerText(data: News): string {
  const d = new Date(data.generated_at);
  return `Updated ${d.toLocaleString('en-IN', { dateStyle: 'long', timeStyle: 'short', timeZone: 'Asia/Kolkata' })} IST. Headlines link to the original publishers.${isStale(data.generated_at) ? ' This page may be out of date; the next refresh is on its way.' : ''}`;
}

const ARROW = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 17 17 7M8 7h9v9"/></svg>`;
const SHARE = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3v12M8 7l4-4 4 4M5 12v7a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-7"/></svg>`;

/** Contents of the story panel. Everything comes from data already on the page, so opening is instant. */
export function storyPanel(s: Story | SavedStory, sector: string, regionName: string, isSaved: boolean): string {
  const text = previewText(s);
  const also = s.outlets > 1 && s.also_covered_by.length ? `<p class="p-also">Also covered by ${s.also_covered_by.map(esc).join(', ')}.</p>` : '';
  const open = isWebUrl(s.link)
    ? `<a class="btn primary" id="pOpen" href="${esc(s.link)}" target="_blank" rel="noopener noreferrer">Open source ${ARROW}</a>`
    : '';
  return `<div class="p-head"><span class="p-eyebrow">${esc(sector)} · ${esc(regionName)}</span><button class="p-x" data-close aria-label="Close">&times;</button></div>
    <h2 id="pTitle">${esc(s.title)}</h2>
    <p class="p-meta"><span class="tag ${s.sentiment}"><i></i>${MOOD_LABEL[s.sentiment]}</span><span>${esc(s.source)} · ${ago(s.published)}</span></p>
    <p class="p-desc">${text ? esc(text) : 'No preview is available for this story. Open the source to read it.'}</p>
    ${also}
    <div class="p-actions">${open}<button class="btn" id="pShare" type="button">${SHARE} Share</button><button class="btn" id="pSave" type="button" aria-pressed="${isSaved}">${isSaved ? 'Saved' : 'Save'}</button><button class="btn quiet" id="pLess" type="button">Less like this</button></div>
    <p class="p-note" id="pNote" role="status" aria-live="polite"></p>`;
}
