import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { readLibrary } from "./components/useDiscovery";
import type { ProfileConflict, ProfileRecord } from "./components/profileTypes";
import { compact } from "./profileData";
import type { TitleSummary } from "./types";

type Snapshot = {
  user: { id: string; username: string } | null;
  pending: number;
  merge_available: boolean;
  records: ProfileRecord[];
  conflicts: ProfileConflict[];
  error?: string;
};
type Action = { type: string; [key: string]: unknown };
const empty: Snapshot = { user: null, pending: 0, merge_available: false, records: [], conflicts: [] };
const legacyKeys = ["movex_favorites", "movex_bookmarks", "movex_history", "movex_discovery_v1"];

function legacyRecords() {
  const records = new Map<string, ProfileRecord>();
  const favorites = JSON.parse(localStorage.getItem("movex_favorites") ?? "[]");
  if (Array.isArray(favorites)) for (const id of favorites) {
    if (typeof id === "string" && id.trim()) records.set(id, { title_id: id, favorite: true });
  }
  for (const t of readLibrary("movex_bookmarks")) {
    if (records.has(t.id) || !localStorage.getItem("movex_favorites")) {
      records.set(t.id, { title_id: t.id, favorite: true, summary: compact(t) });
    }
  }
  for (const t of readLibrary("movex_history")) {
    records.set(t.id, { ...records.get(t.id), title_id: t.id, summary: compact(t), watched: true });
  }
  return [...records.values()];
}

export function useProfile(serverUrl: string, revision?: number | null, dataset?: string | null) {
  const [snapshot, setSnapshot] = useState({ serverUrl, data: empty, busy: true });
  const { data, busy } = snapshot.serverUrl === serverUrl ? snapshot : { data: empty, busy: true };
  const owner = data.user?.id ?? "guest";
  const dispatch = useRef<(url: string, expected: string, action: Action) => void>(() => {});
  const run = useCallback((action: Action) => dispatch.current(serverUrl, owner, action), [serverUrl, owner]);

  useEffect(() => {
    let active = true, busy = true, syncing = false, again = false;
    let data = empty;
    let queue = Promise.resolve();
    const publish = () => { if (active) setSnapshot({ serverUrl, data, busy }); };
    const owner = () => data.user?.id ?? "guest";
    const call = (action: Action, expected = owner()) =>
      invoke<Snapshot>("profile", { serverUrl, expected, action });
    const enqueue = (fn: () => Promise<void>) => {
      queue = queue.then(fn).catch(e => {
        busy = false;
        data = { ...data, error: e === "vault" ? "vault" : "storage" };
        publish();
      });
    };
    // A slow network request must never block local checkpoints.
    function sync() {
      if (!active || !data.user || busy) return;
      if (syncing) { again = true; return; }
      syncing = true;
      const expected = owner();
      void call({ type: "sync" }).catch(() => ({ error: "network" })).then(result => {
        syncing = false;
        enqueue(async () => {
          if (!active || expected !== owner()) return;
          data = { ...await call({ type: "view" }), error: result.error };
          publish();
          if (again) { again = false; sync(); }
        });
      });
    }
    dispatch.current = (url, expected, action) => {
      if (url !== serverUrl) return;
      if (action.type === "sync") return sync();
      enqueue(async () => {
        if (expected !== owner()) return;
        busy = action.type === "auth" || action.type === "logout";
        if (busy) publish();
        data = await call(action, expected);
        busy = false;
        publish();
        if (!data.error) sync();
      });
    };
    publish();
    enqueue(async () => {
      data = await call({ type: "view" });
      if (active && legacyKeys.some(k => localStorage.getItem(k))) {
        data = await call({ type: "migrate", records: legacyRecords() });
        if (!data.error) legacyKeys.forEach(k => localStorage.removeItem(k));
      }
      busy = false;
      publish();
      sync();
    });
    const timer = window.setInterval(sync, 60000);
    window.addEventListener("online", sync);
    window.addEventListener("focus", sync);
    return () => {
      active = false;
      window.clearInterval(timer);
      window.removeEventListener("online", sync);
      window.removeEventListener("focus", sync);
    };
  }, [serverUrl]);

  const ids = JSON.stringify(data.records.map(r => r.title_id).sort());
  const conflicts = JSON.stringify(data.conflicts.map(c => [c.title_id, c.field]));
  const [resolved, setResolved] = useState<{ serverUrl: string; map: Record<string, TitleSummary> }>();
  useEffect(() => {
    if (!revision || ids === "[]") return;
    let stale = false;
    const keys: string[] = JSON.parse(ids);
    void invoke<Record<string, TitleSummary>>("catalog_resolve", { serverUrl, ids: keys }).then(map => {
      if (stale) return;
      setResolved({ serverUrl, map });
      const aliases = keys.filter(k => map[k]?.id && map[k].id !== k).map(k => [k, map[k].id]);
      if (aliases.length) run({ type: "rekey", aliases });
    }).catch(() => {});
    return () => { stale = true; };
  }, [serverUrl, revision, dataset, ids, conflicts, run]);

  const records = useMemo(() => data.records.map(r => {
    const saved = r.summary;
    const fallback = saved && typeof saved.title_ru === "string" && Array.isArray(saved.genres)
      ? { ...compact(saved), id: r.title_id } : null;
    return { ...r, summary: (resolved?.serverUrl === serverUrl && resolved.map[r.title_id]) || fallback };
  }), [data.records, resolved, serverUrl]);
  return { ...data, records, busy, run };
}
