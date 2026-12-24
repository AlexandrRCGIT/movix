import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowLeft,
  FastForward,
  Loader2,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  SkipForward,
  Sparkles,
  Volume2,
  VolumeX,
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

interface PlayerOverlayProps {
  titleId: string;
  titleName: string;
  episode: Episode;
  hasNextEpisode: boolean;
  onNextEpisode: () => void;
  onClose: () => void;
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
  hasNextEpisode,
  onNextEpisode,
  onClose,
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
  const [upscale, setUpscale] = useState<"off" | "hq">("off");
  const [nextCountdown, setNextCountdown] = useState<number | null>(null);

  const hideTimerRef = useRef<number | null>(null);
  const prebufferingRef = useRef(true);
  prebufferingRef.current = prebuffering;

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

    (async () => {
      try {
        const list = await invoke<StreamSource[]>("get_stream_sources", {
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
  }, [titleId, episode.number]);

  useEffect(() => {
    const id = window.setInterval(async () => {
      try {
        const s = await invoke<PlayerStateDto>("player_get_state");
        setState(s);
        if (prebufferingRef.current) {
          const remaining = s.duration_sec > 0 ? s.duration_sec - s.position_sec : Infinity;
          const target = Math.min(PREBUFFER_TARGET_SEC, Math.max(1, remaining - 0.5));
          if (s.cache_duration_sec >= target) {
            setPrebuffering(false);
            await invoke("player_set_pause", { paused: false });
          }
        }
        if (
          hasNextEpisode &&
          s.duration_sec > 10 &&
          (s.eof_reached || s.duration_sec - s.position_sec <= 1.5)
        ) {
          setNextCountdown((prev) => (prev === null ? 5 : prev));
        }
      } catch {
        // ignore polling error during shutdown
      }
    }, 300);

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
        invoke("player_toggle_pause");
      } else if (e.code === "ArrowLeft") {
        e.preventDefault();
        invoke("player_seek", { positionSec: Math.max(0, state.position_sec - 5) });
      } else if (e.code === "ArrowRight") {
        e.preventDefault();
        invoke("player_seek", { positionSec: state.position_sec + 5 });
      } else if (e.key.toLowerCase() === "f") {
        e.preventDefault();
        toggleFullscreen();
      } else if (e.code === "Escape") {
        if (isFullscreen) {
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
    const win = getCurrentWindow();
    const next = !isFullscreen;
    await win.setFullscreen(next);
    setIsFullscreen(next);
  };

  const switchQuality = async (quality: string) => {
    const src = sources.find((s) => s.quality === quality);
    if (!src) return;
    setSelectedQuality(quality);
    setPrebuffering(true);
    const pos = state.position_sec;
    await invoke("player_load", { url: src.url });
    if (pos > 2) {
      window.setTimeout(() => {
        invoke("player_seek", { positionSec: pos });
      }, 600);
    }
  };

  const forcePlayNow = async () => {
    setPrebuffering(false);
    await invoke("player_set_pause", { paused: false });
  };

  const toggleUpscale = async () => {
    const next = upscale === "off" ? "hq" : "off";
    setUpscale(next);
    await invoke("player_set_anime4k", { preset: next });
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

  const progressPct =
    state.duration_sec > 0
      ? Math.min(100, (state.position_sec / state.duration_sec) * 100)
      : 0;

  return (
    <div
      onMouseMove={bumpControls}
      onClick={bumpControls}
      className="fixed inset-0 z-50 flex flex-col justify-between bg-transparent select-none"
    >
      {/* Top gradient & bar */}
      <div
        className={`flex items-center justify-between px-6 py-4 bg-gradient-to-b from-black/80 via-black/40 to-transparent transition-opacity duration-300 ${
          controlsVisible || state.paused ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        <div className="flex items-center gap-4">
          <button
            onClick={handleClose}
            className="flex items-center gap-2 px-3 py-1.5 rounded-xl bg-white/10 hover:bg-white/20 backdrop-blur text-sm font-medium transition"
          >
            <ArrowLeft className="h-4 w-4" />
            {labels.back}
          </button>
          <div>
            <h2 className="text-sm font-semibold text-white line-clamp-1">{titleName}</h2>
            <p className="text-xs text-zinc-300">
              {labels.episode} {episode.number}
              {episode.name ? ` — ${episode.name}` : ""}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            onClick={toggleUpscale}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-medium backdrop-blur transition ${
              upscale === "hq"
                ? "bg-violet-600/80 text-white"
                : "bg-white/10 hover:bg-white/20 text-zinc-200"
            }`}
          >
            <Sparkles className="h-3.5 w-3.5" />
            {labels.upscale}: {upscale.toUpperCase()}
          </button>

          {sources.length > 0 && (
            <select
              value={selectedQuality}
              onChange={(e) => switchQuality(e.target.value)}
              aria-label={labels.quality}
              className="px-3 py-1.5 rounded-xl bg-white/10 hover:bg-white/20 backdrop-blur text-xs font-medium text-white focus:outline-none"
            >
              {sources.map((s) => (
                <option key={s.quality} value={s.quality} className="bg-zinc-900">
                  {s.quality}
                </option>
              ))}
            </select>
          )}

          <button
            onClick={toggleFullscreen}
            className="p-2 rounded-xl bg-white/10 hover:bg-white/20 backdrop-blur transition"
          >
            {isFullscreen ? <Minimize2 className="h-4 w-4" /> : <Maximize2 className="h-4 w-4" />}
          </button>
        </div>
      </div>

      {/* Center area (error or click to toggle play) */}
      <div
        onDoubleClick={toggleFullscreen}
        onClick={() => {
          if (!prebuffering) invoke("player_toggle_pause");
        }}
        className="flex-1 flex items-center justify-center relative"
      >
        {(prebuffering || state.buffering) && !error && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex flex-col items-center gap-3 px-6 py-4 rounded-2xl bg-zinc-950/85 border border-zinc-800 backdrop-blur-md shadow-2xl"
          >
            <div className="flex items-center gap-2.5 text-sm font-medium text-zinc-100">
              <Loader2 className="h-4 w-4 animate-spin text-violet-400" />
              <span>
                {labels.buffering}: {Math.min(PREBUFFER_TARGET_SEC, state.cache_duration_sec).toFixed(1)}s / {PREBUFFER_TARGET_SEC}s
              </span>
            </div>
            <div className="w-48 h-1.5 rounded-full bg-zinc-800 overflow-hidden">
              <div
                className="h-full bg-violet-500 transition-all duration-300"
                style={{
                  width: `${Math.min(100, (state.cache_duration_sec / PREBUFFER_TARGET_SEC) * 100)}%`,
                }}
              />
            </div>
            {prebuffering && (
              <button
                onClick={forcePlayNow}
                className="px-3 py-1 rounded-lg bg-white/10 hover:bg-white/20 text-xs text-zinc-200 transition"
              >
                {labels.playNow}
              </button>
            )}
          </div>
        )}

        {error && (
          <div className="px-4 py-3 rounded-xl bg-rose-950/90 border border-rose-500/40 text-sm text-rose-200">
            {error}
          </div>
        )}

        {/* Skip OP / ED floating button */}
        {(inOpening || inEnding) && (
          <button
            onClick={(e) => {
              e.stopPropagation();
              const target = inOpening
                ? episode.skips?.opening_end
                : episode.skips?.ending_end;
              if (target != null) invoke("player_seek", { positionSec: target });
            }}
            className="absolute bottom-6 right-8 flex items-center gap-2 px-4 py-2.5 rounded-xl bg-violet-600/90 hover:bg-violet-500 text-sm font-semibold text-white shadow-xl backdrop-blur transition"
          >
            <FastForward className="h-4 w-4" />
            {inOpening ? labels.skipOpening : labels.skipEnding}
          </button>
        )}

        {/* Next episode countdown */}
        {nextCountdown !== null && (
          <div
            onClick={(e) => e.stopPropagation()}
            className="absolute bottom-6 right-8 flex items-center gap-3 px-4 py-3 rounded-2xl bg-zinc-900/90 border border-zinc-700 backdrop-blur shadow-2xl"
          >
            <span className="text-sm text-zinc-200">
              {labels.nextEpisodeIn.replace("{sec}", String(nextCountdown))}
            </span>
            <button
              onClick={onNextEpisode}
              className="px-3 py-1.5 rounded-lg bg-violet-600 hover:bg-violet-500 text-xs font-semibold text-white"
            >
              {labels.nextEpisodeNow}
            </button>
            <button
              onClick={() => setNextCountdown(null)}
              className="px-2.5 py-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 text-xs text-zinc-300"
            >
              {labels.cancel}
            </button>
          </div>
        )}
      </div>

      {/* Bottom controls */}
      <div
        className={`px-6 pb-5 pt-8 bg-gradient-to-t from-black/85 via-black/50 to-transparent space-y-3 transition-opacity duration-300 ${
          controlsVisible || state.paused ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        {/* Seekbar */}
        <div className="relative flex items-center group">
          <input
            type="range"
            min={0}
            max={state.duration_sec || 100}
            step={0.5}
            value={state.position_sec}
            onChange={(e) => invoke("player_seek", { positionSec: Number(e.target.value) })}
            className="w-full h-1.5 bg-white/20 rounded-full appearance-none cursor-pointer accent-violet-500"
            style={{
              background: `linear-gradient(to right, #8b5cf6 ${progressPct}%, rgba(255,255,255,0.2) ${progressPct}%)`,
            }}
          />
        </div>

        <div className="flex items-center justify-between text-sm">
          <div className="flex items-center gap-3">
            <button
              onClick={() => invoke("player_toggle_pause")}
              className="p-2 rounded-xl bg-white/10 hover:bg-white/20 transition"
            >
              {state.paused ? <Play className="h-4 w-4 fill-white" /> : <Pause className="h-4 w-4" />}
            </button>

            {hasNextEpisode && (
              <button
                onClick={onNextEpisode}
                className="p-2 rounded-xl bg-white/10 hover:bg-white/20 transition"
                title={labels.nextEpisodeNow}
              >
                <SkipForward className="h-4 w-4" />
              </button>
            )}

            <span className="text-xs font-mono text-zinc-300">
              {formatTime(state.position_sec)} / {formatTime(state.duration_sec)}
            </span>
          </div>

          <div className="flex items-center gap-4">
            <select
              value={state.speed}
              onChange={(e) => invoke("player_set_speed", { speed: Number(e.target.value) })}
              className="px-2 py-1 rounded-lg bg-white/10 text-xs font-medium text-white focus:outline-none"
            >
              {[0.5, 1, 1.25, 1.5, 2].map((sp) => (
                <option key={sp} value={sp} className="bg-zinc-900">
                  {sp}x
                </option>
              ))}
            </select>

            <div className="flex items-center gap-2">
              <button
                onClick={() =>
                  invoke("player_set_volume", { volume: state.volume > 0 ? 0 : 100 })
                }
                className="text-zinc-300 hover:text-white"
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
                onChange={(e) => invoke("player_set_volume", { volume: Number(e.target.value) })}
                className="w-20 h-1 accent-violet-500 cursor-pointer"
              />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
