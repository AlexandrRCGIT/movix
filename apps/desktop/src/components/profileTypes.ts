import type { TitleSummary } from "../types";

export interface ProfileProgress {
  updated_at?: number;
  release_id?: string;
  provider?: string;
  episode_id?: string;
  position_sec?: number | null;
  duration_sec?: number | null;
  season?: number | string | null;
  episode?: number | string | null;
  voice?: string | null;
  watched?: boolean;
}

export interface ProfileRecord {
  title_id: string;
  legacy?: { provider: string; anime_id: string };
  [key: `episode:${string}`]: ProfileProgress | undefined;
  favorite?: boolean;
  watched?: boolean;
  status?: string | null;
  progress?: ProfileProgress | null;
  summary?: TitleSummary | null;
}

export interface ProfileConflict {
  title_id: string;
  field: string;
  local: unknown;
  remote: unknown;
}
