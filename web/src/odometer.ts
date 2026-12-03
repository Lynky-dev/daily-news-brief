// Rolling numbers: every digit is a reel that spins up or down and lands on the real digit.

export const REEL_LEN = 40; // four runs of 0-9

export interface DigitPlan {
  s: number; // start index on the reel
  e: number; // end index on the reel (e % 10 is the digit shown)
  t: number; // duration, seconds
  dl: number; // delay, seconds
}
export type CharPlan = { ch: string; digit?: DigitPlan };

/** Work out where each digit's reel starts and stops. Units roll up, tens roll down, and so on. */
export function planNumber(from: string, to: string, still: boolean): CharPlan[] {
  const T = to.split('');
  const F = from.split('');
  const pad = T.length - F.length;
  const n = T.length;
  return T.map((ch, i): CharPlan => {
    if (!/\d/.test(ch)) return { ch };
    const fch = i - pad >= 0 ? F[i - pad] ?? '0' : '0';
    const f = /\d/.test(fch) ? Number(fch) : 0;
    const t = Number(ch);
    const fromRight = n - 1 - i;
    const up = fromRight % 2 === 0;
    const spins = from === '' ? 2 : 1;
    let s: number;
    let e: number;
    if (still) {
      s = e = 10 + t;
    } else if (up) {
      s = f;
      e = 10 * spins + t;
      if (e <= s) e += 10;
    } else {
      s = 10 * (spins + 1) + f;
      e = 10 + t;
      if (e >= s) e -= 10;
    }
    const t_ = (from === '' ? 1.9 : 1.2) + fromRight * 0.22;
    return { ch, digit: { s, e, t: t_, dl: fromRight * 0.05 } };
  });
}

export function odo(n: number, key: string, cls = ''): string {
  return `<span class="odo ${cls}" data-to="${n}" data-key="${key}">${n}</span>`;
}

const reelItems = Array.from({ length: REEL_LEN }, (_, k) => `<i>${k % 10}</i>`).join('');

function build(el: HTMLElement, from: string, to: string, still: boolean): void {
  el.innerHTML = planNumber(from, to, still)
    .map((c) =>
      c.digit
        ? `<span class="dg" aria-hidden="true"><span class="reel" style="--s:${c.digit.s};--e:${c.digit.e};--t:${c.digit.t}s;--dl:${c.digit.dl}s">${reelItems}</span></span>`
        : `<span>${c.ch}</span>`,
    )
    .join('');
  el.setAttribute('role', 'img');
  el.setAttribute('aria-label', to);
  el.classList.remove('go', 'landed');
  el.classList.toggle('set', still);
}

function go(el: HTMLElement): void {
  void el.offsetWidth;
  el.classList.add('go');
  const first = el.querySelector('.reel'); // leftmost digit has the longest roll
  first?.addEventListener('transitionend', () => el.classList.add('landed'), { once: true });
}

const PREV = new Map<string, string>();
const observers = new Map<string, IntersectionObserver>();

/** Turn every plain number inside `root` into rolling reels. */
export function rollAll(root: HTMLElement, fresh: boolean, reduced: boolean): void {
  observers.get(root.id)?.disconnect();
  observers.delete(root.id);
  const later: HTMLElement[] = [];
  root.querySelectorAll<HTMLElement>('.odo[data-key]').forEach((el) => {
    const to = el.dataset.to ?? '';
    const key = el.dataset.key ?? '';
    const prev = PREV.get(key);
    PREV.set(key, to);
    if (reduced) {
      el.textContent = to;
      return;
    }
    const changed = prev !== undefined && prev !== to;
    if (!fresh && !changed) {
      build(el, to, to, true);
      return;
    }
    build(el, prev !== undefined && changed ? prev : '', to, false);
    later.push(el);
  });
  if (!later.length) return;
  if (!('IntersectionObserver' in window)) {
    later.forEach(go);
    return;
  }
  const ob = new IntersectionObserver(
    (entries) =>
      entries.forEach((e) => {
        if (e.isIntersecting) {
          go(e.target as HTMLElement);
          ob.unobserve(e.target);
        }
      }),
    { threshold: 0.4 },
  );
  observers.set(root.id, ob);
  later.forEach((el) => ob.observe(el));
}
