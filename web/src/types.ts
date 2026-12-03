export type Mood = 'positive' | 'neutral' | 'negative';
export type MoodFilter = 'all' | Mood;
export type Theme = 'clean' | 'editorial' | 'terminal' | 'bold';
export const THEMES: readonly Theme[] = ['clean', 'editorial', 'terminal', 'bold'];

/** Same shape the Rust collector writes to docs/data/news.json. */
export interface Story {
  title: string;
  link: string;
  source: string;
  summary: string;
  published: string;
  outlets: number;
  also_covered_by: string[];
  sentiment: Mood;
}

export interface SavedStory extends Story {
  _sector: string;
  _region: string;
}

export interface Sector {
  id: string;
  name: string;
  stories: Record<string, Story[]>;
}

export interface News {
  generated_at: string;
  offline_sample: boolean;
  regions: Record<string, string>;
  sectors: Sector[];
}

export interface State {
  region: string;
  view: string; // 'overview' | 'saved' | a sector id
  filter: MoodFilter;
  query: string;
}
