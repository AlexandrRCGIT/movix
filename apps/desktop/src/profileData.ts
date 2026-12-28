import type { Episode, TitleSummary } from "./types";
import type { ProfileProgress, ProfileRecord } from "./components/profileTypes";

// Always rehydrate media from the local catalog. Never sync player URLs.
export function compact(t: TitleSummary): TitleSummary {
  const { id, provider, title_ru, title_en, year, season, status, episodes_count, genres } = t;
  return { id, provider, title_ru, title_en, year, season, status, episodes_count, genres, poster_url: null };
}

function episodeField(ep: Episode): `episode:${string}` | undefined {
  const season = ep.season ?? "1", label = ep.label ?? String(ep.number);
  const numeric = (s: string) => /^\d+$/.test(s) && Number(s) <= 4294967295;
  if (numeric(season) && numeric(label)) return `episode:${season}:${label}`;
}

export function resumeAt(record: ProfileRecord | undefined, ep: Episode) {
  const key = episodeField(ep);
  const latest = record?.progress;
  const p = (key && record?.[key]) ??
    (String(latest?.season ?? 1) === (ep.season ?? "1") &&
     String(latest?.episode) === (ep.label ?? String(ep.number)) ? latest : null);
  const position = p?.position_sec;
  return !p?.watched && typeof position === "number" && Number.isFinite(position) && position > 0 ? position : 0;
}

export function progressPatch(ep: Episode, provider: string, voice: string, release: string | undefined,
  position: number, duration: number) {
  const key = episodeField(ep);
  const progress: ProfileProgress = {
    provider, voice, release_id: release, episode_id: ep.source_episode_id,
    season: ep.season ?? "1", episode: ep.label ?? String(ep.number),
    updated_at: Math.floor(Date.now() / 1000), position_sec: position, duration_sec: duration,
    watched: duration > 0 && position >= duration * 0.9,
  };
  return { progress, watched: progress.watched, ...(key ? { [key]: progress } : {}) };
}

export function clearHistory(record: ProfileRecord) {
  const fields = Object.keys(record).filter(k => k.startsWith("episode:"));
  return { progress: null, watched: null, ...Object.fromEntries(fields.map(k => [k, null])) };
}
