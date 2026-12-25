import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ChevronLeft,
  FastForward,
  Gauge,
  ListVideo,
  Loader2,
  Maximize2,
  Minimize2,
  Mic,
  Pause,
  Play,
  RotateCcw,
  RotateCw,
  SkipBack,
  SkipForward,
  Sparkles,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import type { Episode, StreamSource } from "../types";

const PREBUFFER_TARGET_SEC = 10;

interface PlayerStateDto {
  initialized: boolean;
  position_sec: number;
  duration_sec: number;
  paused: boolean;
  volume: number;
  speed: number;
  eof_reached: boolean;
  cache_duration_sec: number;
  buffering: boolean;
}

export interface VoiceoverOption {
  id: string;
  label: string;
}

interface PlayerOverlayProps {
  titleId: string;
  titleName: string;
  episode: Episode;
  episodes?: Episode[];
  onSelectEpisode?: (ep: Episode) => void;
  hasNextEpisode: boolean;
  onNextEpisode: () => void;
  hasPrevEpisode?: boolean;
  onPrevEpisode?: () => void;
  onClose: () => void;
  voiceovers?: VoiceoverOption[];
  activeVoiceoverId?: string;
  onChangeVoiceover?: (voiceoverId: string) => void;
  labels: {
    back: string;
    episode: string;
    skipOpening: string;
    skipEnding: string;
    nextEpisodeIn: string;
    nextEpisodeNow: string;
    cancel: string;
    quality: string;
    upscale: string;
    voiceover: string;
    buffering: string;
    playNow: string;
  };
}

function formatTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return "0:00";
  const total = Math.floor(sec);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function PlayerOverlay({
  titleId,
  titleName,
  episode,
  episodes = [],
  onSelectEpisode,
  hasNextEpisode,
  onNextEpisode,
  hasPrevEpisode = false,
  onPrevEpisode,
  onClose,
  voiceovers = [],
  activeVoiceoverId,
  onChangeVoiceover,
  labels,
}: PlayerOverlayProps) {
  const [sources, setSources] = useState<StreamSource[]>([]);
  const [selectedQuality, setSelectedQuality] = useState<string>("");
  const [state, setState] = useState<PlayerStateDto>({
    initialized: false,
    position_sec: 0,
    duration_sec: 0,
    paused: true,
    volume: 100,
    speed: 1,
    eof_reached: false,
    cache_duration_sec: 0,
    buffering: false,
  });
  const [prebuffering, setPrebuffering] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [controlsVisible, setControlsVisible] = useState(true);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [upscale, setUpscale] = useState<string>("off");
  const [nextCountdown, setNextCountdown] = useState<number | null>(null);
  const [playlistOpen, setPlaylistOpen] = useState(false);
  const [autoplayEnabled, setAutoplayEnabled] = useState(
    () => localStorage.getItem("movex_autoplay") !== "false",
  );
  const [draggingPos, setDraggingPos] = useState<number | null>(null);

  const hideTimerRef = useRef<number | null>(null);
  const prebufferingRef = useRef(true);
  prebufferingRef.current = prebuffering;
  const autoplayRef = useRef(autoplayEnabled);
  autoplayRef.current = autoplayEnabled;
  const pendingSeekRef = useRef<number>(0);
  const prevEpisodeNumRef = useRef<number>(episode.number);
  const lastSeekSentRef = useRef<number>(0);
  const lastNonZeroVolumeRef = useRef<number>(100);

  const handleTogglePause = () => {
    setState((prev) => ({ ...prev, paused: !prev.paused }));
    invoke("player_toggle_pause");
  };

  const handleSeekRelative = (deltaSec: number) => {
    const maxDur = state.duration_sec > 0 ? state.duration_sec : Infinity;
    const next = Math.max(0, Math.min(maxDur, state.position_sec + deltaSec));
    setState((prev) => ({ ...prev, position_sec: next }));
    invoke("player_seek", { positionSec: next, keyframes: true });
  };

  const handleSeekInput = (val: number) => {
    setDraggingPos(val);
    const now = performance.now();
    if (now - lastSeekSentRef.current >= 160) {
      lastSeekSentRef.current = now;
      invoke("player_seek", { positionSec: val, keyframes: true });
    }
  };

  const handleSeekCommit = (val: number) => {
    setDraggingPos(null);
    setState((prev) => ({ ...prev, position_sec: val }));
    invoke("player_seek", { positionSec: val, keyframes: false });
  };

  const handleSetVolume = (vol: number) => {
    if (vol > 0) lastNonZeroVolumeRef.current = vol;
    setState((prev) => ({ ...prev, volume: vol }));
    invoke("player_set_volume", { volume: vol });
  };

  const handleToggleMute = () => {
    if (state.volume > 0) {
      lastNonZeroVolumeRef.current = state.volume;
      handleSetVolume(0);
    } else {
      handleSetVolume(lastNonZeroVolumeRef.current || 100);
    }
  };

  const handleSetSpeed = (sp: number) => {
    setState((prev) => ({ ...prev, speed: sp }));
    invoke("player_set_speed", { speed: sp });
  };

  const toggleAutoplay = () => {
    setAutoplayEnabled((prev) => {
      const next = !prev;
      localStorage.setItem("movex_autoplay", String(next));
      if (!next) setNextCountdown(null);
      return next;
    });
  };

  const bumpControls = () => {
    setControlsVisible(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    hideTimerRef.current = window.setTimeout(() => {
      setControlsVisible(false);
    }, 3000);
  };

  useEffect(() => {
    let cancelled = false;
    setError(null);
    setNextCountdown(null);
    setPrebuffering(true);
    if (prevEpisodeNumRef.current !== episode.number) {
      pendingSeekRef.current = 0;
      prevEpisodeNumRef.current = episode.number;
    }

    (async () => {
      try {
        const list: StreamSource[] = episode.stream_url
          ? [{ kind: "mp4", quality: "Torrent", url: episode.stream_url, label: "Torrent" }]
          : episode.kodik_embed_url
            ? await invoke<StreamSource[]>("extract_kodik_streams", {
                embedUrl: episode.kodik_embed_url,
              })
            : await invoke<StreamSource[]>("get_stream_sources", {
                titleId,
                episodeNumber: episode.number,
              });
        if (cancelled) return;
        setSources(list);
        if (list.length > 0) {
          setSelectedQuality(list[0].quality);
          await invoke("player_load", { url: list[0].url });
        } else {
          setPrebuffering(false);
          setError("No stream sources available for this episode");
        }
      } catch (err) {
        if (!cancelled) {
          setPrebuffering(false);
          setError(String(err));
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [titleId, episode.number, episode.kodik_embed_url, episode.stream_url]);

  useEffect(() => {
    const id = window.setInterval(async () => {
      try {
        const s = await invoke<PlayerStateDto>("player_get_state");
        setState(s);
        if (pendingSeekRef.current > 2 && s.duration_sec > pendingSeekRef.current) {
          const targetSeek = pendingSeekRef.current;
          pendingSeekRef.current = 0;
          await invoke("player_seek", { positionSec: targetSeek });
        }
        if (prebufferingRef.current) {
          const remaining = s.duration_sec > 0 ? s.duration_sec - s.position_sec : Infinity;
          const target = Math.min(PREBUFFER_TARGET_SEC, Math.max(1, remaining - 0.5));
          if (s.cache_duration_sec >= target) {
            setPrebuffering(false);
            await invoke("player_set_pause", { paused: false });
          }
        }
        if (
          autoplayRef.current &&
          hasNextEpisode &&
          s.duration_sec > 10 &&
          (s.eof_reached || s.duration_sec - s.position_sec <= 1.5)
        ) {
          setNextCountdown((prev) => (prev === null ? 5 : prev));
        }
      } catch {
        // ignore polling error during shutdown
      }
    }, 500);

    return () => window.clearInterval(id);
  }, [hasNextEpisode]);

  useEffect(() => {
    if (nextCountdown === null) return;
    if (nextCountdown <= 0) {
      onNextEpisode();
      return;
    }
    const timer = window.setTimeout(() => {
      setNextCountdown((c) => (c !== null ? c - 1 : null));
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [nextCountdown, onNextEpisode]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      bumpControls();
      if (e.code === "Space" || e.key.toLowerCase() === "k") {
        e.preventDefault();
        handleTogglePause();
      } else if (e.code === "ArrowLeft") {
        e.preventDefault();
        handleSeekRelative(-10);
      } else if (e.code === "ArrowRight") {
        e.preventDefault();
        handleSeekRelative(10);
      } else if (e.key.toLowerCase() === "m") {
        e.preventDefault();
        handleToggleMute();
      } else if (e.key.toLowerCase() === "f") {
        e.preventDefault();
        toggleFullscreen();
      } else if (e.code === "Escape") {
        if (playlistOpen) {
          setPlaylistOpen(false);
        } else if (isFullscreen) {
          toggleFullscreen();
        } else {
          handleClose();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  const handleClose = async () => {
    try {
      await invoke("player_stop");
    } finally {
      onClose();
    }
  };

  const toggleFullscreen = async () => {
    try {
      const win = getCurrentWindow();
      const current = await win.isFullscreen();
      const next = !current;
      await win.setFullscreen(next);
      setIsFullscreen(next);
    } catch (err) {
      setError(String(err));
    }
  };

  const switchQuality = async (quality: string) => {
    const src = sources.find((s) => s.quality === quality);
    if (!src) return;
    setSelectedQuality(quality);
    setPrebuffering(true);
    pendingSeekRef.current = state.position_sec;
    await invoke("player_load", { url: src.url });
  };

  const forcePlayNow = async () => {
    setPrebuffering(false);
    await invoke("player_set_pause", { paused: false });
  };

  const changeUpscale = async (preset: string) => {
    setUpscale(preset);
    try {
      await invoke("player_set_anime4k", { preset });
    } catch (err) {
      setError(String(err));
    }
  };

  const inOpening =
    episode.skips?.opening_start != null &&
    episode.skips?.opening_end != null &&
    state.position_sec >= episode.skips.opening_start &&
    state.position_sec < episode.skips.opening_end - 1;

  const inEnding =
    episode.skips?.ending_start != null &&
    episode.skips?.ending_end != null &&
    state.position_sec >= episode.skips.ending_start &&
    state.position_sec < episode.skips.ending_end - 1;

  const chapterLabel = inOpening
    ? "Опенинг"
    : inEnding
      ? "Эндинг"
      : state.duration_sec > 0
        ? "Основная часть"
        : "";

  const displayedPos = draggingPos !== null ? draggingPos : state.position_sec;
  const progressPct =
    state.duration_sec > 0
      ? Math.min(100, (displayedPos / state.duration_sec) * 100)
      : 0;
  const bufferedPct =
    state.duration_sec > 0
      ? Math.min(100, ((state.position_sec + state.cache_duration_sec) / state.duration_sec) * 100)
      : 0;

  const skipMarkers = useMemo(() => {
    if (state.duration_sec <= 0 || !episode.skips) return [];
    const marks: { pct: number; title: string }[] = [];
    if (episode.skips.opening_end != null) {
      marks.push({
        pct: Math.min(100, (episode.skips.opening_end / state.duration_sec) * 100),
        title: "Конец опенинга",
      });
    }
    if (episode.skips.ending_start != null) {
      marks.push({
        pct: Math.min(100, (episode.skips.ending_start / state.duration_sec) * 100),
        title: "Начало эндинга",
      });
    }
    return marks;
  }, [state.duration_sec, episode.skips]);

  const showChrome = controlsVisible || state.paused || playlistOpen;

  return (
    <div
      onMouseMove={bumpControls}
      onClick={bumpControls}
      className="fixed inset-0 z-50 flex flex-col bg-transparent select-none text-dark-on-surface"
    >
      {/* Top Contextual Vibrancy Toolbar */}
      <header
        className={`h-14 shrink-0 bg-dark-surface-container-lowest/85 backdrop-blur-2xl border-b border-dark-outline-variant/60 px-5 flex items-center justify-between gap-4 transition-opacity duration-200 ${
          showChrome ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        <div className="flex items-center gap-3 min-w-0">
          <button
            type="button"
            onClick={handleClose}
            className="inline-flex items-center gap-1 px-3 py-1.5 rounded-full bg-dark-surface-container-low border border-dark-outline-variant/60 hover:bg-dark-surface-container text-[13px] font-semibold text-dark-on-surface transition-colors shrink-0 cursor-pointer"
          >
            <ChevronLeft className="h-4 w-4" />
            <span>{labels.back}</span>
          </button>

          <div className="h-4 w-px bg-dark-outline-variant/60 shrink-0" aria-hidden="true" />

          <div className="flex items-baseline gap-2.5 min-w-0">
            <h1 className="font-headline text-[15px] font-bold text-dark-on-surface truncate">
              {titleName}
            </h1>
            <span className="text-[13px] text-dark-on-surface-variant shrink-0 truncate max-w-[260px]">
              {labels.episode} {episode.number}
              {episode.name ? ` • ${episode.name}` : ""}
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {sources.length > 0 && (
            <select
              value={selectedQuality}
              onChange={(e) => switchQuality(e.target.value)}
              aria-label={labels.quality}
              className="px-3 py-1 rounded-full bg-dark-surface-container-low border border-dark-outline-variant/60 hover:bg-dark-surface-container font-mono text-[12px] font-medium text-dark-on-surface focus:outline-none focus:border-dark-tertiary cursor-pointer"
            >
              {sources.map((s) => (
                <option key={s.quality} value={s.quality} className="bg-dark-surface-container-low">
                  {s.quality}
                </option>
              ))}
            </select>
          )}

          {episodes.length > 1 && onSelectEpisode && (
            <button
              type="button"
              onClick={() => setPlaylistOpen((v) => !v)}
              aria-pressed={playlistOpen}
              className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full border text-[12px] font-semibold transition-colors cursor-pointer ${
                playlistOpen
                  ? "bg-dark-surface-container-high border-dark-outline text-dark-on-surface"
                  : "bg-dark-surface-container-low border-dark-outline-variant/60 text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container"
              }`}
            >
              <ListVideo className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Серии</span>
            </button>
          )}

          <button
            type="button"
            onClick={toggleFullscreen}
            aria-label={isFullscreen ? "Выйти из полного экрана" : "На весь экран"}
            className="w-8 h-8 rounded-full bg-dark-surface-container-low border border-dark-outline-variant/60 hover:bg-dark-surface-container flex items-center justify-center text-dark-on-surface-variant hover:text-dark-on-surface transition-colors cursor-pointer"
          >
            {isFullscreen ? (
              <Minimize2 className="h-4 w-4" />
            ) : (
              <Maximize2 className="h-4 w-4" />
            )}
          </button>
        </div>
      </header>

      {/* Main Stage (transparent for native mpv window behind WebView) + Optional Episode Drawer */}
      <div className="flex-1 flex min-h-0 relative bg-transparent">
        {/* Video Interaction Surface */}
        <div
          onDoubleClick={toggleFullscreen}
          onClick={() => {
            if (playlistOpen) {
              setPlaylistOpen(false);
              return;
            }
            if (!prebuffering) handleTogglePause();
          }}
          className="flex-1 flex items-center justify-center relative bg-transparent"
        >
          {/* Buffering Glass Pill */}
          {(prebuffering || state.buffering) && !error && (
            <div
              onClick={(e) => e.stopPropagation()}
              className="flex flex-col items-center gap-3 px-6 py-4 rounded-2xl bg-dark-surface-container-lowest/85 border border-dark-outline-variant/60 backdrop-blur-2xl shadow-2xl"
            >
              <div className="flex items-center gap-2.5 text-[13px] font-semibold text-dark-on-surface">
                <Loader2 className="h-4 w-4 animate-spin text-dark-tertiary" />
                <span className="tabular-nums">
                  {labels.buffering}: {Math.min(PREBUFFER_TARGET_SEC, state.cache_duration_sec).toFixed(1)}s / {PREBUFFER_TARGET_SEC}s
                </span>
              </div>
              <div className="w-52 h-1.5 rounded-full bg-dark-surface-container-highest overflow-hidden">
                <div
                  className="h-full bg-dark-primary transition-all duration-300"
                  style={{
                    width: `${Math.min(100, (state.cache_duration_sec / PREBUFFER_TARGET_SEC) * 100)}%`,
                  }}
                />
              </div>
              {prebuffering && (
                <button
                  type="button"
                  onClick={forcePlayNow}
                  className="px-3.5 py-1 rounded-full bg-dark-surface-container hover:bg-dark-surface-container-high border border-dark-outline-variant/60 text-[12px] font-semibold text-dark-on-surface transition-colors cursor-pointer"
                >
                  {labels.playNow}
                </button>
              )}
            </div>
          )}

          {/* Error Pill */}
          {error && (
            <div
              onClick={(e) => e.stopPropagation()}
              className="px-4 py-3 rounded-xl bg-dark-error-container/90 border border-dark-error/40 text-[13px] text-dark-on-error-container backdrop-blur-xl shadow-xl"
            >
              {error}
            </div>
          )}

          {/* Skip OP / ED Floating Glass Action */}
          {(inOpening || inEnding) && (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                const target = inOpening
                  ? episode.skips?.opening_end
                  : episode.skips?.ending_end;
                if (target != null) invoke("player_seek", { positionSec: target });
              }}
              className="absolute bottom-4 right-6 inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-dark-surface-container/85 backdrop-blur-xl border border-dark-outline-variant/60 text-[13px] font-semibold text-dark-on-surface hover:bg-dark-surface-container-high transition-colors shadow-xl cursor-pointer"
            >
              <span>{inOpening ? labels.skipOpening : labels.skipEnding}</span>
              <SkipForward className="h-4 w-4" />
            </button>
          )}

          {/* Next Episode Countdown Card */}
          {nextCountdown !== null && (
            <div
              onClick={(e) => e.stopPropagation()}
              className="absolute bottom-4 right-6 flex items-center gap-3 px-4 py-3 rounded-2xl bg-dark-surface-container-lowest/90 border border-dark-outline-variant/60 backdrop-blur-2xl shadow-2xl"
            >
              <span className="text-[13px] text-dark-on-surface tabular-nums">
                {labels.nextEpisodeIn.replace("{sec}", String(nextCountdown))}
              </span>
              <button
                type="button"
                onClick={onNextEpisode}
                className="inline-flex items-center gap-1 px-3.5 py-1.5 rounded-full bg-dark-primary text-dark-on-primary text-[12px] font-semibold hover:opacity-90 transition cursor-pointer"
              >
                <FastForward className="h-3.5 w-3.5" />
                {labels.nextEpisodeNow}
              </button>
              <button
                type="button"
                onClick={() => setNextCountdown(null)}
                className="px-2.5 py-1.5 rounded-full bg-dark-surface-container hover:bg-dark-surface-container-high text-[12px] font-medium text-dark-on-surface-variant hover:text-dark-on-surface transition-colors cursor-pointer"
              >
                {labels.cancel}
              </button>
            </div>
          )}
        </div>

        {/* Toggleable Right Episode Playlist Drawer */}
        {playlistOpen && episodes.length > 0 && onSelectEpisode && (
          <aside
            aria-label="Список серий"
            onClick={(e) => e.stopPropagation()}
            className="w-80 shrink-0 bg-dark-surface-container-lowest/92 backdrop-blur-2xl border-l border-dark-outline-variant/60 p-4 flex flex-col gap-3"
          >
            <div className="flex items-center justify-between gap-2">
              <h2 className="font-headline text-[15px] font-bold text-dark-on-surface">
                Серии ({episodes.length})
              </h2>
              <div className="flex items-center gap-2">
                <label className="inline-flex items-center gap-1.5 cursor-pointer">
                  <span className="text-[11px] font-semibold text-dark-on-surface-variant">
                    Автопереход
                  </span>
                  <input
                    type="checkbox"
                    checked={autoplayEnabled}
                    onChange={toggleAutoplay}
                    className="rounded bg-dark-surface-container border-dark-outline-variant accent-dark-tertiary cursor-pointer"
                  />
                </label>
                <button
                  type="button"
                  onClick={() => setPlaylistOpen(false)}
                  aria-label="Закрыть список серий"
                  className="p-1 rounded-full text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container transition-colors cursor-pointer"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>

            <div className="flex-1 overflow-y-auto space-y-1.5 pr-1">
              {episodes.map((ep) => {
                const isActive = ep.id === episode.id;
                const durLabel =
                  ep.duration_sec && ep.duration_sec > 0
                    ? formatTime(ep.duration_sec)
                    : null;
                return (
                  <button
                    key={ep.id}
                    type="button"
                    onClick={() => {
                      if (!isActive) {
                        onSelectEpisode(ep);
                      }
                    }}
                    className={`w-full text-left flex items-center gap-2.5 px-3 py-2.5 rounded-xl transition-colors cursor-pointer ${
                      isActive
                        ? "bg-dark-surface-container ring-1 ring-dark-primary/50"
                        : "bg-dark-surface-container-low/70 hover:bg-dark-surface-container"
                    }`}
                  >
                    <span
                      className={`w-6 shrink-0 flex items-center justify-center font-mono text-[12px] tabular-nums ${
                        isActive ? "text-dark-primary" : "text-dark-on-surface-variant"
                      }`}
                    >
                      {isActive ? (
                        <Play className="h-3.5 w-3.5 fill-current" />
                      ) : (
                        String(ep.number).padStart(2, "0")
                      )}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="text-[13px] font-semibold text-dark-on-surface truncate">
                        {ep.name || `${labels.episode} ${ep.number}`}
                      </p>
                      <p
                        className={`font-mono text-[11px] tabular-nums ${
                          isActive ? "text-dark-primary" : "text-dark-on-surface-variant"
                        }`}
                      >
                        {isActive
                          ? `${formatTime(displayedPos)}${state.duration_sec > 0 ? ` / ${formatTime(state.duration_sec)}` : ""}`
                          : durLabel ?? `${labels.episode} ${ep.number}`}
                      </p>
                    </div>
                  </button>
                );
              })}
            </div>
          </aside>
        )}
      </div>

      {/* Bottom Apple TV+ Translucent Player HUD Controls */}
      <footer
        className={`px-4 pb-4 pt-2 transition-opacity duration-200 ${
          showChrome ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        <div className="rounded-2xl bg-dark-surface-container-low/90 backdrop-blur-2xl border border-dark-outline-variant/60 px-4 py-3 space-y-3 shadow-2xl">
          {/* Timeline Scrubber with Buffered Range & Chapter Markers */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between font-mono text-[12px] font-medium text-dark-on-surface-variant tabular-nums">
              <span>{formatTime(displayedPos)}</span>
              {chapterLabel && (
                <span className="text-dark-on-surface font-sans text-[11px] font-semibold">
                  {chapterLabel}
                </span>
              )}
              <span>{formatTime(state.duration_sec)}</span>
            </div>

            <div className="relative h-2 w-full rounded-full bg-dark-surface-container-highest overflow-hidden group">
              {/* Buffered track */}
              <div
                className="absolute inset-y-0 left-0 bg-dark-outline/55 transition-all duration-300"
                style={{ width: `${bufferedPct}%` }}
              />
              {/* Progress track */}
              <div
                className="absolute inset-y-0 left-0 bg-dark-primary"
                style={{ width: `${progressPct}%` }}
              />
              {/* OP / ED Chapter Markers */}
              {skipMarkers.map((m) => (
                <div
                  key={m.title}
                  title={m.title}
                  className="absolute inset-y-0 w-0.5 bg-dark-surface z-10 pointer-events-none"
                  style={{ left: `${m.pct}%` }}
                />
              ))}
              {/* Native Range Input for smooth scrubbing */}
              <input
                type="range"
                min={0}
                max={state.duration_sec || 100}
                step={0.5}
                value={displayedPos}
                onChange={(e) => handleSeekInput(Number(e.target.value))}
                onMouseUp={(e) => handleSeekCommit(Number((e.target as HTMLInputElement).value))}
                onTouchEnd={(e) => handleSeekCommit(Number((e.target as HTMLInputElement).value))}
                aria-label="Перемотка"
                className="absolute inset-0 w-full h-full opacity-0 cursor-pointer z-20"
              />
            </div>
          </div>

          {/* Transport & Tracks Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            {/* Left: Playback Transport */}
            <div className="flex items-center gap-1.5">
              {hasPrevEpisode && onPrevEpisode && (
                <button
                  type="button"
                  onClick={onPrevEpisode}
                  aria-label="Предыдущая серия"
                  className="w-8 h-8 rounded-full flex items-center justify-center text-dark-on-surface-variant hover:bg-dark-surface-container hover:text-dark-on-surface transition-colors cursor-pointer"
                >
                  <SkipBack className="h-4 w-4" />
                </button>
              )}

              <button
                type="button"
                onClick={() => handleSeekRelative(-10)}
                aria-label="Назад на 10 секунд"
                className="w-8 h-8 rounded-full flex items-center justify-center text-dark-on-surface-variant hover:bg-dark-surface-container hover:text-dark-on-surface transition-colors cursor-pointer"
              >
                <RotateCcw className="h-4 w-4" />
              </button>

              <button
                type="button"
                onClick={handleTogglePause}
                aria-label={state.paused ? "Воспроизвести" : "Пауза"}
                className="w-10 h-10 rounded-full bg-dark-primary text-dark-on-primary flex items-center justify-center hover:opacity-90 transition-opacity shadow-lg cursor-pointer mx-0.5"
              >
                {state.paused ? (
                  <Play className="h-4 w-4 fill-current ml-0.5" />
                ) : (
                  <Pause className="h-4 w-4 fill-current" />
                )}
              </button>

              <button
                type="button"
                onClick={() => handleSeekRelative(10)}
                aria-label="Вперёд на 10 секунд"
                className="w-8 h-8 rounded-full flex items-center justify-center text-dark-on-surface-variant hover:bg-dark-surface-container hover:text-dark-on-surface transition-colors cursor-pointer"
              >
                <RotateCw className="h-4 w-4" />
              </button>

              {hasNextEpisode && (
                <button
                  type="button"
                  onClick={onNextEpisode}
                  aria-label="Следующая серия"
                  title={labels.nextEpisodeNow}
                  className="w-8 h-8 rounded-full flex items-center justify-center text-dark-on-surface-variant hover:bg-dark-surface-container hover:text-dark-on-surface transition-colors cursor-pointer"
                >
                  <SkipForward className="h-4 w-4" />
                </button>
              )}

              {/* Volume */}
              <div className="flex items-center gap-1.5 pl-2">
                <button
                  type="button"
                  onClick={handleToggleMute}
                  aria-label={state.volume === 0 ? "Включить звук" : "Выключить звук"}
                  className="w-8 h-8 rounded-full flex items-center justify-center text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container transition-colors cursor-pointer"
                >
                  {state.volume === 0 ? (
                    <VolumeX className="h-4 w-4" />
                  ) : (
                    <Volume2 className="h-4 w-4" />
                  )}
                </button>
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={state.volume}
                  onChange={(e) => handleSetVolume(Number(e.target.value))}
                  aria-label="Громкость"
                  className="w-20 h-1 rounded-full appearance-none cursor-pointer accent-dark-primary"
                  style={{
                    background: `linear-gradient(to right, #ffffff ${state.volume}%, #48484a ${state.volume}%)`,
                  }}
                />
              </div>
            </div>

            {/* Right: Voiceover, Anime4K, Speed */}
            <div className="flex items-center gap-2">
              {voiceovers.length > 1 && onChangeVoiceover && (
                <div className="inline-flex items-center gap-1.5 pl-2.5 pr-1.5 py-1 rounded-full bg-dark-surface-container border border-dark-outline-variant/60">
                  <Mic className="h-3.5 w-3.5 text-dark-on-surface-variant shrink-0" />
                  <select
                    value={activeVoiceoverId}
                    onChange={(e) => {
                      pendingSeekRef.current = state.position_sec;
                      onChangeVoiceover(e.target.value);
                    }}
                    aria-label={labels.voiceover}
                    className="max-w-36 truncate bg-transparent text-[12px] font-semibold text-dark-on-surface focus:outline-none cursor-pointer"
                  >
                    {voiceovers.map((v) => (
                      <option key={v.id} value={v.id} className="bg-dark-surface-container-low">
                        {v.label}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              <div className="inline-flex items-center gap-1.5 pl-2.5 pr-1.5 py-1 rounded-full bg-dark-surface-container border border-dark-outline-variant/60">
                <Sparkles
                  className={`h-3.5 w-3.5 shrink-0 ${
                    upscale !== "off" ? "text-dark-tertiary" : "text-dark-on-surface-variant"
                  }`}
                />
                <select
                  value={upscale}
                  onChange={(e) => changeUpscale(e.target.value)}
                  aria-label={labels.upscale}
                  className="bg-transparent text-[12px] font-semibold text-dark-on-surface focus:outline-none cursor-pointer"
                >
                  <option value="off" className="bg-dark-surface-container-low">
                    Anime4K: Off
                  </option>
                  <option value="mode_a_fast" className="bg-dark-surface-container-low">
                    Anime4K A (Fast)
                  </option>
                  <option value="mode_b_fast" className="bg-dark-surface-container-low">
                    Anime4K B (720p)
                  </option>
                  <option value="mode_a_hq" className="bg-dark-surface-container-low">
                    Anime4K A+A (HQ)
                  </option>
                  <option value="mode_c_hq" className="bg-dark-surface-container-low">
                    Anime4K C+A (Denoise)
                  </option>
                </select>
              </div>

              <div className="inline-flex items-center gap-1 pl-2.5 pr-1.5 py-1 rounded-full bg-dark-surface-container border border-dark-outline-variant/60">
                <Gauge className="h-3.5 w-3.5 text-dark-on-surface-variant shrink-0" />
                <select
                  value={state.speed}
                  onChange={(e) => handleSetSpeed(Number(e.target.value))}
                  aria-label="Скорость"
                  className="bg-transparent font-mono text-[12px] font-medium text-dark-on-surface focus:outline-none cursor-pointer"
                >
                  {[0.5, 1, 1.25, 1.5, 2].map((sp) => (
                    <option key={sp} value={sp} className="bg-dark-surface-container-low">
                      {sp}x
                    </option>
                  ))}
                </select>
              </div>
            </div>
          </div>

          {/* Keyboard Shortcuts Hint Row */}
          <div className="hidden sm:flex items-center justify-between pt-2 border-t border-dark-outline-variant/40 text-dark-on-surface-variant font-mono text-[11px]">
            <div className="flex items-center gap-4">
              <span>
                <kbd className="px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface">
                  Space
                </kbd>{" "}
                Пауза
              </span>
              <span>
                <kbd className="px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface">
                  ←/→
                </kbd>{" "}
                ±10 сек
              </span>
              <span>
                <kbd className="px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface">
                  M
                </kbd>{" "}
                Звук
              </span>
              <span>
                <kbd className="px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface">
                  F
                </kbd>{" "}
                Полный экран
              </span>
              <span>
                <kbd className="px-1.5 py-0.5 rounded bg-dark-surface-container text-dark-on-surface">
                  Esc
                </kbd>{" "}
                Выход
              </span>
            </div>
            <span className="text-dark-on-surface-variant/80">
              Аппаратное декодирование: mpv
            </span>
          </div>
        </div>
      </footer>
    </div>
  );
}
