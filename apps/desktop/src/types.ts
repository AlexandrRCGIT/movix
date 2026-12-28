export type Rating = { source: string; score: number | string | null };

export interface TitleSummary {
  ratings?: Rating[] | null;
  shikimori_id?: string | null;
  kinopoisk_id?: string | null;
  kodik_id?: string;
  aliases?: string[];
  variants?: { id: string; title: string }[];
  backdrop?: string | null;
  format?: string | null;
  synopsis?: string | null;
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
  release_id?: string;
  metadata?: string[];
  banner_url?: string | null;
  summary: TitleSummary;
  description: string | null;
  age_rating: string | null;
  type_label: string | null;
  shikimori_id?: string | null;
}

export interface SkipTimestamps {
  opening_start: number | null;
  opening_end: number | null;
  ending_start: number | null;
  ending_end: number | null;
}

export interface Episode {
  resume_sec?: number;
  season?: string;
  label?: string;
  catalog_server?: string;
  source_episode_id?: string;
  id: string;
  number: number;
  name: string | null;
  preview_url: string | null;
  duration_sec: number | null;
  skips: SkipTimestamps | null;
  kodik_path?: string;
  kodik_origin?: string;
  stream_url?: string | null;
}

export interface TorrentRelease {
  id: number;
  label: string;
  magnet?: string;
  size: number;
  seeders?: number;
  quality: string;
  codec: string;
  description: string | null;
}

export interface TorrentFile {
  file_idx: number;
  name: string;
  length: number;
  stream_url: string;
}

export interface TorrentSession {
  torrent_id: number;
  name: string;
  files: TorrentFile[];
}

export interface KodikTranslation {
  id: number;
  title: string;
  type: "voice" | "subtitles" | string;
}

export interface KodikEpisodeData {
  link: string;
  title?: string;
  screenshots?: string[];
}

export interface KodikSeason {
  link: string;
  episodes?: Record<string, string | KodikEpisodeData>;
}

export interface KodikMaterialData {
  anime_description?: string;
  title?: string;
  title_en?: string;
  description?: string;
  poster_url?: string;
  year?: number;
  all_genres?: string[];
  genres?: string[];
  kinopoisk_rating?: number;
  imdb_rating?: number;
  rating_mpaa?: string;
}

export interface KodikResult {
  player_origin?: string;
  id: string;
  type: string;
  link: string;
  title: string;
  title_orig?: string;
  year?: number;
  kinopoisk_id?: string;
  imdb_id?: string;
  quality?: string;
  translation: KodikTranslation;
  seasons?: Record<string, KodikSeason>;
  screenshots?: string[];
  material_data?: KodikMaterialData;
  episodes_count?: number;
  last_season?: number;
  last_episode?: number;
}

export interface KodikSearchResponse {
  player_origin?: string;
  results?: KodikResult[];
  next_page?: string | null;
}

export interface StreamSource {
  kind: "hls" | "mp4" | "torrent";
  quality: string;
  url: string;
  label: string | null;
}

export interface PlayerStateDto {
  session_id: number;
  sequence: number;
  phase: "closed" | "loading" | "restoring" | "waiting" | "playing" | "paused" | "ended" | "error";
  target_sec: number;
  preset: string;
  initialized: boolean;
  video_ready: boolean;
  position_sec: number;
  duration_sec: number;
  paused: boolean;
  volume: number;
  speed: number;
  eof_reached: boolean;
  cache_duration_sec: number;
  buffering: boolean;
}

export interface CatalogManifest {
  dataset_id: string;
  schema_version: number;
  revision: number;
  min_from: number;
  published_at: string;
  snapshot_bytes: number;
  snapshot_sha256: string;
}

export interface CatalogHeader {
  dataset_id: string;
  schema_version: number;
  from: number | null;
  to: number;
  count: number;
}

export type CatalogOperation =
  | { op: "upsert"; title_id: string; title: { title_id: string; sources: unknown[] } }
  | { op: "delete"; title_id: string };

export interface ProviderConfig {
  version: number;
  origins: { kodik_player: string };
}
