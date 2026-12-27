import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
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
import type { Episode } from "../types";
import { cachedImageUrl } from "../imageCache";
import "./PlayerOverlay.css";
import { usePlayer } from "./usePlayer";
import { KodikFrame } from "./KodikFrame";

export interface VoiceoverOption {
  id: string;
  label: string;
}

interface PlayerOverlayProps {
  onStarted?: () => void;
  actionAt?: number;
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
    episodes: string;
    autoplay: string;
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
    retry: string;
    playbackError: string;
    regionError?: string;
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
  onStarted,
  actionAt,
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
  const [controlsVisible, setControlsVisible] = useState(true);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [upscale, setUpscale] = useState<string>("off");
  const [nextCountdown, setNextCountdown] = useState<number | null>(null);
  const [playlistRequested, setPlaylistRequested] = useState(false);
  const playlistOpen = playlistRequested && episodes.length > 1 && !!onSelectEpisode;
  const playlistToggle = useRef<HTMLButtonElement>(null);
  const activeRow = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (playlistOpen) activeRow.current?.scrollIntoView({ block: "nearest" });
  }, [playlistOpen, episode.id]);
  const [autoplayEnabled, setAutoplayEnabled] = useState(
    () => localStorage.getItem("movex_autoplay") !== "false",
  );
  const [draggingPos, setDraggingPos] = useState<number | null>(null);
  const [revealed, setRevealed] = useState(false);

  const hideTimerRef = useRef<number | null>(null);
  const advanced = useRef(false);
  const recorded = useRef(false);
  const { state, setState, error, setError, sources, selectedQuality, current, pause, seek,
    closePlayer, switchQuality, retry, embed, embedTime } = usePlayer(titleId, episode, actionAt, controlsVisible || playlistOpen,
    () => {
      if (autoplayEnabled && hasNextEpisode) setNextCountdown(5);
    }, () => {
      advanced.current = false;
      setNextCountdown(null);
      setDraggingPos(null);
      setRevealed(false);
      setControlsVisible(true);
    }, labels.playbackError);
  const prebuffering = ["loading", "restoring", "waiting"].includes(state.phase);
  useEffect(() => {
    if (!recorded.current && state.phase === "playing" && state.video_ready) {
      recorded.current = true;
      onStarted?.();
    }
  }, [state.phase, state.video_ready, onStarted]);
  const fill = Math.min(1, state.cache_duration_sec / (state.target_sec || 3));
  const lastSeekSentRef = useRef<number>(0);
  const lastNonZeroVolumeRef = useRef<number>(100);

  const handleTogglePause = () => {
    pause(!current.current.paused);
    setNextCountdown(null);
  };

  const handleSeekRelative = (deltaSec: number) => {
    const maxDur = state.duration_sec > 0 ? state.duration_sec : Infinity;
    const next = Math.max(0, Math.min(maxDur, current.current.position_sec + deltaSec));
    seek(next);
    setNextCountdown(null);
  };

  const handleSeekInput = (val: number) => {
    setDraggingPos(val);
    const now = performance.now();
    if (now - lastSeekSentRef.current >= 160) {
      lastSeekSentRef.current = now;
      seek(val, true);
    }
  };

  const handleSeekCommit = (val: number) => {
    setDraggingPos(null);
    seek(val);
    setNextCountdown(null);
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
    const next = !autoplayEnabled;
    setAutoplayEnabled(next);
    localStorage.setItem("movex_autoplay", String(next));
    if (!next) setNextCountdown(null);
  };

  const bumpControls = () => {
    setControlsVisible(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    hideTimerRef.current = window.setTimeout(() => {
      setControlsVisible(false);
    }, 3000);
  };

  useEffect(() => {
    if (revealed && !state.paused && !playlistOpen) bumpControls();
    return () => window.clearTimeout(hideTimerRef.current ?? undefined);
  }, [revealed, state.paused, playlistOpen]);

  const advance = () => {
    if (advanced.current) return;
    advanced.current = true;
    setNextCountdown(null);
    onNextEpisode();
  };

  useEffect(() => {
    if (nextCountdown === null) return;
    if (nextCountdown <= 0) {
      advance();
      return;
    }
    const timer = window.setTimeout(() => {
      setNextCountdown((c) => (c !== null ? c - 1 : null));
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [nextCountdown, onNextEpisode]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (embed && e.code !== "Escape" && e.code !== "KeyF") return;
      if (e.altKey || e.ctrlKey || e.metaKey || e.target instanceof HTMLSelectElement) return;
      if (e.code === "Space" && e.target instanceof HTMLElement &&
        (e.target === playlistToggle.current || e.target.closest("#player-episodes"))) return;
      if (e.repeat && !["ArrowLeft", "ArrowRight"].includes(e.code)) return;
      bumpControls();
      if (e.target instanceof HTMLInputElement && e.target.type === "range" &&
        ["ArrowLeft", "ArrowRight"].includes(e.code)) return;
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
          setPlaylistRequested(false);
          playlistToggle.current?.focus({ preventScroll: true });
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

  const handleClose = () => {
    advanced.current = true;
    closePlayer();
    onClose();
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

  const forcePlayNow = () => pause(false);

  useEffect(() => {
    if (state.initialized) setUpscale(state.preset);
  }, [state.initialized, state.preset]);

  const applyingPreset = useRef(false);
  const changeUpscale = async (preset: string) => {
    if (applyingPreset.current || preset === upscale) return;
    applyingPreset.current = true;
    setError(null);
    try {
      await invoke("player_set_anime4k", { preset });
      setUpscale(preset);
    } catch (err) {
      setError(String(err));
    } finally {
      applyingPreset.current = false;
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

  // Keep the last frame during a network stall. A new source resets this latch.
  useEffect(() => {
    if (state.video_ready && !prebuffering) setRevealed(true);
  }, [state.video_ready, prebuffering]);
  const showChrome = !!embed || !revealed || controlsVisible || state.paused || playlistOpen || !!error;
  const preview = cachedImageUrl(episode.preview_url);
  const alternate = episode.kodik_embed_url && onChangeVoiceover &&
    voiceovers.some(v => v.id === "anilibria") ? (
      <button type="button" className="shrink-0 rounded-full bg-white px-4 py-2 text-xs font-semibold text-black cursor-pointer"
        onClick={() => onChangeVoiceover("anilibria")}>
        AniLibria · {labels.episode} {episode.number}
      </button>
    ) : null;

  return (
    <div
      onMouseMove={bumpControls}
      onClick={bumpControls}
      className="player fixed inset-0 z-50 flex flex-col select-none text-dark-on-surface"
      data-chrome={showChrome}
      data-playlist={playlistOpen}
    >
      <div className="player-cover" aria-hidden="true" data-revealed={revealed && !error}>
        {preview && <img key={preview} src={preview} alt="" decoding="async"
          onLoad={e => { e.currentTarget.classList.add("loaded"); }} />}
      </div>
      <div className="episode-shade" aria-hidden="true" />
      {/* Top Contextual Vibrancy Toolbar */}
      <header
        className={`h-16 relative shrink-0 px-6 flex items-center justify-between gap-4 ${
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
          {embed && <>
            {alternate}
            <button type="button" className="text-sm cursor-pointer" onClick={retry}>Kodik · {labels.retry}</button>
            {voiceovers.length > 1 && onChangeVoiceover && (
              <select aria-label={labels.voiceover} className="max-w-36 rounded-lg bg-zinc-800 p-1 text-xs"
                value={activeVoiceoverId} onChange={e => onChangeVoiceover(e.target.value)}>
                {voiceovers.map(v => <option key={v.id} value={v.id}>{v.label}</option>)}
              </select>
            )}
          </>}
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
              onClick={() => setPlaylistRequested((v) => !v)}
              ref={playlistToggle}
              aria-expanded={playlistOpen}
              aria-controls={playlistOpen ? "player-episodes" : undefined}
              className="episode-toggle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-semibold cursor-pointer"
            >
              {playlistOpen ? <X className="size-3.5" /> : <ListVideo className="size-3.5" />}
              {labels.episodes}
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
          onDoubleClick={e => { if (e.target === e.currentTarget) void toggleFullscreen(); }}
          onClick={() => {
            if (playlistOpen) {
              setPlaylistRequested(false);
              return;
            }
            if (!prebuffering) handleTogglePause();
          }}
          className="flex-1 flex items-center justify-center relative bg-transparent"
        >
          {embed && <KodikFrame key={embed} src={embed} onTime={embedTime}
            onStarted={() => {
              if (!recorded.current) onStarted?.();
              recorded.current = true;
            }}
            onEnd={() => { if (autoplayEnabled && hasNextEpisode) setNextCountdown(5); }} />}
          {!embed && (!revealed || prebuffering || state.buffering) && !error && (
            <div
              onClick={(e) => e.stopPropagation()}
              className="player-loading"
              data-compact={revealed}
            >
              {!revealed && <>
                <span className="text-xs font-semibold tracking-widest uppercase text-blue-300">
                  {labels.episode} {episode.number}
                </span>
                <strong className="line-clamp-2 text-3xl tracking-tight">{episode.name || titleName}</strong>
              </>}
              <div role="status" className="flex items-center gap-2 text-sm text-white/80">
                <Loader2 className="size-4 motion-safe:animate-spin" />
                {labels.buffering}
              </div>
              {!revealed && <div className="player-meter">
                <div style={{ transform: `scaleX(${fill})` }} />
              </div>}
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
              className="max-w-md px-6 py-5 rounded-2xl bg-black/70 text-sm text-center text-white backdrop-blur-xl shadow-xl"
            >
              <p>{error === "kodik_region" ? labels.regionError ?? labels.playbackError : error}</p>
              <div className="mt-4 flex flex-wrap items-center justify-center gap-4">
                {alternate}
                <button className="cursor-pointer hover:underline" onClick={retry}>{labels.retry}</button>
                <button className="cursor-pointer hover:underline" onClick={handleClose}>{labels.back}</button>
              </div>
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
                if (target != null) seek(target);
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
                onClick={advance}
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

        {playlistOpen && onSelectEpisode && (
          <aside id="player-episodes" className="episode-panel" aria-label={labels.episodes}>
            <div className="flex items-center justify-between gap-3 pb-3">
              <h2 className="flex items-baseline gap-2 text-lg font-bold">
                {labels.episodes}
                <span className="text-sm font-normal text-white/55">{episodes.length}</span>
              </h2>
              <label className="flex cursor-pointer items-center gap-2 py-2 text-xs text-white/80">
                {labels.autoplay}
                <input
                  type="checkbox"
                  role="switch"
                  checked={autoplayEnabled}
                  onChange={toggleAutoplay}
                  className="episode-autoplay"
                />
              </label>
            </div>

            <div className="episode-list">
              {episodes.map((ep) => {
                const active = ep.id === episode.id;
                const duration = active && state.duration_sec > 0 ? state.duration_sec : ep.duration_sec;
                const title = ep.name || `${labels.episode} ${ep.number}`;
                return (
                  <button
                    key={ep.id}
                    ref={active ? activeRow : null}
                    type="button"
                    className="episode-row"
                    aria-current={active ? "true" : undefined}
                    onClick={() => { if (!active) onSelectEpisode(ep); }}
                  >
                    <span className="episode-index">
                      {active ? (
                        <>
                          <Play aria-hidden="true" className="size-3.5 fill-current" />
                          <span className="sr-only">{labels.episode} {ep.number}</span>
                        </>
                      ) : String(ep.number).padStart(2, "0")}
                    </span>
                    <span className="min-w-0">
                      <span className="block truncate" title={title}>{title}</span>
                      {active && (
                        <span className="mt-1 flex items-center gap-2 text-[11px] font-medium tabular-nums">
                          {formatTime(displayedPos)}
                          {duration != null && duration > 0 && (
                            <span className="h-0.5 flex-1 overflow-hidden rounded-full bg-white/20">
                              <span className="block h-full bg-current"
                                style={{ width: `${Math.min(100, displayedPos / duration * 100)}%` }} />
                            </span>
                          )}
                        </span>
                      )}
                    </span>
                    <span className="episode-duration">
                      {duration != null && duration > 0 && formatTime(duration)}
                    </span>
                  </button>
                );
              })}
            </div>
          </aside>
        )}
      </div>

      {/* Bottom Apple TV+ Translucent Player HUD Controls */}
      {!embed && <footer
        className={`relative px-6 pb-5 pt-2 ${
          showChrome ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        <div className="space-y-3">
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

            <div className="player-track relative h-1 w-full rounded-full bg-white/25 group">
              {/* Buffered track */}
              <div
                className="absolute inset-y-0 left-0 bg-white/35 rounded-full"
                style={{ width: `${bufferedPct}%` }}
              />
              {/* Progress track */}
              <div
                className="player-position absolute inset-y-0 left-0 rounded-full bg-blue-400"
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
                onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
                onPointerUp={(e) => handleSeekCommit(Number(e.currentTarget.value))}
                onPointerCancel={() => setDraggingPos(null)}
                onKeyUp={(e) => {
                  if (draggingPos !== null) handleSeekCommit(Number(e.currentTarget.value));
                }}
                aria-label="Перемотка"
                className="absolute inset-x-0 top-1/2 -translate-y-1/2 w-full h-6 opacity-0 cursor-pointer z-20"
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
                  onClick={advance}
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

        </div>
      </footer>}
    </div>
  );
}
