use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde::Serialize;

pub const DEFAULT_CACHE_LIMIT_BYTES: u64 = 200 * 1024 * 1024; // 200 MB

#[derive(Debug, Clone, Serialize)]
pub struct ImageCacheStats {
    pub size_bytes: u64,
    pub file_count: usize,
    pub limit_bytes: u64,
}

pub struct ImageCache {
    dir: PathBuf,
    limit_bytes: u64,
    client: Client,
}

impl ImageCache {
    pub fn new(dir: PathBuf, limit_bytes: u64, client: Client) -> Self {
        let _ = fs::create_dir_all(&dir);
        Self {
            dir,
            limit_bytes,
            client,
        }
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

    fn ext_from_url_or_type(url: &str, content_type: Option<&str>) -> &'static str {
        if let Some(ct) = content_type {
            if ct.contains("webp") {
                return "webp";
            }
            if ct.contains("png") {
                return "png";
            }
            if ct.contains("gif") {
                return "gif";
            }
            if ct.contains("jpeg") || ct.contains("jpg") {
                return "jpg";
            }
        }
        let clean = url.split('?').next().unwrap_or(url).to_lowercase();
        if clean.ends_with(".webp") {
            "webp"
        } else if clean.ends_with(".png") {
            "png"
        } else if clean.ends_with(".gif") {
            "gif"
        } else {
            "jpg"
        }
    }

    fn mime_from_ext(ext: &str) -> &'static str {
        match ext {
            "webp" => "image/webp",
            "png" => "image/png",
            "gif" => "image/gif",
            _ => "image/jpeg",
        }
    }

    fn find_cached(&self, key: &str) -> Option<(PathBuf, &'static str)> {
        for ext in ["webp", "jpg", "png", "gif"] {
            let path = self.dir.join(format!("{key}.{ext}"));
            if path.is_file() {
                return Some((path, Self::mime_from_ext(ext)));
            }
        }
        None
    }

    pub async fn get_or_fetch(self: &Arc<Self>, url: &str) -> Result<(Vec<u8>, &'static str), String> {
        let key = Self::key_for_url(url);

        if let Some((path, mime)) = self.find_cached(&key) {
            if let Ok(bytes) = fs::read(&path) {
                return Ok((bytes, mime));
            }
        }

        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch image: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Image HTTP {}", resp.status()));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let ext = Self::ext_from_url_or_type(url, content_type.as_deref());
        let mime = Self::mime_from_ext(ext);

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Failed to read image bytes: {e}"))?
            .to_vec();

        if !bytes.is_empty() {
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
                let _ = fs::rename(&tmp, &target);
                let cache_clone = Arc::clone(self);
                tokio::task::spawn_blocking(move || {
                    cache_clone.enforce_limit();
                });
            }
        }

        Ok((bytes, mime))
    }

    pub fn stats(&self) -> ImageCacheStats {
        let mut size_bytes: u64 = 0;
        let mut file_count: usize = 0;
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        size_bytes = size_bytes.saturating_add(meta.len());
                        file_count += 1;
                    }
                }
            }
        }
        ImageCacheStats {
            size_bytes,
            file_count,
            limit_bytes: self.limit_bytes,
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

    fn enforce_limit(&self) {
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;

        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let len = meta.len();
                    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                    total = total.saturating_add(len);
                    files.push((path, len, modified));
                }
            }
        }

        if total <= self.limit_bytes {
            return;
        }

        // Oldest first
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in files {
            if total <= self.limit_bytes {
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

#[allow(dead_code)]
fn _check_path(_p: &Path) {}
