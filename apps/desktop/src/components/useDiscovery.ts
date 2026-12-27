import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { TitleSummary } from "../types";

type Page = { titles: TitleSummary[]; pages: number; total: number };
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

export function useDiscovery(query: string) {
  const [library, setLibrary] = useState(() => readLibrary(cacheKey));
  const [latest, setLatest] = useState<TitleSummary[]>([]);
  const [matches, setMatches] = useState<TitleSummary[]>([]);
  const [total, setTotal] = useState(0);
  const [indexing, setIndexing] = useState(true);
  const [failed, setFailed] = useState(false);
  const [revision, setRevision] = useState(0);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState(false);
  const cached = useRef(library);
  useEffect(() => {
    let disposed = false;
    const fetchPage = (page: number) => invoke<Page>("discovery_page", { page });
    setFailed(false);
    setIndexing(true);
    void fetchPage(0).then(result => {
      if (!disposed) setLatest(result.titles);
    }).catch(() => {});
    void (async () => {
      if (!revision && cached.current.length &&
        Date.now() - Number(localStorage.getItem(cacheKey + "_time")) < 6 * 3600000) return;
      let entries: TitleSummary[] = [];
      for (let page = 1; !disposed; page++) {
        const batch = await fetchPage(page);
        if (disposed) return;
        setTotal(batch.total);
        entries = mergeTitles(entries, batch.titles);
        if (!cached.current.length && (page === 1 || page % 4 === 0)) setLibrary(entries);
        if (page >= batch.pages || !batch.titles.length) break;
        await new Promise(resolve => setTimeout(resolve, 350));
      }
      if (!disposed) {
        setLibrary(entries);
        cached.current = entries;
        try {
          localStorage.setItem(cacheKey, JSON.stringify(entries));
          localStorage.setItem(cacheKey + "_time", String(Date.now()));
        } catch { /* Still usable in memory. */ }
      }
    })().catch(() => { if (!disposed) setFailed(true); })
      .finally(() => { if (!disposed) setIndexing(false); });
    return () => { disposed = true; };
  }, [revision]);

  useEffect(() => {
    setMatches([]);
    setSearchError(false);
    setSearching(!!query);
    if (!query) return;
    let disposed = false;
    const id = setTimeout(() => {
      void invoke<TitleSummary[]>("search_anime", { query }).then(list => {
        if (!disposed) setMatches(list);
      }).catch(() => { if (!disposed) setSearchError(true); })
        .finally(() => { if (!disposed) setSearching(false); });
    }, 320);
    return () => { disposed = true; clearTimeout(id); };
  }, [query, revision]);
  const all = mergeTitles(latest, library);
  const search = query.toLowerCase();
  const local = all.filter(t => (t.title_ru + " " + (t.title_en ?? "")).toLowerCase().includes(search));
  const byId = new Map(all.map(t => [t.id, t]));
  const titles = query ? mergeTitles(local, matches.map(t => byId.get(t.id) ?? t)) : all;
  return { titles, all, total, indexing, searching, failed: failed || searchError,
    retry: () => setRevision(n => n + 1) };
}
