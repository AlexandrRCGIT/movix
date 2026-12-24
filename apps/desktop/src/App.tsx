import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Compass,
  Home,
  Play,
  Search,
  Settings,
  Users,
  ArrowLeft,
  CheckCircle2,
  XCircle,
} from "lucide-react";
import { dictionaries, type Locale } from "./i18n";
import { PlayerOverlay } from "./components/PlayerOverlay";
import type { Episode, TitleDetails, TitleSummary } from "./types";

type Tab = "home" | "catalog" | "watchParty" | "settings";

export function App() {
  const [locale, setLocale] = useState<Locale>("ru");
  const t = dictionaries[locale];

  const [tab, setTab] = useState<Tab>("home");
  const [serverUrl, setServerUrl] = useState<string>(
    () => localStorage.getItem("movex_server_url") || "http://localhost:8080",
  );
  const [serverOnline, setServerOnline] = useState<boolean | null>(null);

  const [titles, setTitles] = useState<TitleSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");

  const [selectedTitle, setSelectedTitle] = useState<TitleDetails | null>(null);
  const [episodes, setEpisodes] = useState<Episode[]>([]);
  const [playingEpisode, setPlayingEpisode] = useState<Episode | null>(null);
  const [roomCode, setRoomCode] = useState("");

  const loadLatest = async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await invoke<TitleSummary[]>("search_anime", {
        query: searchQuery.trim() || null,
      });
      setTitles(res);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadLatest();
  }, []);

  const openTitle = async (id: string) => {
    try {
      const [details, eps] = await Promise.all([
        invoke<TitleDetails>("get_title_details", { id }),
        invoke<Episode[]>("get_episodes", { id }),
      ]);
      setSelectedTitle(details);
      setEpisodes(eps);
    } catch (err) {
      setError(String(err));
    }
  };

  const checkServer = async () => {
    localStorage.setItem("movex_server_url", serverUrl);
    try {
      const ok = await invoke<boolean>("check_server_health", { serverUrl });
      setServerOnline(ok);
    } catch {
      setServerOnline(false);
    }
  };

  if (playingEpisode && selectedTitle) {
    const currentIdx = episodes.findIndex((e) => e.id === playingEpisode.id);
    const nextEp = currentIdx >= 0 && currentIdx + 1 < episodes.length ? episodes[currentIdx + 1] : null;
    return (
      <PlayerOverlay
        titleId={selectedTitle.summary.id}
        titleName={selectedTitle.summary.title_ru}
        episode={playingEpisode}
        hasNextEpisode={Boolean(nextEp)}
        onNextEpisode={() => {
          if (nextEp) setPlayingEpisode(nextEp);
        }}
        onClose={() => setPlayingEpisode(null)}
        labels={{
          back: t.title.back,
          episode: t.title.episode,
          skipOpening: t.player.skipOpening,
          skipEnding: t.player.skipEnding,
          nextEpisodeIn: t.player.nextEpisodeIn,
          nextEpisodeNow: t.player.nextEpisodeNow,
          cancel: t.player.cancel,
          quality: t.player.quality,
          upscale: t.player.upscale,
          buffering: t.player.buffering,
          playNow: t.player.playNow,
        }}
      />
    );
  }

  return (
    <div className="flex h-screen bg-zinc-950 text-zinc-100 select-none overflow-hidden">
      {/* Sidebar */}
      <aside className="w-60 shrink-0 border-r border-zinc-800/80 bg-zinc-900/40 flex flex-col p-4">
        <div className="flex items-center gap-2.5 px-2 py-3 mb-6">
          <div className="h-8 w-8 rounded-xl bg-gradient-to-br from-violet-500 to-fuchsia-500 flex items-center justify-center shadow-lg shadow-violet-500/20">
            <Play className="h-4 w-4 text-white fill-white" />
          </div>
          <span className="text-lg font-bold tracking-tight">{t.appName}</span>
        </div>

        <nav className="flex flex-col gap-1 flex-1">
          <NavItem
            active={tab === "home" && !selectedTitle}
            icon={<Home className="h-4 w-4" />}
            label={t.nav.home}
            onClick={() => {
              setSelectedTitle(null);
              setTab("home");
            }}
          />
          <NavItem
            active={tab === "catalog" && !selectedTitle}
            icon={<Compass className="h-4 w-4" />}
            label={t.nav.catalog}
            onClick={() => {
              setSelectedTitle(null);
              setTab("catalog");
            }}
          />
          <NavItem
            active={tab === "watchParty" && !selectedTitle}
            icon={<Users className="h-4 w-4" />}
            label={t.nav.watchParty}
            onClick={() => {
              setSelectedTitle(null);
              setTab("watchParty");
            }}
          />
          <NavItem
            active={tab === "settings" && !selectedTitle}
            icon={<Settings className="h-4 w-4" />}
            label={t.nav.settings}
            onClick={() => {
              setSelectedTitle(null);
              setTab("settings");
            }}
          />
        </nav>

        <div className="pt-4 border-t border-zinc-800/80 flex items-center justify-between px-2 text-xs text-zinc-400">
          <span>v0.1.0 MVP</span>
          <button
            onClick={() => setLocale(locale === "ru" ? "en" : "ru")}
            className="px-2 py-1 rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-200 transition"
          >
            {locale.toUpperCase()}
          </button>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-8">
        {selectedTitle ? (
          <div className="max-w-5xl mx-auto space-y-6">
            <button
              onClick={() => setSelectedTitle(null)}
              className="inline-flex items-center gap-2 text-sm text-zinc-400 hover:text-white transition"
            >
              <ArrowLeft className="h-4 w-4" />
              {t.title.back}
            </button>

            <div className="flex flex-col md:flex-row gap-6">
              {selectedTitle.summary.poster_url && (
                <img
                  src={selectedTitle.summary.poster_url}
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
              </div>
            </div>

            <div className="space-y-3 pt-4">
              <h2 className="text-lg font-semibold">{t.title.episodesList}</h2>
              <div className="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-6 gap-2.5">
                {episodes.map((ep) => (
                  <button
                    key={ep.id}
                    onClick={() => setPlayingEpisode(ep)}
                    className="flex items-center justify-between px-3.5 py-2.5 rounded-xl bg-zinc-900 border border-zinc-800 hover:border-violet-500/50 hover:bg-zinc-800/80 transition text-left"
                  >
                    <span className="text-sm font-medium">
                      {t.title.episode} {ep.number}
                    </span>
                    <Play className="h-3.5 w-3.5 text-violet-400" />
                  </button>
                ))}
              </div>
            </div>
          </div>
        ) : tab === "home" || tab === "catalog" ? (
          <div className="max-w-6xl mx-auto space-y-6">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
              <h1 className="text-2xl font-bold tracking-tight">
                {tab === "home" ? t.home.latestUpdates : t.nav.catalog}
              </h1>

              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  loadLatest();
                }}
                className="relative w-full sm:w-80"
              >
                <Search className="absolute left-3 top-1/2 -translate-y-1/2 h-4 w-4 text-zinc-500" />
                <input
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder={t.catalog.searchPlaceholder}
                  className="w-full pl-9 pr-4 py-2 rounded-xl bg-zinc-900 border border-zinc-800 text-sm focus:outline-none focus:border-violet-500 transition"
                />
              </form>
            </div>

            {loading ? (
              <p className="text-sm text-zinc-400">{t.catalog.loading}</p>
            ) : error ? (
              <p className="text-sm text-rose-400">
                {t.catalog.error}: {error}
              </p>
            ) : titles.length === 0 ? (
              <p className="text-sm text-zinc-400">{t.catalog.noResults}</p>
            ) : (
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-5">
                {titles.map((item) => (
                  <button
                    key={item.id}
                    onClick={() => openTitle(item.id)}
                    className="group text-left space-y-2 focus:outline-none"
                  >
                    <div className="aspect-[2/3] w-full rounded-2xl overflow-hidden bg-zinc-900 border border-zinc-800/80 group-hover:border-violet-500/60 transition relative">
                      {item.poster_url && (
                        <img
                          src={item.poster_url}
                          alt={item.title_ru}
                          loading="lazy"
                          className="h-full w-full object-cover group-hover:scale-105 transition duration-300"
                        />
                      )}
                      {item.episodes_count && (
                        <span className="absolute bottom-2 right-2 px-2 py-0.5 rounded-md bg-black/75 backdrop-blur text-[11px] font-medium text-zinc-200">
                          {item.episodes_count} {t.catalog.episodes}
                        </span>
                      )}
                    </div>
                    <div>
                      <p className="text-sm font-medium line-clamp-2 group-hover:text-violet-300 transition">
                        {item.title_ru}
                      </p>
                      {item.year && (
                        <p className="text-xs text-zinc-500 mt-0.5">{item.year}</p>
                      )}
                    </div>
                  </button>
                ))}
              </div>
            )}
          </div>
        ) : tab === "watchParty" ? (
          <div className="max-w-lg mx-auto mt-16 space-y-6 bg-zinc-900/60 border border-zinc-800 rounded-2xl p-6">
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
          <div className="max-w-xl mx-auto space-y-6">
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
                <div className="flex items-center gap-2 text-xs">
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
          </div>
        )}
      </main>
    </div>
  );
}

function NavItem({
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
      onClick={onClick}
      className={`flex items-center gap-3 px-3 py-2 rounded-xl text-sm font-medium transition ${
        active
          ? "bg-violet-500/15 text-violet-300 border border-violet-500/20"
          : "text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800/60"
      }`}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

export default App;
