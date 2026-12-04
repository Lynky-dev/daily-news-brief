export type Mood = 'positive' | 'neutral' | 'negative';
export type MoodFilter = 'all' | Mood;

/** Same shape the Rust collector writes to docs/data/news.json. */
export interface Story {
  title: string;
  link: string;
  source: string;
  summary: string;
  /** Short description read from the article page. May be empty. */
  description?: string;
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
  view: string; // 'foryou' | 'overview' | 'saved' | a sector id
  filter: MoodFilter;
  query: string;
}

export interface TrendItem { title: string; link: string; note: string }
export interface TrendGroup { id: string; label: string; region: string; items: TrendItem[] }
export interface Trending { generated_at: string; groups: TrendGroup[] }
