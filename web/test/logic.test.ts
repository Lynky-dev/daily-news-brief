import { describe, expect, it } from 'vitest';
import { ago, esc, isWebUrl, matches, moodCounts, isStale, originOf, previewText, trendGroups } from '../src/logic';
import type { Story } from '../src/types';

const s = (over: Partial<Story> = {}): Story => ({
  title: 'Solar capacity doubles', link: 'https://e.com/1', source: 'Mint', summary: '', published: '2026-12-01T00:00:00+00:00',
  outlets: 1, also_covered_by: [], sentiment: 'positive', ...over,
});

describe('logic', () => {
  it('escapes HTML so headlines cannot inject markup', () => {
    expect(esc('<img src=x onerror="a()"> & \'q\'')).toBe('&lt;img src=x onerror=&quot;a()&quot;&gt; &amp; &#39;q&#39;');
  });
  it('formats ages', () => {
    const t = new Date('2026-12-01T12:00:00Z').getTime();
    expect(ago('2026-12-01T11:30:00Z', t)).toBe('30 min ago');
    expect(ago('2026-12-01T09:00:00Z', t)).toBe('3 hr ago');
    expect(ago('2026-11-29T12:00:00Z', t)).toBe('2 d ago');
    expect(ago('2026-12-01T12:00:00Z', t)).toBe('1 min ago');
  });
  it('filters by mood and by search text (title or source)', () => {
    expect(matches(s(), 'all', '')).toBe(true);
    expect(matches(s(), 'negative', '')).toBe(false);
    expect(matches(s(), 'all', 'solar')).toBe(true);
    expect(matches(s(), 'all', 'mint')).toBe(true);
    expect(matches(s(), 'all', 'wheat')).toBe(false);
  });
  it('counts moods', () => {
    expect(moodCounts([s(), s({ sentiment: 'negative' }), s({ sentiment: 'neutral' }), s()])).toEqual({ positive: 2, neutral: 1, negative: 1 });
  });
  it('allows only web links', () => {
    expect(isWebUrl('https://a.b/c')).toBe(true);
    expect(isWebUrl('javascript:alert(1)')).toBe(false);
    expect(isWebUrl('data:text/html,x')).toBe(false);
  });
  it('picks trend groups by region and drops empty ones', () => {
    const t = { groups: [{ region: 'india', items: [1] }, { region: 'world', items: [1] }, { region: 'world', items: [] }, { region: 'all', items: [1] }] };
    expect(trendGroups(t, 'world')).toHaveLength(2);
    expect(trendGroups(t, 'india')).toHaveLength(2);
    expect(trendGroups(null, 'india')).toHaveLength(0);
  });
  it('flags old or invalid data as stale', () => {
    const now = new Date('2026-12-03T12:00:00Z').getTime();
    expect(isStale('2026-12-03T10:00:00Z', now)).toBe(false);
    expect(isStale('2026-12-03T08:00:00Z', now)).toBe(true);
    expect(isStale('not a date', now)).toBe(true);
  });
  it('prefers the page description over the feed summary', () => {
    expect(previewText({ description: ' From the page ', summary: 'feed' })).toBe('From the page');
    expect(previewText({ summary: ' feed ' })).toBe('feed');
    expect(previewText({ description: '', summary: '' })).toBe('');
  });
  it('gives the origin of web links only', () => {
    expect(originOf('https://www.thehindu.com/a/b?x=1')).toBe('https://www.thehindu.com');
    expect(originOf('javascript:alert(1)')).toBe('');
    expect(originOf('not a url')).toBe('');
  });
});
