import type { SavedStory } from './types';

// Browser storage can be blocked (private mode, school devices). Fall back to memory.
let memSaved: Record<string, SavedStory> = {};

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
