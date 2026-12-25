const IS_WINDOWS =
  typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

/**
 * Wraps a remote image URL with the Tauri `imgcache` custom protocol so images
 * are stored on disk in `app_cache_dir/images` with LRU eviction (200 MB limit).
 */
export function cachedImageUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  if (!url.startsWith("http://") && !url.startsWith("https://")) {
    return url;
  }
  const encoded = encodeURIComponent(url);
  return IS_WINDOWS
    ? `http://imgcache.localhost/?url=${encoded}`
    : `imgcache://localhost/?url=${encoded}`;
}
