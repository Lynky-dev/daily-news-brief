import './styles.css';
import { footerText, renderBar, renderMain, storyPanel, type Ctx } from './render';
import { originOf } from './logic';
import { rollAll } from './odometer';
import { loadSaved, storeSaved } from './store';
import type { MoodFilter, News, SavedStory, State, Story, Trending } from './types';

const $ = (id: string): HTMLElement => {
  const el = document.getElementById(id);
  if (!el) throw new Error(`Missing #${id}`);
  return el;
};
const reduced = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

let data: News | null = null;
let trending: Trending | null = null;
const state: State = { region: 'india', view: 'overview', filter: 'all', query: '' };
let saved = loadSaved();
let justSaved = '';
let lastKey = '';
let io: IntersectionObserver | null = null;

function reveal(fresh: boolean): void {
  io?.disconnect();
  const els = $('main').querySelectorAll('.rv');
  if (reduced() || !fresh || !('IntersectionObserver' in window)) {
    els.forEach((e) => e.classList.add('in'));
    return;
  }
  const ob = new IntersectionObserver(
    (entries) =>
      entries.forEach((e) => {
        if (e.isIntersecting) {
          e.target.classList.add('in');
          ob.unobserve(e.target);
        }
      }),
    { threshold: 0.12, rootMargin: '0px 0px -6% 0px' },
  );
  io = ob;
  els.forEach((e) => ob.observe(e));
}

let ticking = false;
function onScroll(): void {
  if (ticking) return;
  ticking = true;
  requestAnimationFrame(() => {
    ticking = false;
    const y = window.scrollY;
    $('bar').classList.toggle('stuck', y > 8);
    const h = document.getElementById('heroInner');
    if (h && !reduced()) {
      const p = Math.min(1, y / 520);
      h.style.transform = `translateY(${y * 0.18}px) scale(${1 - p * 0.06})`;
      h.style.opacity = String(1 - p * 1.1);
    }
  });
}
addEventListener('scroll', onScroll, { passive: true });

function findStory(link: string): { story: Story | SavedStory; sector: string; region: string } | null {
  const hit = saved[link];
  if (hit) return { story: hit, sector: hit._sector, region: hit._region };
  if (!data) return null;
  for (const sec of data.sectors) {
    for (const [region, list] of Object.entries(sec.stories)) {
      const story = list.find((x) => x.link === link);
      if (story) return { story, sector: sec.name, region };
    }
  }
  return null;
}

function toggleSave(link: string): void {
  const found = findStory(link);
  if (!found) return;
  if (saved[link]) {
    delete saved[link];
  } else {
    saved[link] = { ...found.story, _sector: found.sector, _region: found.region };
    justSaved = link;
  }
  storeSaved(saved);
  render();
  syncPanelSave(link);
}

// ---- Story panel: opens from data already on the page, so there is no network wait ----
const panel = document.getElementById('panel') as HTMLDialogElement;
let panelLink = '';
let panelPushed = false;

function warmUp(link: string): void {
  const origin = originOf(link);
  document.getElementById('warm')?.remove();
  if (!origin) return;
  const l = document.createElement('link');
  l.id = 'warm';
  l.rel = 'preconnect';
  l.href = origin;
  document.head.appendChild(l);
}

function openStory(link: string): void {
  const found = findStory(link);
  if (!found || !data) return;
  panelLink = link;
  panel.innerHTML = storyPanel(found.story, found.sector, data.regions[found.region] ?? found.region, Boolean(saved[link]));
  warmUp(link);
  if (!panel.open) {
    panel.showModal();
    history.pushState({ panel: 1 }, '');
    panelPushed = true;
  }
  panel.scrollTop = 0;
}

function syncPanelSave(link: string): void {
  if (!panel.open || panelLink !== link) return;
  const b = document.getElementById('pSave');
  if (!b) return;
  b.textContent = saved[link] ? 'Saved' : 'Save';
  b.setAttribute('aria-pressed', String(Boolean(saved[link])));
}

function note(text: string): void {
  const n = document.getElementById('pNote');
  if (n) n.textContent = text;
}

async function shareStory(): Promise<void> {
  const found = findStory(panelLink);
  if (!found) return;
  const { title, link } = found.story;
  if (typeof navigator.share === 'function') {
    try {
      await navigator.share({ title, text: title, url: link });
    } catch {
      /* the person closed the share sheet; nothing to do */
    }
    return;
  }
  try {
    await navigator.clipboard.writeText(link);
    note('Link copied.');
  } catch {
    note('Could not copy. Long-press the Open source button to copy the link.');
  }
}

panel.addEventListener('click', (e) => {
  const t = e.target as Element;
  if (t === panel || t.closest('[data-close]')) panel.close();
  else if (t.closest('#pShare')) void shareStory();
  else if (t.closest('#pSave')) toggleSave(panelLink);
});
panel.addEventListener('close', () => {
  if (panelPushed) {
    panelPushed = false;
    if (history.state?.panel) history.back();
  }
});
addEventListener('popstate', () => {
  if (panel.open) {
    panelPushed = false;
    panel.close();
  }
});

function render(): void {
  if (!data) return;
  const ctx: Ctx = { data, state, saved, justSaved, trending };
  const bar = renderBar(ctx);
  $('regionSeg').innerHTML = bar.seg;
  $('tabs').innerHTML = bar.tabs;
  $('tabs').querySelector('.on')?.scrollIntoView({ inline: 'center', block: 'nearest', behavior: reduced() ? 'auto' : 'smooth' });
  $('sampleBanner').style.display = data.offline_sample ? 'block' : 'none';
  $('foot').textContent = footerText(data);

  const key = `${state.view}|${state.region}`;
  const fresh = key !== lastKey;
  lastKey = key;
  const main = $('main');
  const keepFocus = document.activeElement?.id === 'q';
  main.innerHTML = renderMain(ctx);
  if (fresh && !reduced()) {
    main.classList.remove('view-in');
    void main.offsetWidth;
    main.classList.add('view-in');
  }
  if (keepFocus) {
    const q = $('q') as HTMLInputElement;
    q.focus();
    q.setSelectionRange(q.value.length, q.value.length);
  }
  reveal(fresh);
  rollAll(main, fresh, reduced());
  rollAll($('tabs'), false, reduced());
  const hero = main.querySelector('.hero');
  if (hero) {
    if (fresh && !reduced()) requestAnimationFrame(() => requestAnimationFrame(() => hero.classList.add('go')));
    else hero.classList.add('go');
  }
  justSaved = '';
  onScroll();
  main.querySelectorAll<HTMLButtonElement>('.star').forEach((b) => {
    b.onclick = (e) => {
      e.preventDefault();
      e.stopPropagation();
      toggleSave(b.dataset.link ?? '');
    };
  });
}

document.addEventListener('click', (e) => {
  const opener = (e.target as Element).closest<HTMLElement>('[data-open]');
  if (opener?.dataset.open) {
    openStory(opener.dataset.open);
    return;
  }
  const t = (e.target as Element).closest<HTMLElement>('[data-view],[data-region],[data-filter]');
  if (!t) return;
  if (t.dataset.region) state.region = t.dataset.region;
  else if (t.dataset.view) {
    state.view = t.dataset.view;
    state.filter = 'all';
    state.query = '';
    window.scrollTo({ top: 0, behavior: 'auto' });
  } else if (t.dataset.filter) state.filter = t.dataset.filter as MoodFilter;
  render();
});
document.addEventListener('input', (e) => {
  const t = e.target as HTMLInputElement;
  if (t.id === 'q') {
    state.query = t.value.toLowerCase();
    render();
  }
});

async function getJson<T>(path: string): Promise<T | null> {
  try {
    const res = await fetch(path, { cache: 'no-store' });
    return res.ok ? ((await res.json()) as T) : null;
  } catch {
    return null;
  }
}

/** Pull fresh files; redraw only when something actually changed. */
async function refresh(first: boolean): Promise<void> {
  const [news, trend] = await Promise.all([getJson<News>('data/news.json'), getJson<Trending>('data/trending.json')]);
  if (!news && first) {
    $('main').innerHTML = '<div class="empty">Could not load today\'s news yet. Check back after the next refresh.</div>';
    return;
  }
  const changed = (news && news.generated_at !== data?.generated_at) || (trend && trend.generated_at !== trending?.generated_at);
  if (news) data = news;
  if (trend) trending = trend;
  if (first || (changed && document.activeElement?.id !== 'q')) render();
}

void refresh(true);
setInterval(() => {
  if (!document.hidden) void refresh(false);
}, 5 * 60 * 1000);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden) void refresh(false);
});
