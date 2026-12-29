import { transitionView, useSelectionTrack } from "./components/motion";
import { useSmoothScroll } from "./components/useSmoothScroll";
import { MenuSelect } from "./components/MenuSelect";
import { EpisodeSearch, searchEpisodes } from "./components/EpisodeSearch";
import { TitleRatings } from "./components/TitleRatings";
import { localCard, sameEpisode, type CatalogTitle, type Voice } from "./catalogCard";
import { CatalogSettings } from "./components/CatalogSettings";
import { HeaderProfile, ProfilePanel, HistoryList, LibraryStatus } from "./components/ProfilePanel";
import type { ProfileRecord } from "./components/profileTypes";
import { useProfile } from "./useProfile";
import { clearHistory, compact, progressPatch, resumeAt } from "./profileData";
import { mergeTitles, useDiscovery } from "./components/useDiscovery";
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
  CircleUserRound,
  HardDrive,
  Library,
  X,
} from "lucide-react";
import { dictionaries, type Locale } from "./i18n";
import { Artwork } from "./components/Artwork";
import { PlayerOverlay, type VoiceoverOption } from "./components/PlayerOverlay";
import { CatalogDiscoveryView } from "./components/CatalogDiscoveryView";
import type {
  Episode,
  TitleDetails,
  TitleSummary,
  TorrentRelease,
  TorrentSession,
} from "./types";

const mib = 1024 * 1024;
type ImageCacheStats = { size_bytes: number; file_count: number; limit_bytes: number };

type Tab = "catalog" | "favorites" | "watched" | "watchParty" | "settings";

export function App() {
  useSmoothScroll();
  const [locale, setLocale] = useState<Locale>("ru");
  const t = dictionaries[locale];

  const [tab, setTab] = useState<Tab>("catalog");
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const [catalogServer] = useState(
    () => localStorage.getItem("movex_server_url")?.trim() ||
      (import.meta.env.MODE === "public" ? "https://anime-view.org" : "http://localhost:8080"),
  );
  const [profileOpen, setProfileOpen] = useState(false);
  const [cacheStats, setCacheStats] = useState<ImageCacheStats | null>(null);
  const [cacheMessage, setCacheMessage] = useState("");
  const [cacheBusy, setCacheBusy] = useState(false);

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
  const [kodikResults, setKodikResults] = useState<Voice[]>([]);
  const [season, setSeason] = useState("");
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
    updateEpisode(ep ? { ...ep, resume_sec: resumeAt(selectedRecord, ep) } : null);
  };
  const deferredSearch = useDeferredValue(searchQuery.trim());
  const query = tab === "catalog" ? deferredSearch : "";
  const catalog = useDiscovery(catalogServer);
  const navTrack = useSelectionTrack(playingEpisode ? "player" : selectedTitle ? "detail" : tab, locale);
  const providerTrack = useSelectionTrack(!playingEpisode && selectedTitle ? selectedTitle.summary.id + sourceTab : "", locale);
  const profile = useProfile(catalogServer, catalog.status?.revision, catalog.status?.dataset_id);
  const { favorites, saved, history, preferences } = useMemo(() => {
    const saved = profile.records.filter(r => r.favorite);
    const history = profile.records.filter(r => r.progress || r.watched || r.status)
      .sort((a, b) => (b.progress?.updated_at ?? 0) - (a.progress?.updated_at ?? 0));
    const titles = saved.flatMap(r => r.summary ? [r.summary] : []);
    return {
      saved: titles, history, favorites: new Set(saved.map(r => r.title_id)),
      preferences: mergeTitles(titles, history.flatMap(r => r.summary ? [r.summary] : [])),
    };
  }, [profile.records]);
  const change = (id: string, patch: object, title?: TitleSummary) =>
    profile.run({ type: "change", id, patch: title ? { ...patch, summary: compact(title) } : patch });
  const toggleFavorite = (item: TitleSummary) =>
    change(item.id, { favorite: favorites.has(item.id) ? null : true }, item);
  const selectedRecord = profile.records.find(r => r.title_id === selectedTitle?.summary.id);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.querySelector("dialog[open]")) return;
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
        invoke<ImageCacheStats>("get_image_cache_stats"),
        invoke<{ size_bytes: number; file_count: number }>("get_torrent_cache_stats"),
      ]);
      setCacheStats(stats);
      setTorrentCacheStats(tStats);
    } catch {
      setCacheMessage("unavailable");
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
      setCacheMessage("");
      refreshCacheStats();
    }
  }, [tab]);

  const setCacheLimit = async (limitBytes: number) => {
    setCacheBusy(true);
    setCacheMessage("");
    try {
      const stats = await invoke<ImageCacheStats>("set_image_cache_limit", { limitBytes });
      setCacheStats(stats);
      if (stats.size_bytes > stats.limit_bytes) setCacheMessage("overLimit");
    } catch {
      setCacheMessage("limitFailed");
    } finally {
      setCacheBusy(false);
    }
  };

  const clearCache = async (kind: "image" | "torrent") => {
    setCacheBusy(true);
    setCacheMessage("");
    try {
      await invoke(kind === "image" ? "clear_image_cache" : "clear_torrent_cache");
      if (kind === "torrent") setActiveTorrentSession(null);
      setCacheMessage(kind);
      await refreshCacheStats();
    } catch {
      setCacheMessage("failed");
    } finally {
      setCacheBusy(false);
    }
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

  const openTitle = async (id: string, preferred?: string, resume?: ProfileRecord) => {
    const attempt = ++opening.current;
    setOpeningId(id);
    setError(null);
    try {
      const title = await invoke<CatalogTitle | null>("catalog_title", { serverUrl: catalogServer, id });
      if (attempt !== opening.current) return;
      if (!title) throw new Error();
      const card = localCard(title, catalogServer, preferred);
      transitionView(() => {
        if (attempt !== opening.current) return;
        setOpeningId(null);
        setEpisodeQuery("");
        setSeason("");
        setSelectedTitle(card.details);
        window.scrollTo({ top: 0, behavior: "instant" });
        setEpisodes(card.episodes);
        setSourceTab(card.episodes.length || !card.voices.length ? "anilibria" : "kodik");
        setKodikResults(card.voices);
        setSelectedKodikId((card.voices.find(v => v.episodes.length) ?? card.voices[0])?.id ?? "");
        const p = resume?.progress;
        if (p && p.provider !== "torrent") {
          const kodik = (p.provider ?? resume?.legacy?.provider) === "kodik";
          const voice = card.voices.find(v => v.id === p.voice);
          const source = kodik ? voice?.episodes : card.episodes;
          const episode = source?.find(ep => (ep.season ?? "1") === String(p.season ?? 1)
            && (ep.label ?? String(ep.number)) === String(p.episode));
          if (episode && (kodik || !preferred || preferred === card.details.release_id)) {
            setSourceTab(kodik ? "kodik" : "anilibria");
            if (voice) setSelectedKodikId(voice.id);
            setSeason(episode.season ?? "1");
            returnScroll.current = 0;
            setActionAt(performance.now());
            updateEpisode({ ...episode, resume_sec: resumeAt(resume, episode) });
          }
        }
        setTorrents(card.torrents);
        setTorrentError(null);
        setActiveTorrentSession(null);
      }, "forward");
    } catch {
      if (attempt !== opening.current) return;
      setOpeningId(null);
      setError(locale === "ru" ? "Карточка недоступна в локальном каталоге" : "This title is unavailable in the local catalog");
    }
  };

  const currentVoice = kodikResults.find(r => r.id === selectedKodikId);
  const banner = selectedTitle?.banner_url || selectedTitle?.summary.backdrop ||
    episodes.find(ep => ep.preview_url)?.preview_url ||
    currentVoice?.episodes.find(ep => ep.preview_url)?.preview_url;
  const allEpisodes = sourceTab === "kodik" ? currentVoice?.episodes ?? [] : episodes;
  const seasons = [...new Set(allEpisodes.map(ep => ep.season ?? "1"))];
  const activeSeason = seasons.includes(season) ? season : seasons[0];
  const activeEpisodes = allEpisodes.filter(ep => (ep.season ?? "1") === activeSeason);
  const visibleEpisodes = searchEpisodes(activeEpisodes, episodeQuery);
  if (playingEpisode && selectedTitle) {
    const currentIdx = activeEpisodes.findIndex((e) => e.id === playingEpisode.id);
    const prevEp = currentIdx > 0 ? activeEpisodes[currentIdx - 1] : null;
    const nextEp =
      currentIdx >= 0 && currentIdx + 1 < activeEpisodes.length
        ? activeEpisodes[currentIdx + 1]
        : null;

    const voiceovers: VoiceoverOption[] = [
      ...(episodes.some((e) => sameEpisode(e, playingEpisode))
        ? [{ id: "anilibria", label: "AniLibria" }]
        : []),
      ...kodikResults
        .filter((r) => r.episodes.some((e) => sameEpisode(e, playingEpisode)))
        .map((r) => ({
          id: r.id,
          label: `${r.translation.title}${r.translation.type === "subtitles" ? " (Sub)" : ""}`,
        })),
    ];

    const activeVoiceoverId = sourceTab === "anilibria" ? "anilibria" : selectedKodikId;

    const handleChangeVoiceover = (voiceoverId: string) => {
      if (voiceoverId === "anilibria") {
        const match = episodes.find((e) => sameEpisode(e, playingEpisode));
        if (match) {
          setSourceTab("anilibria");
          setPlayingEpisode(match);
        }
        return;
      }
      const targetResult = kodikResults.find((r) => r.id === voiceoverId);
      const match = targetResult?.episodes.find(
        (e) => sameEpisode(e, playingEpisode),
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
        onProgress={(position, duration) => change(selectedTitle.summary.id,
          progressPatch(playingEpisode, sourceTab, sourceTab === "torrent" ? "torrent" : activeVoiceoverId,
            selectedTitle.release_id, position, duration), selectedTitle.summary)}
        titleId={selectedTitle.release_id ?? selectedTitle.summary.id}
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
        <button
          type="button"
          onClick={() => navigate("catalog")}
          className="flex items-center gap-2 shrink-0 cursor-pointer"
        >
          <img src="/animeview.png" alt="" width={32} height={32} className="loaded rounded-full" />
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
          <HeaderProfile locale={locale} username={profile.user?.username}
            attention={!!profile.error || profile.merge_available || !!profile.conflicts.length}
            onClick={() => setProfileOpen(true)} />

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

                <TitleRatings item={selectedTitle.summary} />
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

                {selectedTitle.metadata?.length || selectedTitle.age_rating ? (
                  <p className="text-xs text-zinc-400">{[selectedTitle.age_rating, ...(selectedTitle.metadata ?? [])].filter(Boolean).join(" · ")}</p>
                ) : null}
                {selectedTitle.description && (
                  <p className="text-sm text-zinc-300 leading-relaxed max-w-2xl">
                    {selectedTitle.description}
                  </p>
                )}
                <div className="flex flex-wrap items-center gap-3">
                  {activeEpisodes.length > 0 && sourceTab !== "torrent" && (
                    <button className="detail-play" onClick={() => setPlayingEpisode(activeEpisodes[0])}>
                      <Play size={16} fill="currentColor" />{t.title.play}
                    </button>
                  )}
                  <LibraryStatus locale={locale} status={selectedRecord?.status}
                    onChange={status => change(selectedTitle.summary.id, { status }, selectedTitle.summary)} />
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
                  <button aria-pressed={sourceTab === "kodik"} onClick={() => setSourceTab("kodik")}>
                    Kodik
                  </button>
                  {selectedTitle.summary.provider === "anilibria" && (
                    <button aria-pressed={sourceTab === "torrent"} onClick={() => setSourceTab("torrent")}>
                      {locale === "ru" ? "Торрент" : "Torrent"}
                    </button>
                  )}
                </div>
                {selectedTitle.summary.variants && (
                  <MenuSelect label="AniLibria" value={selectedTitle.release_id ?? ""}
                    onChange={id => void openTitle(selectedTitle.summary.id, id)}
                    options={selectedTitle.summary.variants.map(v => ({ id: v.id, label: v.title }))} />
                )}
                {sourceTab === "kodik" && kodikResults.length > 0 && (
                  <MenuSelect label={t.title.voiceover} icon={<Mic size={15}/>} value={selectedKodikId}
                    onChange={id => transitionView(() => setSelectedKodikId(id))}
                    en={locale === "en"} search={locale === "en" ? "Search voiceovers" : "Найти озвучку"}
                    options={kodikResults.map(r => {
                      const shortLabel = r.translation.title + (r.translation.type === "subtitles" ? " (Sub)" : "");
                      const count = r.episodes.length ? " · " + r.episodes.length + (locale === "en" ? " ep." : " сер.") : "";
                      return { id: r.id, shortLabel, label: shortLabel + count };
                    })} />
                )}
                {sourceTab !== "torrent" && seasons.length > 1 && (
                  <MenuSelect label={locale === "ru" ? "Сезон" : "Season"} value={activeSeason}
                    onChange={id => { setSeason(id); setEpisodeQuery(""); }}
                    options={seasons.map(id => ({ id, label: (locale === "ru" ? "Сезон " : "Season ") + id }))} />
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
                              {tr.seeders != null && <span className="text-emerald-400">S: {tr.seeders}</span>}
                            </div>
                          </div>
                          <Play className="h-4 w-4 text-violet-400 shrink-0" />
                        </button>
                      ))}
                    </div>
                  )
                ) : sourceTab === "kodik" ? (
                  !activeEpisodes.length ? (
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
                          ? kodikResults[0].episodes.find((k) => sameEpisode(k, ep))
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
        ) : tab === "watched" ? (
          <>
            {error && <p role="alert" className="text-center text-rose-400">{error}</p>}
            <HistoryList locale={locale} records={history}
              onOpen={summary => void openTitle(summary.id)}
              onResume={r => void openTitle(r.title_id, r.progress?.release_id, r)}
              onRemove={r => change(r.title_id, clearHistory(r))}
              onStatus={(r, status) => change(r.title_id, { status })} />
          </>
        ) : tab === "catalog" || tab === "favorites" ? (
          <>
          {tab === "catalog" && !query && history.some(r => r.progress && !r.progress.watched) && (
            <div className="mx-auto max-w-7xl px-6 pt-4">
              <h2 className="mb-2 font-semibold">{locale === "ru" ? "Продолжить просмотр" : "Continue watching"}</h2>
              <div className="flex gap-3 overflow-x-auto">
                {history.filter(r => r.progress && !r.progress.watched).slice(0, 8).map(r =>
                  <button key={r.title_id} className="flex items-center gap-2 rounded-xl bg-zinc-900 p-3 text-sm hover:bg-violet-900"
                    onClick={() => void openTitle(r.title_id, r.progress?.release_id, r)}>
                    <Play size={14} className="shrink-0" />
                    <span className="max-w-56 truncate">{r.summary?.title_ru ?? r.title_id}</span>
                    <span className="text-violet-300">{r.progress?.episode}</span>
                  </button>)}
              </div>
            </div>
          )}
          <CatalogDiscoveryView
            key={tab}
            scope={tab}
            catalog={catalog}
            locale={locale}
            titles={tab === "catalog" ? [] : saved}
            query={query}
            error={error}
            clearError={() => setError(null)}
            resetSearch={resetSearch}
            open={openTitle}
            favorites={favorites}
            preferences={preferences}
            bookmark={toggleFavorite}
          />
          </>
        ) : tab === "watchParty" ? (
          <div className="rooms-pane max-w-lg mx-auto mt-16 space-y-6 bg-dark-surface-container-low/60 border border-dark-outline-variant/60 rounded-2xl p-6">
            <div>
              <h1 className="text-xl font-bold">{t.watchParty.title}</h1>
              <p className="text-sm text-zinc-400 mt-1">{t.watchParty.subtitle}</p>
            </div>
            <p className="text-sm text-zinc-400">{locale === "ru" ? "Подключение к комнатам появится в следующей версии клиента." : "Joining rooms is coming in a future client update."}</p>
          </div>
        ) : (
          <div className="settings-pane">
            <h1>{t.settings.title}</h1>
            <section>
              <h2><CircleUserRound />{t.settings.profile}</h2>
              <div className="settings-row">
                <div>
                  <strong>{profile.user?.username ?? t.settings.guest}</strong>
                  <p>{profile.user ? t.settings.syncHint : t.settings.guestHint}</p>
                  {profile.user && (profile.error || profile.merge_available || profile.conflicts.length > 0) &&
                    <p role="status" className="text-amber-200">{t.settings.review}</p>}
                </div>
                <button className="profile-button primary" onClick={() => setProfileOpen(true)}>
                  {profile.user ? t.settings.manage : t.settings.login}
                </button>
              </div>
            </section>
            <section>
              <h2><Library />{t.settings.catalog}</h2>
              <CatalogSettings catalog={catalog} locale={locale} />
            </section>
            <section>
              <h2><HardDrive />{t.settings.cache}</h2>
              <div className="grid gap-5">
                {(["image", "torrent"] as const).map(kind => {
                  const image = kind === "image";
                  const stats = image ? cacheStats : torrentCacheStats;
                  const title = image ? t.settings.imageCacheTitle : t.settings.torrents;
                  return <div key={kind}>
                    <div className="settings-row">
                      <div>
                        <strong>{title}</strong>
                        {stats && <span className="ml-3 text-xs text-zinc-300 tabular-nums">
                          {(stats.size_bytes / mib).toLocaleString(locale, { maximumFractionDigits: 1 })}{t.settings.mb}
                          {" · "}{t.settings.imageCacheFiles} {stats.file_count.toLocaleString(locale)}
                        </span>}
                      </div>
                      <button className="profile-button" disabled={cacheBusy || stats?.file_count === 0}
                        aria-label={t.settings.clearCache + " · " + title} onClick={() => clearCache(kind)}>
                        {t.settings.clearCache}
                      </button>
                    </div>
                    <p>{image ? t.settings.imageCacheHint : t.settings.torrentHint}</p>
                    {image && <>
                      <div className="cache-limit">
                        <span id="cache-limit-label">{t.settings.limit}</span>
                        <fieldset aria-labelledby="cache-limit-label" aria-describedby="cache-limit-hint"
                          disabled={cacheBusy || !cacheStats}>
                          {[200, 500, 1024].map(size =>
                            <label key={size}>
                              <input type="radio" name="image-cache-limit" className="sr-only"
                                checked={cacheStats?.limit_bytes === size * mib}
                                onChange={() => setCacheLimit(size * mib)} />
                              <span>{size === 1024 ? t.settings.oneGB : size + t.settings.mb}</span>
                            </label>
                          )}
                        </fieldset>
                      </div>
                      <p id="cache-limit-hint">{t.settings.limitHint}</p>
                    </>}
                  </div>;
                })}
                {cacheMessage && <span role="status" className="text-sm">
                  {cacheMessage === "limitFailed" ? t.settings.limitFailed : cacheMessage === "overLimit" ? t.settings.overLimit
                    : cacheMessage === "failed" ? t.settings.clearFailed : cacheMessage === "unavailable"
                    ? t.settings.statsFailed : (cacheMessage === "image" ? t.settings.imageCacheTitle : t.settings.torrents) + " · " + t.settings.cacheCleared}
                </span>}
              </div>
            </section>
          </div>
        )}
      </main>
      {profileOpen && (
        <ProfilePanel server={catalogServer} onClose={() => setProfileOpen(false)} key={catalogServer} locale={locale} {...profile}
          onAuth={(mode, username, password) => profile.run({ type: "auth", mode, username, password })}
          onLogout={() => profile.run({ type: "logout" })}
          onSync={() => profile.run({ type: "sync" })}
          onMerge={accept => profile.run({ type: "merge", accept })}
          onResolve={(id, field, use_local) => profile.run({ type: "resolve", id, field, use_local })} />
      )}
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
          {episodeLabel} {episode.label ?? episode.number}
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
