use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde::Serialize;

const MIB: u64 = 1024 * 1024;
const LIMITS: [u64; 3] = [200 * MIB, 500 * MIB, 1024 * MIB];
const LIMIT_FILE: &str = "image-cache-limit";

#[derive(Debug, Clone, Serialize)]
pub struct ImageCacheStats {
    pub size_bytes: u64,
    pub file_count: usize,
    pub limit_bytes: u64,
}

pub struct ImageCache {
    dir: PathBuf,
    limit_bytes: Mutex<u64>,
    client: Client,
    cleaning: AtomicBool,
    downloads: tokio::sync::Semaphore,
    // Limit duplicate in-flight requests without retaining a map of every URL.
    stripes: [tokio::sync::Mutex<()>; 64],
}

impl ImageCache {
    pub fn new(dir: PathBuf, client: Client) -> Self {
        let _ = fs::create_dir_all(&dir);
        Self {
            dir,
            limit_bytes: Mutex::new(LIMITS[0]),
            client,
            cleaning: AtomicBool::new(false),
            downloads: tokio::sync::Semaphore::new(8),
            stripes: std::array::from_fn(|_| tokio::sync::Mutex::new(())),
        }
    }

    pub fn load_limit(&self, config: &Path) {
        let saved = fs::read_to_string(config.join(LIMIT_FILE))
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| LIMITS.contains(value));
        *self.limit_bytes.lock().unwrap() = saved.unwrap_or(LIMITS[0]);
    }

    pub fn set_limit(&self, config: &Path, bytes: u64) -> Result<ImageCacheStats, String> {
        if !LIMITS.contains(&bytes) {
            return Err("Invalid image cache limit".into());
        }
        {
            let mut limit = self.limit_bytes.lock().unwrap();
            fs::create_dir_all(config).map_err(|e| e.to_string())?;
            let mut file = tempfile::NamedTempFile::new_in(config).map_err(|e| e.to_string())?;
            write!(file, "{bytes}").map_err(|e| e.to_string())?;
            file.persist(config.join(LIMIT_FILE))
                .map_err(|e| e.to_string())?;
            *limit = bytes;
        }
        self.enforce_limit();
        Ok(self.stats())
    }

    fn key_for_url(url: &str) -> String {
        // Stable FNV-1a 64-bit hash (avoids adding an extra crate dependency)
        let mut h1: u64 = 0xcbf29ce484222325;
        let mut h2: u64 = 0x84222325cbf29ce4;
        for b in url.bytes() {
            h1 ^= b as u64;
            h1 = h1.wrapping_mul(0x100000001b3);
            h2 = h2.wrapping_mul(0x100000001b3);
            h2 ^= b as u64;
        }
        format!("{h1:016x}{h2:016x}")
    }

    // The CDN sometimes returns a queue acknowledgement with a successful HTTP status.
    fn image_ext(bytes: &[u8]) -> Option<&'static str> {
        match bytes {
            [0xff, 0xd8, 0xff, ..] => Some("jpg"),
            b if b.starts_with(b"\x89PNG\r\n\x1a\n") => Some("png"),
            b if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") => Some("gif"),
            b if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => Some("webp"),
            b if b.get(4..12) == Some(b"ftypavif") => Some("avif"),
            _ => None,
        }
    }

    fn mime_from_ext(ext: &str) -> &'static str {
        match ext {
            "webp" => "image/webp",
            "png" => "image/png",
            "avif" => "image/avif",
            "gif" => "image/gif",
            _ => "image/jpeg",
        }
    }

    fn find_cached(&self, key: &str) -> Option<PathBuf> {
        for ext in ["webp", "jpg", "png", "gif", "avif"] {
            let path = self.dir.join(format!("{key}.{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
        None
    }

    pub async fn get_or_fetch(
        self: &Arc<Self>,
        url: &str,
    ) -> Result<(Vec<u8>, &'static str), String> {
        let key = Self::key_for_url(url);
        let stripe = u8::from_str_radix(&key[..2], 16).unwrap() as usize % self.stripes.len();
        let _request = self.stripes[stripe].lock().await;

        if let Some(path) = self.find_cached(&key) {
            if let Ok(bytes) = fs::read(&path) {
                if let Some(ext) = Self::image_ext(&bytes) {
                    return Ok((bytes, Self::mime_from_ext(ext)));
                }
                let _ = fs::remove_file(path);
            }
        }

        let _slot = self.downloads.acquire().await.map_err(|e| e.to_string())?;
        let mut resp = self
            .client
            .get(url)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|_| "Failed to fetch image")?;

        if !resp.status().is_success() {
            return Err(format!("Image HTTP {}", resp.status()));
        }

        let max_bytes = 16 * 1024 * 1024;
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| "Incomplete image")? {
            if bytes.len() + chunk.len() > max_bytes {
                return Err("Image exceeds cache limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }

        let ext = Self::image_ext(&bytes).ok_or("Invalid image response")?;

        let _ = fs::create_dir_all(&self.dir);
        let target = self.dir.join(format!("{key}.{ext}"));
        let tmp = self.dir.join(format!(
            "{key}.{ext}.{}.tmp",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        if fs::write(&tmp, &bytes).is_ok() {
            if fs::rename(&tmp, &target).is_err() {
                let _ = fs::remove_file(tmp);
            } else if !self.cleaning.swap(true, Ordering::Relaxed) {
                let cache = Arc::clone(self);
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(750)).await;
                    cache.cleaning.store(false, Ordering::Relaxed);
                    tokio::task::spawn_blocking(move || cache.enforce_limit());
                });
            }
        }
        Ok((bytes, Self::mime_from_ext(ext)))
    }

    pub fn stats(&self) -> ImageCacheStats {
        let mut size_bytes: u64 = 0;
        let mut file_count: usize = 0;
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() && entry.path().extension().is_none_or(|ext| ext != "tmp") {
                        size_bytes = size_bytes.saturating_add(meta.len());
                        file_count += 1;
                    }
                }
            }
        }
        ImageCacheStats {
            size_bytes,
            file_count,
            limit_bytes: *self.limit_bytes.lock().unwrap(),
        }
    }

    pub fn clear(&self) -> Result<(), String> {
        if self.dir.exists() {
            for entry in fs::read_dir(&self.dir).map_err(|e| e.to_string())? {
                if let Ok(entry) = entry {
                    let path = entry.path();
                    if path.is_file() {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn enforce_limit(&self) {
        // Serialize eviction with changes to the budget and other cleanup jobs.
        let limit = self.limit_bytes.lock().unwrap();
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;

        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() && entry.path().extension().is_none_or(|ext| ext != "tmp") {
                    let len = meta.len();
                    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                    total = total.saturating_add(len);
                    files.push((path, len, modified));
                }
            }
        }

        if total <= *limit {
            return;
        }

        // Oldest first
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in files {
            if total <= *limit {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

pub fn decode_query_url(uri: &str) -> Option<String> {
    let query = uri.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some(raw) = pair.strip_prefix("url=") {
            return Some(percent_decode(raw));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_survives_restart_and_clear_and_rejects_invalid_values() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let open = || ImageCache::new(root.path().join("images"), Client::new());
        let cache = open();
        assert_eq!(cache.stats().limit_bytes, 200 * MIB);
        for bytes in [500 * MIB, 1024 * MIB, 200 * MIB] {
            cache.set_limit(&config, bytes).unwrap();
            assert!(cache.set_limit(&config, 0).is_err());
            cache.clear().unwrap();
            let reopened = open();
            reopened.load_limit(&config);
            assert_eq!(reopened.stats().limit_bytes, bytes);
        }
        cache.set_limit(&config, 500 * MIB).unwrap();
        assert!(cache
            .set_limit(&config.join(LIMIT_FILE), 200 * MIB)
            .is_err());
        assert_eq!(cache.stats().limit_bytes, 500 * MIB);
        fs::write(config.join(LIMIT_FILE), "broken").unwrap();
        cache.load_limit(&config);
        assert_eq!(cache.stats().limit_bytes, 200 * MIB);
    }

    #[test]
    fn lowering_limit_evicts_oldest_completed_image_immediately() {
        let root = tempfile::tempdir().unwrap();
        let cache = ImageCache::new(root.path().join("images"), Client::new());
        cache.set_limit(root.path(), 500 * MIB).unwrap();
        let old = cache.dir.join("old.jpg");
        let file = fs::File::create(&old).unwrap();
        file.set_len(200 * MIB).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(60))
            .unwrap();
        drop(file);
        fs::write(cache.dir.join("new.jpg"), b"image").unwrap();
        fs::write(cache.dir.join("active.tmp"), b"partial").unwrap();
        let stats = cache.set_limit(root.path(), 200 * MIB).unwrap();
        assert!(!old.exists());
        assert_eq!((stats.file_count, stats.size_bytes), (1, 5));
        assert!(cache.dir.join("active.tmp").exists());
    }

    #[tokio::test]
    async fn concurrent_requests_share_one_download_and_survive_offline() {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/api/v1/media/asset/480",
            listener.local_addr().unwrap()
        );
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = client.read(&mut request).unwrap();
            client.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 12\r\n\r\nRIFF1234WEBP").unwrap();
        });
        let dir = std::env::temp_dir().join(format!("movex-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = Arc::new(ImageCache::new(dir.clone(), Client::new()));
        let (a, b) = tokio::join!(cache.get_or_fetch(&url), cache.get_or_fetch(&url));
        server.join().unwrap();
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(cache.get_or_fetch(&url).await.unwrap().1, "image/webp");
        assert_eq!(cache.stats().file_count, 1);
        cache.clear().unwrap();
        assert_eq!(cache.stats().size_bytes, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_queue_responses_instead_of_caching_as_webp() {
        assert_eq!(
            ImageCache::image_ext(b"{ 'data': 'queue accepted, OK' }"),
            None
        );
        assert_eq!(ImageCache::image_ext(b"RIFF1234WEBPVP8 "), Some("webp"));
        assert_eq!(ImageCache::image_ext(b""), None);
    }
}
