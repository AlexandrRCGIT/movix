// Trust the current material URL supplied by the backend, never the host
// of an individual episode. A server override can switch all materials at once.
export function playerOrigin(link: string): string | null {
  try {
    const url = new URL(link.startsWith("//") ? "https:" + link : link);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.port ||
        !/^[a-z0-9.-]+\.[a-z]{2,}$/i.test(url.hostname) ||
        /\.(localhost|local|internal)$/i.test(url.hostname)) return null;
    return "https://" + url.hostname;
  } catch { return null; }
}

export function episodePath(link: string): string | null {
  try {
    if (!link || link.includes("\\") || !/^(?:https?:\/\/|\/)/i.test(link)) return null;
    const raw = link.split(/[?#]/, 1)[0];
    if (/[\u0000-\u0020]/.test(link) || /%(?:2f|5c|2e|25)/i.test(raw) ||
        raw.split("/").some(part => part === "." || part === "..")) return null;
    const url = new URL(link, "https://relative.invalid");
    if (url.username || url.password || url.port || !/^\/(seria|serial|video)\/[^/]/.test(url.pathname)) return null;
    return url.pathname + url.search + url.hash;
  } catch { return null; }
}

export function embedUrl(origin?: string | null, path?: string | null): string | null {
  if (!origin || !path || playerOrigin(origin) !== origin || episodePath(path) !== path) return null;
  return origin + path;
}

export function kodikPlayerUrl(link: string | null, position: number) {
  if (!link) return null;
  const url = new URL(link);
  url.searchParams.set("only_episode", "true");
  url.searchParams.set("hide_selectors", "true");
  if (position > 0) url.searchParams.set("start_from", String(Math.floor(position)));
  return url.href;
}
