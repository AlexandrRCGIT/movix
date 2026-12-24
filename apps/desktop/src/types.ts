export interface TitleSummary {
  id: string;
  provider: string;
  title_ru: string;
  title_en: string | null;
  poster_url: string | null;
  year: number | null;
  season: string | null;
  status: string | null;
  episodes_count: number | null;
  genres: string[];
}

export interface TitleDetails {
  summary: TitleSummary;
  description: string | null;
  age_rating: string | null;
  type_label: string | null;
}

export interface SkipTimestamps {
  opening_start: number | null;
  opening_end: number | null;
  ending_start: number | null;
  ending_end: number | null;
}

export interface Episode {
  id: string;
  number: number;
  name: string | null;
  preview_url: string | null;
  duration_sec: number | null;
  skips: SkipTimestamps | null;
}

export interface StreamSource {
  kind: "hls" | "mp4" | "torrent";
  quality: string;
  url: string;
  label: string | null;
}
