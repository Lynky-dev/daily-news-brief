import type { SavedStory, Theme } from './types';
import { THEMES } from './types';

// Browser storage can be blocked (private mode, school devices). Fall back to memory.
let memSaved: Record<string, SavedStory> = {};
let memTheme: Theme = 'clean';

export function loadSaved(): Record<string, SavedStory> {
  try {
    return JSON.parse(localStorage.getItem('nb_saved') ?? '{}') as Record<string, SavedStory>;
  } catch {
    return memSaved;
  }
}
export function storeSaved(o: Record<string, SavedStory>): void {
  memSaved = o;
  try {
    localStorage.setItem('nb_saved', JSON.stringify(o));
  } catch {
    /* kept in memory only */
  }
}

export function loadTheme(): Theme {
  let t: string | null = null;
  try {
    t = localStorage.getItem('nb_theme');
  } catch {
    /* ignore */
  }
  return (THEMES as readonly string[]).includes(t ?? '') ? (t as Theme) : memTheme;
}
export function storeTheme(t: Theme): void {
  memTheme = t;
  try {
    localStorage.setItem('nb_theme', t);
  } catch {
    /* kept in memory only */
  }
}

export function applyTheme(t: Theme): void {
  if (t === 'clean') document.documentElement.removeAttribute('data-theme');
  else document.documentElement.setAttribute('data-theme', t);
  const sel = document.getElementById('theme') as HTMLSelectElement | null;
  if (sel) sel.value = t;
}
