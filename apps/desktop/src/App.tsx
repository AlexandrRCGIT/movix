import { transitionView, useSelectionTrack } from "./components/motion";
import { useSmoothScroll } from "./components/useSmoothScroll";
import { MenuSelect } from "./components/MenuSelect";
import { EpisodeSearch, searchEpisodes } from "./components/EpisodeSearch";
import { episodePath, playerOrigin } from "./kodikUrl";
import { mergeTitles, readLibrary, storeLibrary, useDiscovery } from "./components/useDiscovery";
import { useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Bookmark,
  History,
  LayoutGrid,
  Mic,
  Play,
  Search,
  Settings,
  Users,
  ArrowLeft,
  CheckCircle2,
  X,
  XCircle,
} from "lucide-react";
import { dictionaries, type Locale } from "./i18n";
import { Artwork } from "./components/Artwork";
import { PlayerOverlay, type VoiceoverOption } from "./components/PlayerOverlay";
import { CatalogDiscoveryView } from "./components/CatalogDiscoveryView";
import type {
  Episode,
  KodikResult,
  KodikSearchResponse,
  TitleDetails,
  TitleSummary,
  TorrentRelease,
  TorrentSession,
} from "./types";

type Tab = "catalog" | "favorites" | "watched" | "watchParty" | "settings";

function loadFavorites(): Set<string> {
  try {
    const raw = localStorage.getItem("movex_favorites");
    if (!raw) return new Set();
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? new Set(arr.filter((v): v is string => typeof v === "string")) : new Set();
  } catch {
    return new Set();
  }
}

// Each new Kodik response has new material objects and can change the origin.
const episodeCache = new WeakMap<KodikResult, Episode[]>();

export function App() {
  useSmoothScroll();
  const [locale, setLocale] = useState<Locale>("ru");
  const t = dictionaries[locale];

  const [tab, setTab] = useState<Tab>("catalog");
  const [favorites, setFavorites] = useState<Set<string>>(() => loadFavorites());
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const [serverUrl, setServerUrl] = useState<string>(
    () => localStorage.getItem("movex_server_url") || "http://localhost:8080",
  );
  const [serverOnline, setServerOnline] = useState<boolean | null>(null);
  const [cacheStats, setCacheStats] = useState<{
    size_bytes: number;
    file_count: number;
    limit_bytes: number;
  } | null>(null);
  const [cacheClearedMsg, setCacheClearedMsg] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");

  const opening = useRef(0);
  const [openingId, setOpeningId] = useState<string | null>(null);
  const [selectedTitle, setSelectedTitle] = useState<TitleDetails | null>(null);
  const [episodeQuery, setEpisodeQuery] = useState("");
  const [episodes, setEpisodes] = useState<Episode[]>([]);
  const [sourceTab, setSourceTab] = useState<"anilibria" | "kodik" | "torrent">("anilibria");
  const [torrents, setTorrents] = useState<TorrentRelease[]>([]);
  const [torrentLoading, setTorrentLoading] = useState(false);
  const [torrentError, setTorrentError] = useState<string | null>(null);
  const [activeTorrentSession, setActiveTorrentSession] = useState<TorrentSession | null>(null);
  const [torrentCacheStats, setTorrentCacheStats] = useState<{
    size_bytes: number;
    file_count: number;
  } | null>(null);
  const [kodikResults, setKodikResults] = useState<KodikResult[]>([]);
  const [kodikLoading, setKodikLoading] = useState(false);
  const [kodikError, setKodikError] = useState<"kodikOffline" | "kodikNotConfigured" | "kodikFailed" | null>(null);
  const [selectedKodikId, setSelectedKodikId] = useState<string>("");
  const [playingEpisode, updateEpisode] = useState<Episode | null>(null);
  const [actionAt, setActionAt] = useState(0);
  const returnScroll = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (!playingEpisode && returnScroll.current !== null) {
      window.scrollTo({ top: returnScroll.current, behavior: "instant" });
      returnScroll.current = null;
    }
  }, [playingEpisode]);
  const setPlayingEpisode = (ep: Episode | null, at = performance.now()) => {
    if (!playingEpisode && ep) returnScroll.current = window.scrollY;
    setActionAt(at);
    updateEpisode(ep);
  };
  const [roomCode, setRoomCode] = useState("");

  const [catalogServer, setCatalogServer] = useState(serverUrl.trim());
  const deferredSearch = useDeferredValue(searchQuery.trim());
  const query = tab === "catalog" ? deferredSearch : "";
  const catalog = useDiscovery(query, catalogServer);
  const navTrack = useSelectionTrack(playingEpisode ? "player" : selectedTitle ? "detail" : tab, locale);
  const providerTrack = useSelectionTrack(!playingEpisode && selectedTitle ? selectedTitle.summary.id + sourceTab : "", locale);
  const [saved, setSaved] = useState(() => readLibrary("movex_bookmarks"));
  const [history, setHistory] = useState(() => readLibrary("movex_history"));
  const preferences = useMemo(() =>
    mergeTitles(saved, history, catalog.all.filter(t => favorites.has(t.id))),
    [saved, history, catalog.all, favorites]);
  const toggleFavorite = (item: TitleSummary) => {
    const next = new Set(favorites);
    const list = saved.filter(t => t.id !== item.id);
    if (next.has(item.id)) next.delete(item.id);
    else { next.add(item.id); list.unshift(item); }
    setFavorites(next);
    setSaved(list);
    storeLibrary("movex_bookmarks", list);
    localStorage.setItem("movex_favorites", JSON.stringify([...next]));
  };
  const remember = (item: TitleSummary) => {
    const list = mergeTitles([item],history).slice(0,100);
    setHistory(list);
    storeLibrary("movex_history", list);
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        ++opening.current;
        setOpeningId(null);
        setSelectedTitle(null);
        setTab("catalog");
        requestAnimationFrame(() => searchInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const resetSearch = () => { setSearchQuery(""); setError(null); };

  const refreshCacheStats = async () => {
    try {
      const [stats, tStats] = await Promise.all([
        invoke<{
          size_bytes: number;
          file_count: number;
          limit_bytes: number;
        }>("get_image_cache_stats"),
        invoke<{ size_bytes: number; file_count: number }>("get_torrent_cache_stats"),
      ]);
      setCacheStats(stats);
      setTorrentCacheStats(tStats);
    } catch {
      // ignore
    }
  };

  const handleClearTorrentCache = async () => {
    await invoke("clear_torrent_cache");
    setActiveTorrentSession(null);
    await refreshCacheStats();
  };

  const loadTorrentsForTitle = async (details: TitleDetails) => {
    setSourceTab("torrent");
    if (torrents.length > 0 || activeTorrentSession) return;
    setTorrentLoading(true);
    setTorrentError(null);
    try {
      const list = await invoke<TorrentRelease[]>("get_title_torrents", {
        id: details.summary.id,
      });
      setTorrents(list);
    } catch (err) {
      setTorrentError(String(err));
    } finally {
      setTorrentLoading(false);
    }
  };

  const openTorrentLink = async (url: string, fallbackMagnet?: string) => {
    const started = performance.now();
    setTorrentLoading(true);
    setTorrentError(null);
    try {
      const session = await invoke<TorrentSession>("torrent_open", {
        url,
        fallbackMagnet: fallbackMagnet ?? null,
      });
      setActiveTorrentSession(session);
      if (session.files.length === 1) {
        const f = session.files[0];
        setPlayingEpisode({
          id: `torrent:${session.torrent_id}:${f.file_idx}`,
          number: 1,
          name: f.name,
          preview_url: null,
          duration_sec: null,
          skips: null,
          stream_url: f.stream_url,
        }, started);
      }
    } catch (err) {
      setTorrentError(String(err));
    } finally {
      setTorrentLoading(false);
    }
  };

  useEffect(() => {
    if (tab === "settings") {
      setCacheClearedMsg(false);
      refreshCacheStats();
    }
  }, [tab]);

  const handleClearCache = async () => {
    await invoke("clear_image_cache");
    setCacheClearedMsg(true);
    await refreshCacheStats();
  };

  function navigate(next: Tab) {
    ++opening.current;
    setOpeningId(null);
    if (next === tab && !selectedTitle) {
      window.scrollTo({ top: 0 });
      return;
    }
    const back = !!selectedTitle && next === tab;
    const request = opening.current;
    transitionView(() => {
      if (request !== opening.current) return;
      setSelectedTitle(null);
      setTab(next);
      setError(null);
      if (next === "settings" || next === "watchParty") window.scrollTo({ top: 0, behavior: "instant" });
    }, back ? "back" : "page");
  }

  const openTitle = async (id: string) => {
    const attempt = ++opening.current;
    setOpeningId(id);
    const item = catalog.all.find(t => t.id === id) ??
      catalog.all.find(t => t.variants?.some(v => v.id === id)) ??
      [...saved, ...history].find(t => t.id === id);
    setError(null);
    try {
      const onlyKodik = item?.provider === "kodik";
      const [details, eps]: [TitleDetails, Episode[]] = onlyKodik
        ? [{ summary: item, description: null, age_rating: null,
            type_label: item.format ?? null, shikimori_id: item.shikimori_id }, []]
        : await invoke<[TitleDetails, Episode[]]>("title_bundle", { id });
      if (attempt !== opening.current) return;
      if (item && !onlyKodik) {
        details.summary = { ...item, ...details.summary, poster_url: details.summary.poster_url || item.poster_url };
        if ("shikimori_id" in item) details.shikimori_id = item.shikimori_id;
      }
      transitionView(() => {
        if (attempt !== opening.current) return;
        setOpeningId(null);
        ++kodikRequest.current;
        setKodikLoading(false);
        setEpisodeQuery("");
        setSelectedTitle(details);
        window.scrollTo({ top: 0, behavior: "instant" });
        setEpisodes(eps);
        setSourceTab(onlyKodik ? "kodik" : "anilibria");
        setKodikResults([]);
        setSelectedKodikId("");
        setKodikError(null);
        setTorrents([]);
        setTorrentError(null);
        setActiveTorrentSession(null);
        if (onlyKodik) void requestKodik(details);
      }, "forward");
    } catch (err) {
      if (attempt !== opening.current) return;
      setOpeningId(null);
      setError(String(err));
    }
  };

  // A tab click can arrive while the voiceover preload is still in flight.
  const kodikRequest = useRef(0);
  const requestKodik = async (details: TitleDetails) => {
    const request = ++kodikRequest.current;
    setKodikLoading(true);
    setKodikError(null);
    try {
      const kinopoisk = !details.shikimori_id ? details.summary.kinopoisk_id : null;
      const materialId = !details.shikimori_id && !kinopoisk ? details.summary.kodik_id : null;
      const res = await invoke<KodikSearchResponse>("kodik_search", {
        serverUrl: serverUrl.trim(),
        materialId: materialId ?? null,
        title: details.shikimori_id || kinopoisk || materialId ? null : details.summary.title_ru,
        shikimoriId: details.shikimori_id ?? null,
        kinopoiskId: kinopoisk ?? null,
        types: "anime,anime-serial",
      });
      if (request !== kodikRequest.current) return;
      const list = (res.results ?? []).flatMap(item => {
        const origin = playerOrigin(res.player_origin ?? item.link);
        return origin ? [{ ...item, player_origin: origin }] : [];
      });
      const meta = list[0]?.material_data;
      if (details.summary.provider === "kodik" && meta) {
        setSelectedTitle(current => current === details ?
          { ...details, description: meta.anime_description ?? meta.description ?? null } : current);
      }
      setKodikResults(list);
      setSelectedKodikId(list[0]?.id ?? "");
    } catch (err) {
      if (request !== kodikRequest.current) return;
      setKodikError(err === "server_unavailable" ? "kodikOffline" :
        err === "provider_not_configured" ? "kodikNotConfigured" : "kodikFailed");
    } finally {
      if (request === kodikRequest.current) setKodikLoading(false);
    }
  };

  const loadKodikForTitle = (details: TitleDetails) => {
    setSourceTab("kodik");
    if (!kodikLoading && !kodikResults.length) void requestKodik(details);
  };

  // Load alternate voices only once playback starts or the user requests Kodik.
  useEffect(() => {
    if (playingEpisode && sourceTab === "anilibria" && selectedTitle?.summary.kodik_id &&
        !kodikLoading && !kodikResults.length && !kodikError) void requestKodik(selectedTitle);
  }, [playingEpisode, selectedTitle, sourceTab]);

  const buildKodikEpisodes = (item: KodikResult | undefined): Episode[] => {
    if (!item?.player_origin) return [];
    const cached = episodeCache.get(item);
    if (cached) return cached;
    if (item.seasons) {
      const seasonKeys = Object.keys(item.seasons).sort((a, b) => Number(a) - Number(b));
      const list: Episode[] = [];
      for (const sk of seasonKeys) {
        const epsMap = item.seasons[sk]?.episodes ?? {};
        const epKeys = Object.keys(epsMap).sort((a, b) => Number(a) - Number(b));
        for (const ek of epKeys) {
          const raw = epsMap[ek];
          const path = episodePath(typeof raw === "string" ? raw : raw.link);
          if (!path) continue;
          const previewUrl =
            typeof raw === "string" ? null : (raw.screenshots?.[0] ?? null);
          const epTitle = typeof raw === "string" ? null : (raw.title ?? null);
          list.push({
            id: `${item.id}:s${sk}e${ek}`,
            number: Number(ek) || list.length + 1,
            name: epTitle ?? (seasonKeys.length > 1 ? `S${sk}E${ek}` : null),
            preview_url: previewUrl,
            duration_sec: null,
            skips: null,
            kodik_path: path,
            kodik_origin: item.player_origin,
          });
        }
      }
      if (list.length > 0) {
        episodeCache.set(item, list);
        return list;
      }
    }
    const path = episodePath(item.link);
    if (!path) return [];
    return [
      {
        id: `${item.id}:1`,
        number: 1,
        name: null,
        preview_url: item.screenshots?.[0] ?? null,
        duration_sec: null,
        skips: null,
        kodik_path: path,
        kodik_origin: item.player_origin,
      },
    ];
  };

  const checkServer = async () => {
    setCatalogServer(serverUrl.trim());
    localStorage.setItem("movex_server_url", serverUrl);
    try {
      const ok = await invoke<boolean>("check_server_health", { serverUrl });
      setServerOnline(ok);
    } catch {
      setServerOnline(false);
    }
  };

  const banner = selectedTitle?.banner_url || selectedTitle?.summary.backdrop ||
    kodikResults[0]?.screenshots?.[0] || episodes.find(ep => ep.preview_url)?.preview_url ||
    buildKodikEpisodes(kodikResults[0]).find(ep => ep.preview_url)?.preview_url;
  const activeEpisodes = sourceTab === "kodik"
    ? buildKodikEpisodes(kodikResults.find(r => r.id === selectedKodikId))
    : episodes;
  const visibleEpisodes = searchEpisodes(activeEpisodes, episodeQuery);
  if (playingEpisode && selectedTitle) {
    const currentIdx = activeEpisodes.findIndex((e) => e.id === playingEpisode.id);
    const prevEp = currentIdx > 0 ? activeEpisodes[currentIdx - 1] : null;
    const nextEp =
      currentIdx >= 0 && currentIdx + 1 < activeEpisodes.length
        ? activeEpisodes[currentIdx + 1]
        : null;

    const voiceovers: VoiceoverOption[] = [
      ...(episodes.some((e) => e.number === playingEpisode.number)
        ? [{ id: "anilibria", label: "AniLibria" }]
        : []),
      ...kodikResults
        .filter((r) => buildKodikEpisodes(r).some((e) => e.number === playingEpisode.number))
        .map((r) => ({
          id: r.id,
          label: `${r.translation.title}${r.translation.type === "subtitles" ? " (Sub)" : ""}`,
        })),
    ];

    const activeVoiceoverId = sourceTab === "anilibria" ? "anilibria" : selectedKodikId;

    const handleChangeVoiceover = (voiceoverId: string) => {
      if (voiceoverId === "anilibria") {
        const match = episodes.find((e) => e.number === playingEpisode.number);
        if (match) {
          setSourceTab("anilibria");
          setPlayingEpisode(match);
        }
        return;
      }
      const targetResult = kodikResults.find((r) => r.id === voiceoverId);
      const match = buildKodikEpisodes(targetResult).find(
        (e) => e.number === playingEpisode.number,
      );
      if (targetResult && match) {
        setSourceTab("kodik");
        setSelectedKodikId(targetResult.id);
        setPlayingEpisode(match);
      }
    };

    return (
      <PlayerOverlay
        locale={locale}
        backdrop={banner || selectedTitle.summary.poster_url}
        actionAt={actionAt}
        onStarted={() => remember(selectedTitle.summary)}
        titleId={selectedTitle.summary.id}
        titleName={selectedTitle.summary.title_ru}
        episode={playingEpisode}
        episodes={activeEpisodes}
        onSelectEpisode={(ep) => setPlayingEpisode(ep)}
        hasPrevEpisode={Boolean(prevEp)}
        onPrevEpisode={() => {
          if (prevEp) setPlayingEpisode(prevEp);
        }}
        hasNextEpisode={Boolean(nextEp)}
        onNextEpisode={() => {
          if (nextEp) setPlayingEpisode(nextEp);
        }}
        onClose={() => setPlayingEpisode(null)}
        voiceovers={voiceovers}
        activeVoiceoverId={activeVoiceoverId}
        onChangeVoiceover={handleChangeVoiceover}
        labels={{
          back: t.title.back,
          episode: t.title.episode,
          episodes: t.player.episodes,
          autoplay: t.player.autoplay,
          skipOpening: t.player.skipOpening,
          skipEnding: t.player.skipEnding,
          nextEpisodeIn: t.player.nextEpisodeIn,
          nextEpisodeNow: t.player.nextEpisodeNow,
          cancel: t.player.cancel,
          quality: t.player.quality,
          upscale: t.player.upscale,
          voiceover: t.player.voiceover,
          buffering: t.player.buffering,
          playNow: t.player.playNow,
          retry: t.player.retry,
          playbackError: t.player.playbackError,
          regionError: t.player.regionError,
        }}
      />
    );
  }

  return (
    <div className="movex min-h-screen flex flex-col bg-dark-surface text-dark-on-surface select-none">
      {/* Shared macOS / Apple TV+ Translucent Vibrancy Toolbar */}
      <header className="sticky top-0 z-40 h-14 bg-dark-surface-container-lowest/80 backdrop-blur-2xl border-b border-dark-outline-variant/60 px-6 flex items-center justify-between gap-4">
        {/* Left: MoveX Brand */}
        <button
          type="button"
          onClick={() => navigate("catalog")}
          className="flex items-center gap-2 shrink-0 cursor-pointer"
        >
          <span className="w-7 h-7 rounded-lg bg-dark-primary text-dark-on-primary flex items-center justify-center">
            <Play className="h-3.5 w-3.5 fill-current ml-0.5" />
          </span>
          <span className="font-headline text-[16px] leading-[22px] font-bold text-dark-on-surface tracking-[-0.1px]">
            {t.appName}
          </span>
        </button>

        {/* Center: Apple Segmented Pill Navigation */}
        <nav aria-label="Разделы приложения" className="hidden md:flex items-center">
          <div
            ref={navTrack}
            role="tablist"
            aria-label="Разделы приложения"
            className="selection-track inline-flex items-center gap-1 p-1 rounded-full bg-dark-surface-container-low/80 border border-dark-outline-variant/60"
          >
            <NavTab
              active={tab === "catalog" && !selectedTitle}
              icon={<LayoutGrid className="h-3.5 w-3.5" />}
              label={t.nav.catalog}
              onClick={() => navigate("catalog")}
            />
            <NavTab
              active={tab === "favorites" && !selectedTitle}
              icon={<Bookmark className="h-3.5 w-3.5" />}
              label={locale === "ru" ? "Избранное" : "Favorites"}
              onClick={() => navigate("favorites")}
            />
            <NavTab
              active={tab === "watched" && !selectedTitle}
              icon={<History className="h-3.5 w-3.5" />}
              label={locale === "ru" ? "История" : "History"}
              onClick={() => navigate("watched")}
            />
            <NavTab
              active={tab === "watchParty" && !selectedTitle}
              icon={<Users className="h-3.5 w-3.5" />}
              label={locale === "ru" ? "Комнаты" : "Rooms"}
              onClick={() => navigate("watchParty")}
            />
          </div>
        </nav>

        {/* Right: Pill Search, Settings & Locale */}
        <div className="flex items-center gap-2 shrink-0">
          <form
            role="search"
            onSubmit={(e) => {
              e.preventDefault();
              navigate("catalog");
              setError(null);
            }}
            className="relative flex items-center w-52 sm:w-64 bg-dark-surface-container-low/90 border border-dark-outline-variant/60 rounded-full px-3 py-1 focus-within:border-dark-tertiary focus-within:bg-dark-surface-container transition-colors"
          >
            <Search className="h-3.5 w-3.5 text-dark-on-surface-variant mr-2 shrink-0" />
            <input
              ref={searchInputRef}
              type="search"
              aria-label="Поиск тайтлов"
              value={searchQuery}
              onChange={e => {
                ++opening.current;
                setOpeningId(null);
                setSearchQuery(e.target.value);
                setSelectedTitle(null);
                setTab("catalog");
                setError(null);
              }}
              placeholder={t.catalog.searchPlaceholder}
              className="w-full bg-transparent border-0 p-0 text-[13px] text-dark-on-surface placeholder:text-dark-on-surface-variant focus:outline-none"
            />
            {searchQuery ? (
              <button
                type="button"
                onClick={resetSearch}
                title={t.catalog.clearSearch}
                aria-label={t.catalog.clearSearch}
                className="ml-1 p-0.5 rounded-full text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container-high transition-colors cursor-pointer"
              >
                <X className="h-3 w-3" />
              </button>
            ) : (
              <kbd className="ml-2 px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface-variant font-mono text-[10px] font-medium shrink-0">
                {/Mac/.test(navigator.platform) ? "⌘K" : "Ctrl K"}
              </kbd>
            )}
          </form>

          <button
            type="button"
            aria-label={t.nav.settings}
            onClick={() => navigate("settings")}
            className={`inline-flex items-center justify-center w-8 h-8 rounded-full border transition-colors cursor-pointer ${
              tab === "settings" && !selectedTitle
                ? "bg-dark-surface-container-high border-dark-outline text-dark-on-surface"
                : "bg-dark-surface-container-low border-dark-outline-variant/60 text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container"
            }`}
          >
            <Settings className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={() => transitionView(() => setLocale(locale === "ru" ? "en" : "ru"))}
            className="h-8 px-2.5 rounded-full bg-dark-surface-container-low border border-dark-outline-variant/60 hover:bg-dark-surface-container text-[11px] font-semibold text-dark-on-surface-variant hover:text-dark-on-surface transition-colors cursor-pointer"
          >
            {locale.toUpperCase()}
          </button>
        </div>
      </header>

      {/* Main Content */}
      {openingId && <div className="title-progress" role="progressbar"
        aria-label={locale === "ru" ? "Загрузка тайтла" : "Loading title"} />}
      <main className="flex-1 overflow-y-auto">
        {selectedTitle ? (
          <div className="detail max-w-5xl mx-auto p-8 space-y-6">
            <div className="detail-banner" aria-hidden="true">
              <Artwork src={banner} fallback={selectedTitle.summary.poster_url} />
            </div>
            <button
              onClick={() => navigate(tab)}
              className="inline-flex items-center gap-2 text-sm text-zinc-400 hover:text-white transition"
            >
              <ArrowLeft className="h-4 w-4" />
              {t.title.back}
            </button>

            <div className="flex flex-col md:flex-row gap-6">
              {selectedTitle.summary.poster_url && (
                <Artwork
                  src={selectedTitle.summary.poster_url} fallback={banner}
                  alt={selectedTitle.summary.title_ru}
                  className="w-52 h-76 object-cover rounded-2xl border border-zinc-800 shadow-xl shrink-0"
                />
              )}
              <div className="space-y-4">
                <div>
                  <h1 className="text-3xl font-bold tracking-tight">
                    {selectedTitle.summary.title_ru}
                  </h1>
                  {selectedTitle.summary.title_en && (
                    <p className="text-zinc-400 mt-1">{selectedTitle.summary.title_en}</p>
                  )}
                </div>

                <div className="flex flex-wrap gap-2">
                  {selectedTitle.summary.year && (
                    <span className="px-2.5 py-1 rounded-lg bg-zinc-800 text-xs text-zinc-300">
                      {selectedTitle.summary.year}
                    </span>
                  )}
                  {selectedTitle.summary.genres.map((g) => (
                    <span
                      key={g}
                      className="px-2.5 py-1 rounded-lg bg-violet-500/10 border border-violet-500/20 text-xs text-violet-300"
                    >
                      {g}
                    </span>
                  ))}
                </div>

                {selectedTitle.description && (
                  <p className="text-sm text-zinc-300 leading-relaxed max-w-2xl">
                    {selectedTitle.description}
                  </p>
                )}
                <div className="flex items-center gap-3">
                  {episodes.length > 0 && sourceTab === "anilibria" && (
                    <button className="detail-play" onClick={() => setPlayingEpisode(episodes[0])}>
                      <Play size={16} fill="currentColor" />{t.title.play}
                    </button>
                  )}
                  <button className="detail-save"
                    aria-pressed={favorites.has(selectedTitle.summary.id)}
                    onClick={() => toggleFavorite(selectedTitle.summary)}>
                    <Bookmark size={16} fill={favorites.has(selectedTitle.summary.id) ? "currentColor" : "none"} />
                    {locale === "ru" ? "Избранное" : "Favorites"}
                  </button>
                </div>
              </div>
            </div>

            <div className="space-y-4 pt-4">
              <div className="episode-toolbar">
                <h2 className="episode-heading">
                  {locale === "ru" ? "Серии" : t.title.episodesList}
                  {sourceTab !== "torrent" && activeEpisodes.length > 0 && (
                    <span>{episodeQuery.trim() ? visibleEpisodes.length + " / " : ""}{activeEpisodes.length}</span>
                  )}
                </h2>
                <div ref={providerTrack} className="selection-track provider-picker" role="group"
                  aria-label={locale === "ru" ? "Источник" : "Source"}>
                  {selectedTitle.summary.provider === "anilibria" && (
                    <button aria-pressed={sourceTab === "anilibria"} onClick={() => setSourceTab("anilibria")}>
                      AniLibria
                    </button>
                  )}
                  <button aria-pressed={sourceTab === "kodik"} onClick={() => loadKodikForTitle(selectedTitle)}>
                    Kodik
                  </button>
                  {selectedTitle.summary.provider === "anilibria" && (
                    <button aria-pressed={sourceTab === "torrent"} onClick={() => loadTorrentsForTitle(selectedTitle)}>
                      {locale === "ru" ? "Торрент" : "Torrent"}
                    </button>
                  )}
                </div>
                {selectedTitle.summary.variants && (
                  <MenuSelect label="AniLibria" value={selectedTitle.summary.id}
                    onChange={id => void openTitle(id)}
                    options={selectedTitle.summary.variants.map(v => ({ id: v.id, label: v.title }))} />
                )}
                {sourceTab === "kodik" && kodikResults.length > 0 && (
                  <MenuSelect label={t.title.voiceover} icon={<Mic size={15}/>} value={selectedKodikId}
                    onChange={id => transitionView(() => setSelectedKodikId(id))}
                    en={locale === "en"} search={locale === "en" ? "Search voiceovers" : "Найти озвучку"}
                    options={kodikResults.map(r => {
                      const shortLabel = r.translation.title + (r.translation.type === "subtitles" ? " (Sub)" : "");
                      const count = r.last_episode ? " · " + r.last_episode + (locale === "en" ? " ep." : " сер.") : "";
                      return { id: r.id, shortLabel, label: shortLabel + count };
                    })} />
                )}
                {sourceTab !== "torrent" && activeEpisodes.length > 0 && (
                  <EpisodeSearch en={locale === "en"} query={episodeQuery} setQuery={setEpisodeQuery}
                    empty={!visibleEpisodes.length}
                    onEnter={() => setPlayingEpisode(visibleEpisodes[0])} />
                )}
              </div>

              <div className="source-content" key={sourceTab}>
                {sourceTab === "torrent" ? (
                  torrentLoading ? (
                    <p className="text-sm text-zinc-400">
                      Загрузка торрент-метаданных (поиск пиров)...
                    </p>
                  ) : torrentError ? (
                    <p className="text-sm text-rose-400">{torrentError}</p>
                  ) : activeTorrentSession ? (
                    <div className="space-y-3">
                      <div className="flex items-center justify-between gap-3">
                        <p className="text-sm font-medium text-zinc-200 truncate">
                          {activeTorrentSession.name}
                        </p>
                        <button
                          onClick={() => setActiveTorrentSession(null)}
                          className="px-3 py-1 rounded-lg bg-zinc-800 hover:bg-zinc-700 text-xs text-zinc-300 shrink-0"
                        >
                          К списку раздач
                        </button>
                      </div>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                        {activeTorrentSession.files.map((f, idx) => (
                          <button
                            key={f.file_idx}
                            onClick={() =>
                              setPlayingEpisode({
                                id: `torrent:${activeTorrentSession.torrent_id}:${f.file_idx}`,
                                number: idx + 1,
                                name: f.name,
                                preview_url: selectedTitle.summary.poster_url,
                                duration_sec: null,
                                skips: null,
                                stream_url: f.stream_url,
                              })
                            }
                            className="flex items-center justify-between gap-3 px-3.5 py-2.5 rounded-xl bg-zinc-900 border border-zinc-800 hover:border-violet-500/50 hover:bg-zinc-800/80 transition text-left"
                          >
                            <div className="min-w-0">
                              <p className="text-xs font-medium text-zinc-100 truncate">{f.name}</p>
                              <p className="text-[11px] text-zinc-500 font-mono mt-0.5">
                                {(f.length / 1024 / 1024).toFixed(0)} MB
                              </p>
                            </div>
                            <Play className="h-3.5 w-3.5 text-violet-400 shrink-0" />
                          </button>
                        ))}
                      </div>
                    </div>
                  ) : torrents.length === 0 ? (
                    <p className="text-sm text-zinc-400">Торренты для этого тайтла не найдены</p>
                  ) : (
                    <div className="space-y-2.5">
                      {torrents.map((tr) => (
                        <button
                          key={tr.id}
                          onClick={() =>
                            openTorrentLink(
                              `https://aniliberty.top/api/v1/anime/torrents/${tr.id}/file`,
                              tr.magnet,
                            )
                          }
                          className="w-full flex items-center justify-between gap-4 px-4 py-3 rounded-xl bg-zinc-900 border border-zinc-800 hover:border-violet-500/50 hover:bg-zinc-800/80 transition text-left"
                        >
                          <div className="min-w-0 space-y-1">
                            <p className="text-sm font-medium text-zinc-100 truncate">{tr.label}</p>
                            <div className="flex flex-wrap gap-2 text-[11px] text-zinc-400 font-mono">
                              {tr.quality && <span>{tr.quality}</span>}
                              {tr.codec && <span>{tr.codec}</span>}
                              <span>{(tr.size / 1024 / 1024 / 1024).toFixed(2)} GB</span>
                              <span className="text-emerald-400">S: {tr.seeders}</span>
                            </div>
                          </div>
                          <Play className="h-4 w-4 text-violet-400 shrink-0" />
                        </button>
                      ))}
                    </div>
                  )
                ) : sourceTab === "kodik" ? (
                  kodikLoading ? (
                    <p className="text-sm text-zinc-400">{t.title.kodikLoading}</p>
                  ) : kodikError ? (
                    <div role="alert" className="flex flex-wrap items-center gap-3 text-sm">
                      <p className="text-zinc-300">{t.title[kodikError]}</p>
                      <button onClick={() => loadKodikForTitle(selectedTitle)}
                        className="rounded-xl bg-violet-600 px-4 py-2 font-medium hover:bg-violet-500">
                        {t.player.retry}
                      </button>
                      {kodikError === "kodikOffline" && (
                        <button onClick={() => navigate("settings")}
                          className="rounded-xl bg-zinc-800 px-4 py-2 hover:bg-zinc-700">
                          {t.nav.settings}
                        </button>
                      )}
                    </div>
                  ) : kodikResults.length === 0 ? (
                    <p className="text-sm text-zinc-400">{t.title.kodikEmpty}</p>
                  ) : (
                    <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-3.5">
                      {visibleEpisodes.map(ep => (
                        <EpisodeCard
                          key={ep.id}
                          episode={ep}
                          fallback={banner || selectedTitle.summary.poster_url}
                          episodeLabel={t.title.episode}
                          onClick={() => setPlayingEpisode(ep)}
                        />
                      ))}
                    </div>
                  )
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-3.5">
                    {visibleEpisodes.map((ep) => {
                      const kodikFallback =
                        kodikResults.length > 0
                          ? buildKodikEpisodes(kodikResults[0]).find((k) => k.number === ep.number)
                              ?.preview_url ?? null
                          : null;
                      const resolvedEp: Episode = ep.preview_url
                        ? ep
                        : {
                            ...ep,
                            preview_url: kodikFallback ?? banner ?? selectedTitle.summary.poster_url,
                          };
                      return (
                        <EpisodeCard
                          key={ep.id}
                          episode={resolvedEp}
                          fallback={ep.preview_url ? banner || selectedTitle.summary.poster_url : selectedTitle.summary.poster_url}
                          episodeLabel={t.title.episode}
                          onClick={() => setPlayingEpisode(resolvedEp)}
                        />
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          </div>
        ) : tab === "catalog" || tab === "favorites" || tab === "watched" ? (
          <CatalogDiscoveryView
            key={tab}
            scope={tab}
            catalog={catalog.all}
            locale={locale}
            titles={tab === "catalog" ? catalog.titles : tab === "watched" ? history :
              mergeTitles(saved, catalog.all).filter(t => favorites.has(t.id))}
            query={query}
            total={tab === "catalog" && !searchQuery ? catalog.total : 0}
            busy={tab === "catalog" && (searchQuery ? catalog.searching : catalog.indexing)}
            error={error || (tab === "catalog" && catalog.failed ? t.catalog.error : null)}
            retry={() => {setError(null);catalog.retry();}}
            resetSearch={resetSearch}
            open={openTitle}
            favorites={favorites}
            preferences={preferences}
            bookmark={toggleFavorite}
          />
        ) : tab === "watchParty" ? (
          <div className="rooms-pane max-w-lg mx-auto mt-16 space-y-6 bg-dark-surface-container-low/60 border border-dark-outline-variant/60 rounded-2xl p-6">
            <div>
              <h1 className="text-xl font-bold">{t.watchParty.title}</h1>
              <p className="text-sm text-zinc-400 mt-1">{t.watchParty.subtitle}</p>
            </div>
            <div className="flex gap-2">
              <input
                value={roomCode}
                onChange={(e) => setRoomCode(e.target.value.toUpperCase())}
                placeholder={t.watchParty.codePlaceholder}
                className="flex-1 px-3.5 py-2 rounded-xl bg-zinc-950 border border-zinc-800 text-sm focus:outline-none focus:border-violet-500"
              />
              <button className="px-4 py-2 rounded-xl bg-violet-600 hover:bg-violet-500 text-sm font-medium transition">
                {t.watchParty.join}
              </button>
            </div>
          </div>
        ) : (
          <div className="settings-pane max-w-xl mx-auto p-8 space-y-6">
            <h1 className="text-2xl font-bold">{t.settings.title}</h1>

            <div className="bg-zinc-900/60 border border-zinc-800 rounded-2xl p-5 space-y-4">
              <div>
                <label className="text-sm font-medium block">{t.settings.serverUrl}</label>
                <p className="text-xs text-zinc-400 mt-1">{t.settings.serverHint}</p>
              </div>
              <div className="flex gap-2">
                <input
                  value={serverUrl}
                  onChange={(e) => setServerUrl(e.target.value)}
                  className="flex-1 px-3.5 py-2 rounded-xl bg-zinc-950 border border-zinc-800 text-sm focus:outline-none focus:border-violet-500"
                />
                <button
                  onClick={checkServer}
                  className="px-4 py-2 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-sm font-medium transition"
                >
                  {t.settings.checkConnection}
                </button>
              </div>
              {serverOnline !== null && (
                <div role="status" key={String(serverOnline)} className="flex items-center gap-2 text-xs">
                  {serverOnline ? (
                    <>
                      <CheckCircle2 className="h-4 w-4 text-emerald-400" />
                      <span className="text-emerald-400">{t.settings.connected}</span>
                    </>
                  ) : (
                    <>
                      <XCircle className="h-4 w-4 text-rose-400" />
                      <span className="text-rose-400">{t.settings.disconnected}</span>
                    </>
                  )}
                </div>
              )}
            </div>

            <div className="bg-zinc-900/60 border border-zinc-800 rounded-2xl p-5 space-y-4">
              <div>
                <h2 className="text-sm font-medium">{t.settings.imageCacheTitle}</h2>
                <p className="text-xs text-zinc-400 mt-1">{t.settings.imageCacheHint}</p>
              </div>
              <div className="flex items-center justify-between gap-4">
                <div className="text-xs text-zinc-300 font-mono">
                  {cacheStats
                    ? `${(cacheStats.size_bytes / 1024 / 1024).toFixed(1)} MB / ${(cacheStats.limit_bytes / 1024 / 1024).toFixed(0)} MB · ${cacheStats.file_count} ${t.settings.imageCacheFiles}`
                    : "..."}
                </div>
                <button
                  onClick={handleClearCache}
                  className="px-4 py-2 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-xs font-medium text-zinc-100 transition"
                >
                  {t.settings.clearCache}
                </button>
              </div>
              {cacheClearedMsg && (
                <p role="status" className="text-xs text-emerald-400">{t.settings.cacheCleared}</p>
              )}
            </div>

            <div className="bg-zinc-900/60 border border-zinc-800 rounded-2xl p-5 space-y-4">
              <div>
                <h2 className="text-sm font-medium">Кэш торрентов (аниме)</h2>
                <p className="text-xs text-zinc-400 mt-1">
                  Временные файлы потокового просмотра раздач AniLibria.
                </p>
              </div>
              <div className="flex items-center justify-between gap-4">
                <div className="text-xs text-zinc-300 font-mono">
                  {torrentCacheStats
                    ? `${(torrentCacheStats.size_bytes / 1024 / 1024).toFixed(1)} MB · ${torrentCacheStats.file_count} файлов`
                    : "..."}
                </div>
                <button
                  onClick={handleClearTorrentCache}
                  className="px-4 py-2 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-xs font-medium text-zinc-100 transition"
                >
                  Очистить кэш
                </button>
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}

function EpisodeCard({
  fallback,
  episode,
  episodeLabel,
  onClick,
}: {
  episode: Episode;
  fallback?: string | null;
  episodeLabel: string;
  onClick: () => void;
}) {
  const durationLabel =
    episode.duration_sec && episode.duration_sec > 0
      ? `${Math.floor(episode.duration_sec / 60)}:${String(Math.floor(episode.duration_sec % 60)).padStart(2, "0")}`
      : null;

  return (
    <button
      onClick={onClick}
      className="group relative aspect-video w-full rounded-2xl overflow-hidden bg-zinc-900 border border-zinc-800/80 hover:border-violet-500/60 transition text-left focus:outline-none"
    >
      <Artwork src={episode.preview_url} fallback={fallback} loading="lazy"
        className="h-full w-full object-cover group-hover:scale-105 transition duration-300" />

      <div className="absolute inset-0 bg-gradient-to-t from-black/85 via-black/20 to-transparent" />

      <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition">
        <div className="h-10 w-10 rounded-full bg-violet-600/90 flex items-center justify-center shadow-lg">
          <Play className="h-4 w-4 text-white fill-white ml-0.5" />
        </div>
      </div>

      {durationLabel && (
        <span className="absolute top-2 right-2 px-1.5 py-0.5 rounded-md bg-black/70 backdrop-blur text-[11px] font-mono text-zinc-200">
          {durationLabel}
        </span>
      )}

      <div className="absolute bottom-2.5 left-3 right-3">
        <p className="text-xs font-semibold text-violet-300">
          {episodeLabel} {episode.number}
        </p>
        {episode.name && (
          <p className="text-xs text-zinc-200 line-clamp-1 mt-0.5">{episode.name}</p>
        )}
      </div>
    </button>
  );
}

function NavTab({
  active,
  icon,
  label,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      role="tab"
      aria-selected={active}
      onClick={onClick}
      className={`inline-flex items-center gap-1.5 px-4 py-1 rounded-full text-[13px] leading-[18px] font-semibold transition-colors duration-120 cursor-pointer ${
        active
          ? "bg-dark-surface-container-high text-dark-on-surface"
          : "text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container/60"
      }`}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

export default App;
