import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { TitleSummary } from "../types";

type Snapshot = { titles: TitleSummary[]; indexing: boolean; failed?: boolean };
const cacheKey = "movex_discovery_v1";

export function readLibrary(key: string): TitleSummary[] {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(data) ? data.filter(t => t?.id && Array.isArray(t.genres)) : [];
  } catch { return []; }
}

export function storeLibrary(key: string, items: TitleSummary[]) {
  try { localStorage.setItem(key, JSON.stringify(items)); } catch { /* Storage may be full. */ }
}

export function mergeTitles(...lists: TitleSummary[][]) {
  const unique = new Map<string, TitleSummary>();
  for (const list of lists) for (const item of list) {
    if (!unique.has(item.id)) unique.set(item.id, item);
  }
  return [...unique.values()];
}

function normalize(s: string) {
  return s.toLowerCase().replaceAll("ё", "е").replace(/[^\p{L}\p{N}]+/gu, " ").trim();
}

export function useDiscovery(query: string, serverUrl: string) {
  const [all, setAll] = useState<TitleSummary[]>(() => readLibrary(cacheKey));
  const [indexing, setIndexing] = useState(true);
  const [failed, setFailed] = useState(false);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let received = false;
    async function refresh() {
      try {
        const snapshot: Snapshot = JSON.parse(await invoke<string>("unified_catalog", { serverUrl }));
        if (disposed) return;
        if (!Array.isArray(snapshot.titles)) throw new Error("Invalid catalog");
        if (snapshot.titles.length) {
          received = true;
          setAll(snapshot.titles);
        }
        setIndexing(snapshot.indexing);
        setFailed(!!snapshot.failed);
        const delay = snapshot.failed ? 60000 : snapshot.indexing ? (received ? 22000 : 1500) : 6 * 3600000;
        timer = setTimeout(refresh, delay);
      } catch {
        if (disposed) return;
        setFailed(true);
        setIndexing(false);
        timer = setTimeout(refresh, 60000);
        // Keep the latest releases available with a legacy or offline backend.
        if (!received) {
          received = true;
          try {
            const page = await invoke<Snapshot>("discovery_page", { page: 0 });
            if (!disposed) setAll(current => current.length ? current : page.titles);
          } catch { /* The retry action remains available. */ }
        }
      }
    }
    setIndexing(true);
    timer = setTimeout(refresh, 200);
    return () => { disposed = true; clearTimeout(timer); };
  }, [revision, serverUrl]);

  const searchIndex = useMemo(() => all.map(t =>
    normalize([t.title_ru, t.title_en, ...(t.aliases ?? [])].join(" "))), [all]);
  const titles = useMemo(() => {
    const words = normalize(query).split(" ").filter(Boolean);
    return words.length ? all.filter((_, i) => words.every(w => searchIndex[i].includes(w))) : all;
  }, [query, all, searchIndex]);
  return { titles, all, total: all.length, indexing, searching: indexing, failed,
    retry: () => setRevision(n => n + 1) };
}
