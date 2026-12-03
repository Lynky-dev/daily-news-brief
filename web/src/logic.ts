import type { Mood, MoodFilter, Story } from './types';

export const MOOD_LABEL: Record<Mood, string> = { positive: 'Positive', negative: 'Negative', neutral: 'Neutral' };

export function esc(s: string): string {
  const map: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
  return s.replace(/[&<>"']/g, (c) => map[c] ?? c);
}

export function ago(iso: string, now: number = Date.now()): string {
  const m = Math.max(1, Math.round((now - new Date(iso).getTime()) / 60000));
  if (m < 60) return `${m} min ago`;
  if (m < 1440) return `${Math.round(m / 60)} hr ago`;
  return `${Math.round(m / 1440)} d ago`;
}

export function matches(s: Story, filter: MoodFilter, query: string): boolean {
  if (filter !== 'all' && s.sentiment !== filter) return false;
  if (query && !`${s.title} ${s.source}`.toLowerCase().includes(query)) return false;
  return true;
}

export function moodCounts(stories: Story[]): Record<Mood, number> {
  const c: Record<Mood, number> = { positive: 0, neutral: 0, negative: 0 };
  for (const s of stories) c[s.sentiment]++;
  return c;
}

/** Only plain web links may become href values. */
export function isWebUrl(u: string): boolean {
  return /^https?:\/\//i.test(u);
}

/** Groups for a region, with empty ones dropped. "all" groups show in every region. */
export function trendGroups<G extends { region: string; items: unknown[] }>(t: { groups: G[] } | null, region: string): G[] {
  return (t?.groups ?? []).filter((g) => g.items.length > 0 && (g.region === region || g.region === 'all'));
}

/** True when the data is older than `hours` (default 3). Bad dates count as stale. */
export function isStale(iso: string, now: number = Date.now(), hours = 3): boolean {
  const t = new Date(iso).getTime();
  return Number.isNaN(t) || now - t > hours * 3600 * 1000;
}

/** What the panel shows as the short description, or '' when there is nothing useful. */
export function previewText(s: { description?: string; summary: string }): string {
  return (s.description && s.description.trim()) || s.summary.trim();
}

/** Origin of a web link (for preconnect), or '' if it is not a web link. */
export function originOf(u: string): string {
  try {
    const x = new URL(u);
    return x.protocol === 'https:' || x.protocol === 'http:' ? x.origin : '';
  } catch {
    return '';
  }
}
