import { describe, expect, it } from 'vitest';
import { decay, emptyProfile, hasInterests, learn, rank, togglePick, tokens, type Candidate } from '../src/rank';
import type { Story } from '../src/types';

const NOW = Date.parse('2026-12-04T12:00:00Z');
const hoursAgo = (h: number) => new Date(NOW - h * 3_600_000).toISOString();

function mk(title: string, sector: string, o: Partial<Story> = {}): Candidate {
  return {
    sector,
    story: { title, link: `https://e.com/${sector}/${title}`, source: 'Src', summary: '', published: hoursAgo(1), outlets: 1, also_covered_by: [], sentiment: 'neutral', ...o },
  };
}

describe('tokens', () => {
  it('keeps meaningful words only', () => {
    expect(tokens('The Reserve Bank holds rates, says inflation will ease')).toEqual(['reserve', 'bank', 'holds', 'rates', 'inflation', 'ease']);
  });
});

describe('cold start', () => {
  it('ranks by freshness and coverage when nothing is known', () => {
    const r = rank([mk('old quiet story', 'A', { published: hoursAgo(40) }), mk('fresh widely covered', 'B', { outlets: 5 })], emptyProfile(NOW), NOW);
    expect(r[0]?.story.title).toBe('fresh widely covered');
  });
});

describe('learning', () => {
  it('moves a liked sector to the top', () => {
    let p = emptyProfile(NOW);
    const health = mk('clinic opens in village', 'Health');
    p = learn(p, health, 'save', NOW);
    const r = rank([mk('markets rally on budget', 'Finance', { outlets: 4 }), mk('hospital adds new wing', 'Health')], p, NOW);
    expect(r[0]?.sector).toBe('Health');
    expect(r[0]?.reason).toBe('Because you like Health');
  });
  it('matches shared words across sectors', () => {
    let p = emptyProfile(NOW);
    p = learn(p, mk('solar panels cut power bills', 'Energy'), 'share', NOW);
    const r = rank([mk('mining firm hits record', 'Industry'), mk('rooftop solar boom in homes', 'Real Estate')], p, NOW);
    expect(r[0]?.story.title).toContain('solar');
  });
  it('demotes stories already opened and learns from "less like this"', () => {
    let p = emptyProfile(NOW);
    const a = mk('first story here', 'A');
    const b = mk('second story here', 'B');
    p = learn(p, a, 'open', NOW);
    expect(rank([a, b], p, NOW)[0]?.sector).toBe('B');
    p = learn(emptyProfile(NOW), a, 'less', NOW);
    expect(p.sectors.A).toBeLessThan(0);
    expect(rank([a, b], p, NOW)[0]?.sector).toBe('B');
  });
  it('actions weigh differently', () => {
    const c = mk('some topic words', 'A');
    const open = learn(emptyProfile(NOW), c, 'open', NOW).sectors.A ?? 0;
    const save = learn(emptyProfile(NOW), c, 'save', NOW).sectors.A ?? 0;
    expect(save).toBeGreaterThan(open);
  });
});

describe('feed mix', () => {
  it('never shows more than three in a row from one sector', () => {
    const cands = [
      ...Array.from({ length: 6 }, (_, i) => mk(`health item number ${i}`, 'Health', { outlets: 3 })),
      ...Array.from({ length: 6 }, (_, i) => mk(`other item number ${i}`, 'Other')),
    ];
    const p = learn(emptyProfile(NOW), cands[0] as Candidate, 'save', NOW);
    const r = rank(cands, p, NOW, 9);
    let run = 1;
    for (let i = 1; i < r.length; i++) {
      run = r[i]?.sector === r[i - 1]?.sector ? run + 1 : 1;
      expect(run).toBeLessThanOrEqual(3);
    }
  });
  it('gives every fifth slot to something different once interests exist', () => {
    const cands = [
      ...Array.from({ length: 8 }, (_, i) => mk(`health item ${i} words`, 'Health')),
      ...Array.from({ length: 4 }, (_, i) => mk(`travel item ${i} words`, 'Travel')),
    ];
    const p = learn(emptyProfile(NOW), cands[0] as Candidate, 'save', NOW);
    const r = rank(cands, p, NOW, 10);
    expect(r[4]?.reason).toBe('Something different');
    expect(r[4]?.sector).toBe('Travel');
  });
  it('lists each story once and respects the limit', () => {
    const c = mk('same one', 'A');
    expect(rank([c, c, c], emptyProfile(NOW), NOW)).toHaveLength(1);
    expect(rank(Array.from({ length: 50 }, (_, i) => mk(`s${i} word`, 'A')), emptyProfile(NOW), NOW, 30)).toHaveLength(30);
  });
});

describe('profile upkeep', () => {
  it('fades interests with a three-week half-life', () => {
    const p = learn(emptyProfile(NOW), mk('topic words here', 'A'), 'save', NOW);
    const later = decay(p, NOW + 21 * 86_400_000);
    expect(later.sectors.A).toBeCloseTo((p.sectors.A ?? 0) / 2, 5);
  });
  it('picking topics seeds interests and unpicking removes them', () => {
    let p = togglePick(emptyProfile(NOW), 'Health');
    expect(hasInterests(p)).toBe(true);
    expect(p.picked).toEqual(['Health']);
    p = togglePick(p, 'Health');
    expect(hasInterests(p)).toBe(false);
    expect(p.picked).toEqual([]);
  });
  it('keeps the stored profile small', () => {
    let p = emptyProfile(NOW);
    for (let i = 0; i < 400; i++) p = learn(p, mk(`unique${'abcdefghij'[i % 10]}${'xyzqrstuvw'[Math.floor(i / 10) % 10]}${i} wording`, 'A', { link: `https://e.com/${i}`, source: `S${i}` }), 'open', NOW);
    expect(Object.keys(p.seen).length).toBeLessThanOrEqual(300);
    expect(Object.keys(p.outlets).length).toBeLessThanOrEqual(40);
    expect(Object.keys(p.words).length).toBeLessThanOrEqual(150);
  });
});
