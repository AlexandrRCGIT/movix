use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use librqbit::api::Api;
use librqbit::http_api::HttpApi;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session};
use librqbit_dualstack_sockets::TcpListener;
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
pub struct TorrentFileDto {
    pub file_idx: usize,
    pub name: String,
    pub length: u64,
    pub stream_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TorrentSessionDto {
    pub torrent_id: usize,
    pub name: String,
    pub files: Vec<TorrentFileDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TorrentCacheStats {
    pub size_bytes: u64,
    pub file_count: usize,
}

struct RunningEngine {
    session: Arc<Session>,
    http_port: u16,
}

pub struct TorrentManager {
    cache_dir: PathBuf,
    engine: Mutex<Option<RunningEngine>>,
}

const EXTRA_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.dler.org:6969/announce",
    "http://bt.t-ru.org/ann?magnet",
    "http://bt3.t-ru.org/ann?magnet",
    "http://bt4.t-ru.org/ann?magnet",
    "http://retracker.local/announce",
];

fn extract_btih(magnet: &str) -> Option<String> {
    let idx = magnet.to_lowercase().find("urn:btih:")?;
    let rest = &magnet[idx + 9..];
    let hash: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    if hash.len() == 40 || hash.len() == 32 {
        Some(hash.to_uppercase())
    } else {
        None
    }
}

fn enrich_magnet_with_trackers(magnet: &str) -> String {
    let mut out = magnet.to_string();
    for tr in EXTRA_TRACKERS {
        if !out.contains(tr) {
            out.push_str("&tr=");
            for b in tr.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        out.push(b as char);
                    }
                    _ => out.push_str(&format!("%{b:02X}")),
                }
            }
        }
    }
    out
}

fn is_valid_torrent_bytes(bytes: &[u8]) -> bool {
    bytes.len() > 20 && bytes[0] == b'd'
}

impl TorrentManager {
    pub fn new(cache_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        Self {
            cache_dir,
            engine: Mutex::new(None),
        }
    }

    async fn ensure_engine(&self) -> Result<(Arc<Session>, u16), String> {
        let mut guard = self.engine.lock().await;
        if let Some(eng) = guard.as_ref() {
            return Ok((Arc::clone(&eng.session), eng.http_port));
        }

        fs::create_dir_all(&self.cache_dir).map_err(|e| e.to_string())?;
        let session = Session::new(self.cache_dir.clone())
            .await
            .map_err(|e| format!("Failed to start torrent session: {e}"))?;

        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let listener = TcpListener::bind_tcp(bind_addr, Default::default())
            .map_err(|e| format!("Failed to bind local stream server: {e}"))?;
        let port = listener.bind_addr().port();

        let api = Api::new(Arc::clone(&session), None, None);
        let http_api = HttpApi::new(api, None);
        tokio::spawn(async move {
            let _ = http_api.make_http_api_and_run(listener, None).await;
        });

        let session_ret = Arc::clone(&session);
        *guard = Some(RunningEngine {
            session,
            http_port: port,
        });
        Ok((session_ret, port))
    }

    pub async fn open_torrent(
        &self,
        http: &reqwest::Client,
        url: &str,
        fallback_magnet: Option<&str>,
    ) -> Result<TorrentSessionDto, String> {
        let (session, port) = self.ensure_engine().await?;

        let opts = AddTorrentOptions {
            overwrite: true,
            list_only: false,
            ..Default::default()
        };

        let add_torrent = if url.starts_with("http://") || url.starts_with("https://") {
            match http
                .get(url)
                .header("User-Agent", "Mozilla/5.0")
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                    Ok(bytes) if is_valid_torrent_bytes(&bytes) => AddTorrent::from_bytes(bytes),
                    _ => {
                        if let Some(m) = fallback_magnet {
                            AddTorrent::from_url(enrich_magnet_with_trackers(m))
                        } else {
                            return Err("Downloaded .torrent file is invalid".into());
                        }
                    }
                },
                _ => {
                    if let Some(m) = fallback_magnet {
                        AddTorrent::from_url(enrich_magnet_with_trackers(m))
                    } else {
                        return Err(format!("Failed to download .torrent file from {url}"));
                    }
                }
            }
        } else {
            // Fast path: try fetching cached .torrent file by infohash before waiting on DHT/peers
            let mut cached_bytes = None;
            if let Some(hash) = extract_btih(url) {
                if let Ok(client) = reqwest::Client::builder()
                    .user_agent("Mozilla/5.0")
                    .timeout(std::time::Duration::from_secs(5))
                    .build()
                {
                    let cache_url = format!("https://itorrents.net/torrent/{hash}.torrent");
                    if let Ok(resp) = client.get(&cache_url).send().await {
                        if resp.status().is_success() {
                            if let Ok(bytes) = resp.bytes().await {
                                if is_valid_torrent_bytes(&bytes) {
                                    cached_bytes = Some(bytes);
                                }
                            }
                        }
                    }
                }
            }

            if let Some(bytes) = cached_bytes {
                AddTorrent::from_bytes(bytes)
            } else {
                AddTorrent::from_url(enrich_magnet_with_trackers(url))
            }
        };

        let resp = session
            .add_torrent(add_torrent, Some(opts))
            .await
            .map_err(|e| format!("Failed to add torrent: {e}"))?;

        let (torrent_id, handle) = match resp {
            AddTorrentResponse::Added(id, h) => (id, h),
            AddTorrentResponse::AlreadyManaged(id, h) => (id, h),
            AddTorrentResponse::ListOnly(_) => {
                return Err("Torrent opened in list-only mode".into());
            }
        };

        tokio::time::timeout(
            std::time::Duration::from_secs(45),
            handle.wait_until_initialized(),
        )
        .await
        .map_err(|_| {
            "Таймаут загрузки метаданных торрента (45с). Попробуй другую раздачу.".to_string()
        })?
        .map_err(|e| format!("Failed to fetch torrent metadata: {e}"))?;

        let torrent_name = handle
            .name()
            .unwrap_or_else(|| format!("Torrent #{torrent_id}"));

        let mut files: Vec<TorrentFileDto> = Vec::new();
        handle
            .with_metadata(|meta| {
                for (idx, info) in meta.info.iter_file_details().enumerate() {
                    let filename = info.filename.to_string();
                    if is_video_file(&filename) {
                        files.push(TorrentFileDto {
                            file_idx: idx,
                            name: filename,
                            length: info.len,
                            stream_url: format!(
                                "http://127.0.0.1:{port}/torrents/{torrent_id}/stream/{idx}"
                            ),
                        });
                    }
                }
            })
            .map_err(|e| format!("Failed to read torrent metadata: {e}"))?;

        files.sort_by(|a, b| a.name.cmp(&b.name));

        Ok(TorrentSessionDto {
            torrent_id,
            name: torrent_name,
            files,
        })
    }

    pub fn cache_stats(&self) -> TorrentCacheStats {
        let (size_bytes, file_count) = dir_size(&self.cache_dir);
        TorrentCacheStats {
            size_bytes,
            file_count,
        }
    }

    pub async fn clear_cache(&self) -> Result<(), String> {
        {
            let mut guard = self.engine.lock().await;
            if let Some(eng) = guard.take() {
                eng.session.stop().await;
            }
        }
        if self.cache_dir.exists() {
            let _ = fs::remove_dir_all(&self.cache_dir);
        }
        let _ = fs::create_dir_all(&self.cache_dir);
        Ok(())
    }
}

fn is_video_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        ".mkv", ".mp4", ".avi", ".webm", ".mov", ".m4v", ".ts", ".wmv",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn dir_size(path: &PathBuf) -> (u64, usize) {
    let mut size: u64 = 0;
    let mut count: usize = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let (s, c) = dir_size(&p);
                size = size.saturating_add(s);
                count += c;
            } else if let Ok(meta) = p.metadata() {
                size = size.saturating_add(meta.len());
                count += 1;
            }
        }
    }
    (size, count)
}
