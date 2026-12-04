import { decay, emptyProfile, type Profile } from './rank';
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

// What the For you feed has learned. Stays in this browser; nothing is sent anywhere.
let memProfile: Profile | null = null;

export function loadProfile(now: number = Date.now()): Profile {
  try {
    const raw = JSON.parse(localStorage.getItem('nb_profile') ?? 'null') as Profile | null;
    if (raw && raw.v === 1) return decay(raw, now);
  } catch {
    if (memProfile) return memProfile;
  }
  return memProfile ?? emptyProfile(now);
}
export function storeProfile(p: Profile): void {
  memProfile = p;
  try {
    localStorage.setItem('nb_profile', JSON.stringify(p));
  } catch {
    /* kept in memory only */
  }
}
