import { describe, expect, it } from 'vitest';
import { planNumber, REEL_LEN } from '../src/odometer';

describe('rolling numbers', () => {
  it('every digit reel lands on the right digit, inside the reel', () => {
    for (let to = 0; to <= 1500; to += 7) {
      for (const from of ['', '0', '8', '47', '104']) {
        const plan = planNumber(from, String(to), false);
        const shown = plan.map((c) => (c.digit ? c.digit.e % 10 : c.ch)).join('');
        expect(shown).toBe(String(to));
        for (const c of plan) {
          if (!c.digit) continue;
          expect(c.digit.s).toBeGreaterThanOrEqual(0);
          expect(c.digit.e).toBeGreaterThanOrEqual(0);
          expect(c.digit.s).toBeLessThan(REEL_LEN);
          expect(c.digit.e).toBeLessThan(REEL_LEN);
          expect(c.digit.e).not.toBe(c.digit.s);
        }
      }
    }
  });
  it('units roll up and tens roll down', () => {
    const [tens, units] = planNumber('', '58', false);
    expect(units?.digit && units.digit.e > units.digit.s).toBe(true);
    expect(tens?.digit && tens.digit.e < tens.digit.s).toBe(true);
  });
  it('a still number starts where it ends', () => {
    for (const c of planNumber('', '305', true)) if (c.digit) expect(c.digit.s).toBe(c.digit.e);
  });
});
