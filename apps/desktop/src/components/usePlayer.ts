import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { embedUrl, kodikPlayerUrl } from "../kodikUrl";
import type { Episode, PlayerStateDto, StreamSource } from "../types";

const initial: PlayerStateDto = {
  session_id: 0, sequence: 0, phase: "loading", target_sec: 10, preset: "off",
  initialized: false, video_ready: false, position_sec: 0, duration_sec: 0,
  paused: false, volume: 100, speed: 1, eof_reached: false,
  cache_duration_sec: 0, buffering: false,
};

let generation = 0;
const config = () => invoke<{ events: boolean; trace: boolean; rustPlayer: boolean }>("player_config");

export function usePlayer(titleId: string, episode: Episode, actionAt: number | undefined,
  visible: boolean, onEnd: () => void, onReset: () => void, failure: string) {

  const [state, setState] = useState(initial);
  const [rustPlayer, setRustPlayer] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [embed, setEmbed] = useState<string | null>(null);
  const [sources, setSources] = useState<StreamSource[]>([]);
  const [selectedQuality, setSelectedQuality] = useState("");
  const [request, setRequest] = useState<{ source?: StreamSource; at: number; actionAt?: number; refreshed?: boolean }>();
  const current = useRef(initial);
  const session = useRef(0);
  const order = useRef(0);
  const mark = useRef<(event: string) => void>(() => {});
  const callbacks = useRef({ visible, onEnd, onReset, failure });
  callbacks.current = { visible, onEnd, onReset, failure };
  const episodeKey = JSON.stringify([episode.season, episode.label ?? episode.number]);
  const lastEpisode = useRef(episodeKey);
  const pending = useRef({ paused: false, resume: episode.resume_sec ?? 0, force: false });
  const paint = useRef(0);
  const ready = useRef(false);
  const queuedSeek = useRef<number | null>(null);
  const close = useRef<() => void>(() => {});

  useEffect(() => {
    if (visible) setState(current.current);
  }, [visible]);

  // Cover the previous native surface before a source change can paint.
  useLayoutEffect(() => {
    generation = Math.max(generation + 1, Math.floor((performance.timeOrigin + performance.now()) * 1000));
    const id = generation;
    session.current = id;
    const choice = request?.actionAt === actionAt ? request : undefined;
    const start = choice?.at ?? actionAt ?? performance.now();
    const source = choice?.source;
    let kodikLink = embedUrl(episode.kodik_origin, episode.kodik_path);
    let checkedOrigin = !!choice?.refreshed;
    if (lastEpisode.current !== episodeKey) {
      pending.current = { paused: false, resume: episode.resume_sec ?? 0, force: false };
    }
    lastEpisode.current = episodeKey;
    ready.current = false;
    queuedSeek.current = null;
    current.current = { ...initial, session_id: id, paused: pending.current.paused,
      position_sec: pending.current.resume, preset: current.current.preset, volume: current.current.volume, speed: current.current.speed };
    setState(current.current);
    callbacks.current.onReset();
    setEmbed(null);
    setError(null);
    if (!source) setSources([]);
    let sequence = -1;
    let ended = false;
    let progressed = false;
    let uncovered = false;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    let timer: number | undefined;
    const active = () => !disposed && session.current === id;
    const stop = () => {
      if (disposed) return;
      disposed = true;
      ready.current = false;
      cancelAnimationFrame(paint.current);
      window.clearTimeout(timeout);
      window.clearTimeout(timer);
      unlisten?.();
      window.removeEventListener("focus", snapshot);
      void invoke("player_stop", { sessionId: id }).catch(() => {});
    };
    close.current = stop;
    const fail = (reason?: unknown) => {
      if (!active()) return;
      mark.current("error");
      if (episode.kodik_path && episode.catalog_server && !checkedOrigin && reason !== "kodik_region") {
        checkedOrigin = true;
        window.clearTimeout(timeout);
        void invoke<string | null>("catalog_origin", { serverUrl: episode.catalog_server, refresh: true })
          .then(origin => {
            if (!active()) return;
            const updated = embedUrl(origin, episode.kodik_path);
            if (updated && updated !== kodikLink) {
              setRequest({ at: performance.now(), actionAt, refreshed: true });
            } else fail(reason);
          }).catch(() => fail(reason));
        return;
      }
      stop();
      if (reason === "kodik_region") {
        setError("kodik_region");
        return;
      }
      const fallback = kodikPlayerUrl(kodikLink, pending.current.resume);
      if (fallback) {
        setSources([]);
        setEmbed(fallback);
      } else setError(callbacks.current.failure);
    };
    const timeout = window.setTimeout(fail, 15000);
    const receive = (next: PlayerStateDto) => {
      if (!active() || next.session_id !== id || next.sequence <= sequence) return;
      sequence = next.sequence;
      if (next.phase === "error") return fail();
      const prev = current.current;
      current.current = next;
      if (next.phase === "playing" || next.phase === "paused") {
        pending.current.resume = next.position_sec;
        if (!uncovered && next.video_ready) {
          window.clearTimeout(timeout);
          uncovered = true;
          requestAnimationFrame(() => { if (active()) mark.current("uncovered"); });
        }
        if (!progressed && !next.paused && next.position_sec > prev.position_sec && prev.phase === "playing") {
          progressed = true;
          mark.current("progress");
        }
      }
      if (!ended && next.eof_reached) {
        ended = true;
        callbacks.current.onEnd();
      }
      const skips = episode.skips;
      const crossed = skips && [skips.opening_start, (skips.opening_end ?? 0) - 1, skips.ending_start, (skips.ending_end ?? 0) - 1]
        .some(t => t != null && (prev.position_sec < t) !== (next.position_sec < t));
      if (callbacks.current.visible || crossed || next.phase !== prev.phase ||
        ["waiting", "loading", "restoring"].includes(next.phase) || next.video_ready !== prev.video_ready ||
        next.paused !== prev.paused || next.buffering !== prev.buffering) setState(next);
    };
    function snapshot() {
      if (active()) void invoke<PlayerStateDto>("player_get_state").then(receive).catch(fail);
    }

    mark.current = () => {};
    void (async () => {
      const flags = await config();
      if (!active()) return;
      setRustPlayer(flags.rustPlayer && !episode.stream_url);
      if (flags.trace) {
        mark.current = event => {
          void invoke("player_mark", { sessionId: id, event, ms: event === "action" ? 0 : performance.now() - start });
        };
        mark.current("action");
      }
      if (flags.events) {
        const off = await listen<PlayerStateDto>("player-state", e => receive(e.payload)).catch(() => null);
        if (!active()) { off?.(); return; }
        unlisten = off ?? undefined;
      }
      mark.current("source_request");
      if (episode.kodik_path && episode.catalog_server) {
        const origin = await invoke<string | null>("catalog_origin", { serverUrl: episode.catalog_server, refresh: false });
        if (!active()) return;
        kodikLink = embedUrl(origin, episode.kodik_path);
        if (!kodikLink) return fail();
      }
      const list = source ? [source] : episode.stream_url
        ? [{ kind: "mp4" as const, quality: "Torrent", url: episode.stream_url, label: "Torrent" }]
        : kodikLink
          ? await invoke<StreamSource[]>("extract_kodik_streams", { embedUrl: kodikLink, sessionId: id })
          : await invoke<StreamSource[]>("get_stream_sources", { titleId, episodeNumber: Math.max(1, Math.round(episode.number)), episodeId: episode.source_episode_id ?? null, sessionId: id });
      if (!active()) return;
      mark.current("source");
      if (!list.length) return fail();
      if (!source) setSources(list);
      setSelectedQuality(list[0].quality);
      const { resume, paused } = pending.current;
      mark.current("load");
      await invoke("player_load", { url: list[0].url, sessionId: id, resume, paused, events: !!unlisten, torrent: !!episode.stream_url });
      if (!active()) return;
      if (!flags.rustPlayer || episode.stream_url) window.clearTimeout(timeout);
      ready.current = true;
      if (paused !== pending.current.paused || pending.current.force) {
        await invoke("player_set_pause", { sessionId: id, order: ++order.current, paused: pending.current.paused });
        if (!active()) return;
      }
      pending.current.force = false;
      if (queuedSeek.current !== null) seek(queuedSeek.current);
      window.addEventListener("focus", snapshot);
      if (unlisten) snapshot();
      else {
        // Only poll quickly while waiting for the first frame. Never overlap IPC.
        const poll = async () => {
          await invoke<PlayerStateDto>("player_get_state").then(receive).catch(fail);
          if (active()) timer = window.setTimeout(poll, uncovered ? 500 : 80);
        };
        void poll();
      }
    })().catch(fail);
    return stop;
  }, [titleId, episode.number, episode.id, episode.kodik_path, episode.kodik_origin, episode.catalog_server, episode.stream_url, request, actionAt]);

  function pause(paused: boolean) {
    const sessionId = session.current;
    pending.current.paused = paused;
    pending.current.force = !paused && !ready.current;
    mark.current("pause_input");
    current.current = { ...current.current, paused };
    setState(current.current);
    cancelAnimationFrame(paint.current);
    paint.current = requestAnimationFrame(() => { if (session.current === sessionId) mark.current("pause_paint"); });
    if (ready.current) {
      void invoke("player_set_pause", { sessionId, order: ++order.current, paused })
        .catch(() => {
          if (session.current === sessionId && ready.current) setError(callbacks.current.failure);
        });
    }
  }
  function seek(positionSec: number, keyframes = false) {
    pending.current.resume = positionSec;
    current.current = { ...current.current, position_sec: positionSec };
    if (!keyframes) {
      mark.current("seek_input");
      setState(current.current);
    }
    if (!ready.current) {
      queuedSeek.current = positionSec;
      return;
    }
    const sessionId = session.current;
    void invoke("player_seek", { sessionId, order: ++order.current, positionSec, keyframes })
      .catch(() => {
        if (session.current === sessionId && ready.current && !keyframes) setError(callbacks.current.failure);
      });
  }
  return {
    state, setState, error, setError, sources, selectedQuality, current, pause, seek, embed, rustPlayer,
    embedTime: (seconds: number, duration: boolean) => {
      if (!duration) pending.current.resume = seconds;
      current.current = { ...current.current, [duration ? "duration_sec" : "position_sec"]: seconds };
      setState(current.current);
    },
    closePlayer: () => { mark.current("close"); close.current(); },
    switchQuality: (quality: string) => {
      const source = sources.find(s => s.quality === quality);
      if (source) setRequest({ source, actionAt, at: performance.now() });
    },
    retry: () => setRequest({ source: request?.actionAt === actionAt ? request?.source : undefined, actionAt, at: performance.now() }),
  };
}
