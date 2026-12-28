import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { TitleSummary } from "../types";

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

export type CatalogStatus = {
  dataset_id: string | null;
  revision: number | null;
  checked_at: number | null;
  applied_at: number | null;
  size_bytes: number;
  phase: "idle" | "checking" | "downloading" | "importing" | "error";
  progress: number | null;
  error: "network" | "not_ready" | "storage" | "invalid" | "upgrade" | null;
};

type SyncMode = "auto" | "refresh" | "restore";

export function useDiscovery(serverUrl: string) {
  const [state, setState] = useState<{
    serverUrl: string;
    status: CatalogStatus | null;
    busy: boolean;
  }>({ serverUrl, status: null, busy: true });
  const sync = useRef<(mode: SyncMode) => void>(() => {});

  useEffect(() => {
    let disposed = false;
    let running = false;
    let timer: number;
    let status: CatalogStatus | null = null;
    const readStatus = () => invoke<CatalogStatus>("catalog_status", { serverUrl });

    async function run(mode: SyncMode = "auto") {
      if (running || disposed) return;
      running = true;
      window.clearTimeout(timer);
      if (!status || mode !== "auto") setState({ serverUrl, status, busy: true });
      let polling = true;
      async function poll() {
        try {
          const next = await readStatus();
          if (!polling || disposed) return;
          status = next;
          if (mode !== "auto" || !status.error) setState({ serverUrl, status, busy: true });
        } catch { /* The sync result is authoritative. */ }
        if (polling && !disposed) timer = window.setTimeout(poll, 500);
      }
      void poll();
      try {
        status = await invoke<CatalogStatus>("catalog_sync", { serverUrl, mode });
      } catch (reason) {
        status = {
          dataset_id: status?.dataset_id ?? null,
          revision: status?.revision ?? null,
          checked_at: status?.checked_at ?? null,
          applied_at: status?.applied_at ?? null,
          size_bytes: status?.size_bytes ?? 0,
          phase: "error", error: reason === "invalid" ? "invalid" : "storage", progress: null,
        };
      } finally {
        polling = false;
        running = false;
        window.clearTimeout(timer);
      }
      if (disposed) return;
      setState({ serverUrl, status, busy: false });
      // Rust enforces the per-server deadline, including retries after failure.
      const due = (status.checked_at ?? 0) * 1000 + 30 * 60_000 - Date.now();
      timer = window.setTimeout(auto, due > 0 ? Math.min(due, 60_000) : 60_000);
    }
    const auto = () => void run();
    const onVisible = () => { if (!document.hidden) auto(); };
    sync.current = run;
    window.addEventListener("focus", auto);
    window.addEventListener("online", auto);
    document.addEventListener("visibilitychange", onVisible);
    timer = window.setTimeout(auto, 0);
    return () => {
      disposed = true;
      window.clearTimeout(timer);
      window.removeEventListener("focus", auto);
      window.removeEventListener("online", auto);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [serverUrl]);

  const current = state.serverUrl === serverUrl;
  return {
    serverUrl,
    status: current ? state.status : null,
    busy: !current || state.busy,
    retry: () => sync.current("refresh"),
    restore: () => sync.current("restore"),
  };
}

export type Discovery = ReturnType<typeof useDiscovery>;

export type CatalogFilters = {
  genres: string[];
  source: number;
  status: number;
  era: number;
  length: number;
  sort: number;
};

type CatalogPage = {
  titles: TitleSummary[];
  total: number;
  featured: TitleSummary[];
  genres: [string, number][];
  counts: Record<"source" | "status" | "era" | "length", number[]>;
};

type PageQuery = {
  query: string;
  filters: CatalogFilters;
  weights: Record<string, number>;
};

export const pageSize = 36;

export function useCatalogPage(catalog: Discovery, request: PageQuery | null, limit: number) {
  const { serverUrl, status } = catalog;
  const dataset = status?.dataset_id;
  const revision = status?.revision;
  const [loaded, setLoaded] = useState<{
    serverUrl: string;
    dataset: string | null | undefined;
    revision: number | null | undefined;
    request: PageQuery;
    page: CatalogPage;
  }>();
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const page = revision != null && loaded?.serverUrl === serverUrl ? loaded.page : undefined;
  const previous = loaded?.request === request && loaded?.dataset === dataset &&
    loaded?.revision === revision ? page : undefined;

  useEffect(() => {
    if (!request || revision == null || (previous && previous.titles.length >= Math.min(limit, previous.total))) {
      setLoading(false);
      setFailed(false);
      return;
    }
    let cancelled = false;
    async function readPages(request: PageQuery) {
      // Append on "Show more". After a revision change, replace the entire visible
      // range atomically so shifted boundaries cannot duplicate cards.
      const titles = previous ? [...previous.titles] : [];
      let page: CatalogPage;
      do {
        page = await invoke<CatalogPage>("catalog_page", {
          serverUrl,
          request: { ...request, offset: titles.length, limit: pageSize },
        });
        if (cancelled) return;
        titles.push(...page.titles);
      } while (titles.length < Math.min(limit, page.total) && page.titles.length === pageSize);
      setLoaded({ serverUrl, dataset, revision, request, page: { ...page, titles } });
    }

    setLoading(true);
    setFailed(false);
    void readPages(request).catch(() => {
      if (!cancelled) setFailed(true);
    }).finally(() => {
      if (!cancelled) setLoading(false);
    });
    return () => { cancelled = true; };
  }, [request, limit, serverUrl, dataset, revision, attempt, previous]);

  return { page, loading, failed, retry: () => setAttempt(n => n + 1) };
}
