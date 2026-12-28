import { episodePath } from "./kodikUrl.ts";
import type { Episode, KodikTranslation, TitleDetails, TitleSummary, TorrentRelease } from "./types";

type Player = { origin_key: string; path: string };
type Timing = { start?: number; stop?: number; end?: number };
type Entry = {
  id: string; label: string; title?: string; duration?: number; available: boolean;
  player?: Player; preview?: string; screenshots?: string[]; opening?: Timing; ending?: Timing;
};
type Source = {
  provider: string; material_id: string; title_ru: string; available: boolean;
  translation?: KodikTranslation; quality?: string; player?: Player;
  seasons?: { label: string; available: boolean; episodes: Entry[] }[];
  torrents?: TorrentRelease[]; screenshots?: string[];
};
export type CatalogTitle = TitleSummary & {
  title_id: string; poster?: string; preview?: string; backdrops?: string[];
  available_episodes?: number; sources: Source[]; age?: { label?: string; rating_mpaa?: string };
  ratings?: {source: string; score: number}[]; studios?: string[]; countries?: string[];
};
export type Voice = {
  id: string; translation: KodikTranslation; quality?: string; episodes: Episode[];
};

const compareLabels = (a: {label: string}, b: {label: string}) =>
  String(a.label).localeCompare(String(b.label), "en", { numeric: true });

function safePath(player?: Player) {
  if (player?.origin_key !== "kodik_player" || !player.path.startsWith("/") || player.path.startsWith("//")) return;
  return episodePath(player.path) === player.path ? player.path : undefined;
}

export function localCard(title: CatalogTitle, serverUrl: string, preferred?: string) {
  const base = serverUrl.trim().replace(/\/+$/, "");
  const image = (id?: string, width = 480) =>
    id && /^[a-f0-9]{64}$/.test(id) ? `${base}/api/v1/media/${id}/${width}` : null;
  const ani = title.sources.filter(s => s.provider === "anilibria" && s.available);
  const release = ani.find(s => s.material_id === preferred) ?? ani[0];
  const summary: TitleSummary = {
    id: title.title_id, title_ru: title.title_ru, title_en: title.title_en,
    provider: release ? "anilibria" : "kodik", poster_url: image(title.poster),
    backdrop: image(title.backdrops?.[0], 1920) ?? image(title.preview),
    year: title.year, season: title.season, status: title.status, genres: title.genres ?? [],
    format: title.format, episodes_count: title.available_episodes ?? null,
    kodik_id: title.kodik_id, aliases: title.aliases, kinopoisk_id: title.kinopoisk_id,
    shikimori_id: title.shikimori_id,
    variants: ani.length > 1 ? ani.map(s => ({ id: s.material_id, title: s.title_ru })) : undefined,
  };
  const details: TitleDetails = {
    summary, description: title.synopsis ?? null, type_label: title.format ?? null,
    age_rating: title.age?.label ?? title.age?.rating_mpaa ?? null,
    shikimori_id: title.shikimori_id, release_id: release?.material_id,
    metadata: [title.status, title.format, ...(title.studios ?? []), ...(title.countries ?? []),
      ...(title.ratings ?? []).map(r => `${r.source} · ${r.score}`)].filter((v): v is string => !!v),
  };

  function episodes(source: Source): Episode[] {
    const kodik = source.provider === "kodik";
    const list: Episode[] = [];
    for (const season of [...(source.seasons ?? [])].sort(compareLabels)) {
      if (!season.available) continue;
      for (const ep of [...season.episodes].sort(compareLabels)) {
        const path = kodik ? safePath(ep.player) : undefined;
        if (!ep.available || (kodik && !path)) continue;
        list.push({
          id: JSON.stringify([source.provider, source.material_id, season.label, ep.id]),
          season: season.label, label: ep.label, source_episode_id: ep.id,
          number: Number(ep.label) || list.length + 1, name: ep.title ?? null,
          preview_url: image(ep.preview) ?? image(ep.screenshots?.[0]),
          duration_sec: ep.duration ?? null, kodik_path: path, catalog_server: base,
          skips: {
            opening_start: ep.opening?.start ?? null, opening_end: ep.opening?.stop ?? ep.opening?.end ?? null,
            ending_start: ep.ending?.start ?? null, ending_end: ep.ending?.stop ?? ep.ending?.end ?? null,
          },
        });
      }
    }
    const film = safePath(source.player);
    if (kodik && !source.seasons?.length && film?.startsWith("/video/")) {
      list.push({ id: source.material_id, number: 1, label: "1", season: "1", name: null,
        preview_url: image(source.screenshots?.[0]), duration_sec: null, skips: null,
        kodik_path: film, catalog_server: base });
    }
    return list;
  }
  const voices: Voice[] = title.sources.filter(s => s.provider === "kodik" && s.available)
    .map(s => ({ id: s.material_id, quality: s.quality, episodes: episodes(s),
      translation: { id: s.translation?.id ?? 0, title: s.translation?.title || "Kodik", type: s.translation?.type ?? "" } }));
  return { details, episodes: release ? episodes(release) : [], voices, torrents: release?.torrents ?? [] };
}

export function sameEpisode(a: Episode, b: Episode) {
  return (a.season ?? "1") === (b.season ?? "1") && (a.label ?? String(a.number)) === (b.label ?? String(b.number));
}
