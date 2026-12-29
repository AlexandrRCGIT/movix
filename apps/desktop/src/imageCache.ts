const IS_WINDOWS =
  typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

/**
 * Wraps a remote image URL with the Tauri `imgcache` custom protocol so images
 * are stored on disk in `app_cache_dir/images` with oldest-first eviction at the selected limit.
 */
export function cachedImageUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  if (url.startsWith("//")) url = "https:" + url;
  if (!("__TAURI_INTERNALS__" in window)) return url;
  if (!url.startsWith("http://") && !url.startsWith("https://")) {
    return url;
  }
  const encoded = encodeURIComponent(url);
  return IS_WINDOWS
    ? `http://imgcache.localhost/v2?url=${encoded}`
    : `imgcache://localhost/v2?url=${encoded}`;
}
