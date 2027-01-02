//! One synchronization session per API address. UI reads remain local during downloads.
use crate::catalog_store;
use movex_shared::catalog::{Manifest, ProviderConfig, SCHEMA_VERSION};
use rand::Rng;
use reqwest::{header, Client, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{io::AsyncWriteExt, sync::Mutex as AsyncMutex, task::spawn_blocking};

type Result<T> = std::result::Result<T, String>;
const MAX_DOWNLOAD: u64 = 512 << 20;
const INTERVAL: i64 = 1800;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn address(raw: &str) -> Result<String> {
    let url = Url::parse(raw.trim()).map_err(|_| "invalid")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("invalid".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|_| "storage")?;
    serde_json::to_writer(&file, value).map_err(|_| "storage")?;
    file.as_file().sync_all().map_err(|_| "storage")?;
    file.persist(path).map_err(|_| "storage")?;
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
struct Checks {
    checked_at: Option<i64>,
    revision: Option<u64>,
    dataset_id: Option<String>,
    etag: Option<String>,
    retry_at: i64,
    failures: usize,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Player {
    config: ProviderConfig,
    etag: Option<String>,
}

#[derive(Default, Clone, Serialize)]
pub struct Status {
    pub dataset_id: Option<String>,
    pub revision: Option<u64>,
    pub checked_at: Option<i64>,
    pub applied_at: Option<i64>,
    pub size_bytes: u64,
    #[serde(skip)]
    pub preview_total: Option<u64>,
    pub phase: &'static str,
    pub progress: Option<u8>,
    pub error: Option<String>,
}

struct Session {
    server: String,
    dir: PathBuf,
    client: Client,
    status: Mutex<Status>,
    preview: Mutex<Option<catalog_store::Preview>>,
    sync: AsyncMutex<()>,
    origin_lock: AsyncMutex<()>,
}

impl Session {
    fn new(root: &Path, server: String) -> Result<Self> {
        let dir = root.join(format!("{:x}", Sha256::digest(server.as_bytes())));
        std::fs::create_dir_all(&dir).map_err(|_| "storage")?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "network")?;
        let session = Self {
            dir,
            server,
            client,
            status: Mutex::default(),
            preview: Mutex::default(),
            sync: AsyncMutex::new(()),
            origin_lock: AsyncMutex::new(()),
        };
        let checks = session.checks();
        session.status.lock().unwrap().error = checks.error;
        if session.update_state().is_err() {
            let mut s = session.status.lock().unwrap();
            s.error = Some("storage".into());
            s.phase = "error";
        }
        Ok(session)
    }

    fn checks(&self) -> Checks {
        read(&self.dir.join("checks.json")).unwrap_or_default()
    }

    fn update_state(&self) -> Result<()> {
        let state = catalog_store::state(&self.dir)?;
        let checks = self.checks();
        let size = std::fs::read_dir(&self.dir)
            .map_err(|_| "storage")?
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum();
        let mut status = self.status.lock().unwrap();
        status.revision = state.as_ref().map(|s| s.1);
        status.applied_at = state.as_ref().map(|s| s.2);
        status.dataset_id = state.map(|s| s.0);
        status.checked_at = checks.checked_at;
        status.size_bytes = size;
        status.phase = if status.error.is_some() {
            "error"
        } else {
            "idle"
        };
        status.progress = None;
        Ok(())
    }

    fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn progress(&self, phase: &'static str, percent: Option<u8>) {
        let mut s = self.status.lock().unwrap();
        s.phase = phase;
        s.progress = percent;
        s.error = None;
    }

    async fn get(&self, path: &str, tag: Option<&str>) -> Result<Response> {
        let mut req = self.client.get(format!("{}/api/v1/{path}", self.server));
        if let Some(tag) = tag {
            req = req.header(header::IF_NONE_MATCH, tag);
        }
        let response = req.send().await.map_err(|_| "network")?;
        match response.status().as_u16() {
            200 | 304 => Ok(response),
            409 | 410 => Err("expired".into()),
            503 => Err("not_ready".into()),
            _ => Err("network".into()),
        }
    }

    fn origin(&self) -> Option<String> {
        let cached: Player = read(&self.dir.join("player.json"))?;
        let origin = cached.config.origins.kodik_player;
        valid_origin(&origin).then_some(origin)
    }

    async fn refresh_origin(&self) -> Result<()> {
        let Ok(_lock) = self.origin_lock.try_lock() else {
            drop(self.origin_lock.lock().await);
            return Ok(());
        };
        let path = self.dir.join("player.json");
        let prior = read::<Player>(&path);
        let tag = prior.as_ref().and_then(|p| p.etag.as_deref());
        let res = self.get("providers/config", tag).await?;
        if res.status() == StatusCode::NOT_MODIFIED && tag.is_some() {
            return Ok(());
        }
        let etag = etag(&res);
        let config: ProviderConfig = small_json(res).await?;
        if !valid_origin(&config.origins.kodik_player) {
            return Err("invalid".into());
        }
        write(&path, &Player { config, etag })
    }
}

fn valid_origin(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.origin().ascii_serialization() == s
            && u.domain().is_some_and(|host| {
                host.contains('.')
                    && !matches!(
                        host.rsplit('.').next(),
                        Some("local" | "localhost" | "internal")
                    )
            })
    })
}

fn etag(response: &Response) -> Option<String> {
    response
        .headers()
        .get(header::ETAG)?
        .to_str()
        .ok()
        .map(str::to_owned)
}

async fn small_json<T: DeserializeOwned>(mut res: Response) -> Result<T> {
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "network")? {
        if bytes.len() + chunk.len() > 64 * 1024 {
            return Err("invalid".into());
        }
        bytes.extend(chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid".into())
}

impl Session {
    async fn download(
        &self,
        mut response: Response,
        size: u64,
        digest: &str,
        preview: Option<&Manifest>,
    ) -> Result<tempfile::NamedTempFile> {
        if response.status() != StatusCode::OK
            || size == 0
            || size > MAX_DOWNLOAD
            || response.content_length().is_some_and(|n| n != size)
            || digest.len() != 64
        {
            return Err("invalid".into());
        }
        let temp = tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| "storage")?;
        let mut file = tokio::io::BufWriter::new(tokio::fs::File::from_std(
            temp.reopen().map_err(|_| "storage")?,
        ));
        let mut hash = Sha256::new();
        let mut written = 0u64;
        let mut threshold = 128u64 << 10;
        self.progress("downloading", Some(0));
        while let Some(chunk) = response.chunk().await.map_err(|_| "network")? {
            written += chunk.len() as u64;
            if written > size {
                return Err("invalid".into());
            }
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(|_| "storage")?;
            // The server emits newest titles first. Retry with a larger prefix for long releases.
            if let Some(target) = preview
                .filter(|_| threshold <= 8 << 20 && (written >= threshold || written == size))
            {
                threshold *= 4;
                file.flush().await.map_err(|_| "storage")?;
                if let Ok(input) = temp.reopen() {
                    let manifest = target.clone();
                    if let Ok(Some(page)) =
                        spawn_blocking(move || catalog_store::Preview::load(input, &manifest)).await
                    {
                        let total = page.total;
                        *self.preview.lock().unwrap() = Some(page);
                        self.status.lock().unwrap().preview_total = Some(total);
                        threshold = u64::MAX;
                    }
                }
            }
            self.progress("downloading", Some((written * 100 / size) as u8));
        }
        file.flush().await.map_err(|_| "storage")?;
        if written != size || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(digest) {
            return Err("invalid".into());
        }
        Ok(temp)
    }

    async fn transfer(self: &Arc<Self>, checks: &mut Checks, restore: bool) -> Result<()> {
        let local = self.status();
        let mut full = restore;
        for attempt in 0..2 {
            let tag = if !full
                && local.dataset_id == checks.dataset_id
                && local.revision == checks.revision
                && local.revision.is_some()
            {
                checks.etag.as_deref()
            } else {
                None
            };
            let response = self.get("catalog/manifest", tag).await?;
            if response.status() == StatusCode::NOT_MODIFIED {
                return if tag.is_some() {
                    Ok(())
                } else {
                    Err("invalid".into())
                };
            }
            let new_tag = etag(&response);
            let manifest: Manifest = small_json(response).await?;
            if manifest.schema_version != SCHEMA_VERSION {
                return Err("upgrade".into());
            }
            let dataset = &manifest.dataset_id;
            if dataset.is_empty()
                || dataset.len() > 128
                || !dataset
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                || manifest.min_from > manifest.revision
                || manifest.revision == 0
            {
                return Err("invalid".into());
            }
            let revision = manifest.revision;
            let from = local.revision.filter(|r| {
                !full && local.dataset_id.as_ref() == Some(dataset) && *r >= manifest.min_from
            });
            if from.is_some_and(|r| r > revision) {
                return Err("invalid".into());
            }
            if from != Some(revision) {
                let path = match from {
                    Some(base) => {
                        format!("catalog/changes?dataset_id={dataset}&from={base}&to={revision}")
                    }
                    None => format!("catalog/snapshots/{dataset}/{revision}"),
                };
                let package = match self.get(&path, None).await {
                    Err(e) if e == "expired" && attempt == 0 => {
                        full = true;
                        continue;
                    }
                    other => other?,
                };
                let (size, digest) = if from.is_some() {
                    let hash = package
                        .headers()
                        .get("X-Content-SHA256")
                        .and_then(|v| v.to_str().ok())
                        .ok_or("invalid")?;
                    (package.content_length().ok_or("invalid")?, hash.to_owned())
                } else {
                    (manifest.snapshot_bytes, manifest.snapshot_sha256.clone())
                };
                let file = self
                    .download(
                        package,
                        size,
                        &digest,
                        local.revision.is_none().then_some(&manifest),
                    )
                    .await?;
                self.progress("importing", Some(0));
                let session = self.clone();
                let target = manifest.clone();
                spawn_blocking(move || {
                    catalog_store::apply(&session.dir, file.path(), &target, from, |n| {
                        session.progress("importing", Some(n))
                    })
                })
                .await
                .map_err(|_| "storage")??;
            }
            checks.etag = new_tag;
            checks.dataset_id = Some(manifest.dataset_id);
            checks.revision = Some(revision);
            return Ok(());
        }
        Err("invalid".into())
    }

    async fn sync(self: &Arc<Self>, mode: &str) -> Result<Status> {
        let Ok(_lock) = self.sync.try_lock() else {
            drop(self.sync.lock().await);
            return Ok(self.status());
        };
        let mut checks = self.checks();
        let current = self.status();
        if mode == "auto"
            && (checks.retry_at > now()
                || (checks.error.is_none()
                    && current.revision.is_some()
                    && current.dataset_id == checks.dataset_id
                    && current.revision == checks.revision
                    && checks
                        .checked_at
                        .is_some_and(|t| (0..INTERVAL).contains(&(now() - t)))))
        {
            return Ok(current);
        }
        self.progress("checking", None);
        // Missing Kodik credentials must not prevent use of an AniLibria-only catalog.
        let (result, _) = tokio::join!(
            self.transfer(&mut checks, mode == "restore"),
            self.refresh_origin()
        );
        self.preview.lock().unwrap().take();
        self.status.lock().unwrap().preview_total = None;
        if let Err(e) = result {
            checks.error = Some(match e.as_str() {
                "network" | "not_ready" | "storage" | "upgrade" => e,
                _ => "invalid".into(),
            });
            let delay = [60, 300, 900, 1800][checks.failures.min(3)];
            checks.retry_at = now() + delay + rand::thread_rng().gen_range(0..=delay / 10);
            checks.failures = checks.failures.saturating_add(1);
        } else {
            checks.checked_at = Some(now());
            checks.error = None;
            checks.retry_at = 0;
            checks.failures = 0;
        }
        if write(&self.dir.join("checks.json"), &checks).is_err() {
            checks.error = Some("storage".into());
        }
        self.status.lock().unwrap().error = checks.error;
        let copy = self.clone();
        if !matches!(
            spawn_blocking(move || copy.update_state()).await,
            Ok(Ok(()))
        ) {
            let mut s = self.status.lock().unwrap();
            s.phase = "error";
            s.error = Some("storage".into());
            s.progress = None;
        }
        Ok(self.status())
    }
}

async fn session(root_dir: PathBuf, server_url: String) -> Result<Arc<Session>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, Arc<Session>>>> = OnceLock::new();
    let server = address(&server_url)?;
    let dir = root_dir.join("catalog");
    spawn_blocking(move || {
        let mut sessions = SESSIONS.get_or_init(Default::default).lock().unwrap();
        if let Some(session) = sessions.get(&server) {
            return Ok(session.clone());
        }
        let created = Arc::new(Session::new(&dir, server.clone())?);
        sessions.insert(server, created.clone());
        Ok(created)
    })
    .await
    .map_err(|_| "storage")?
}

pub async fn catalog_sync(root_dir: PathBuf, server_url: String, mode: String) -> Result<Status> {
    if !matches!(mode.as_str(), "auto" | "refresh" | "restore") {
        return Err("invalid".into());
    }
    session(root_dir, server_url).await?.sync(&mode).await
}

pub async fn catalog_status(root_dir: PathBuf, server_url: String) -> Result<Status> {
    Ok(session(root_dir, server_url).await?.status())
}

pub async fn catalog_origin(
    root_dir: PathBuf,
    server_url: String,
    refresh: bool,
) -> Result<Option<String>> {
    let s = session(root_dir, server_url).await?;
    if refresh {
        let _ = s.refresh_origin().await;
    }
    Ok(s.origin())
}

pub async fn catalog_page(root_dir: PathBuf, server_url: String, request: Value) -> Result<Value> {
    let s = session(root_dir, server_url).await?;
    spawn_blocking(move || {
        if let Some(page) = s.preview.lock().unwrap().as_ref() {
            return page.page(&s.server, request);
        }
        catalog_store::page(&s.dir, &s.server, request)
    })
    .await
    .map_err(|_| "storage")?
}

pub async fn catalog_title(root_dir: PathBuf, server_url: String, id: String) -> Result<Value> {
    let s = session(root_dir, server_url).await?;
    spawn_blocking(move || {
        if let Some(page) = s.preview.lock().unwrap().as_ref() {
            return page.title(&id);
        }
        catalog_store::title(&s.dir, &id)
    })
    .await
    .map_err(|_| "storage")?
}

pub async fn catalog_resolve(
    root_dir: PathBuf,
    server_url: String,
    ids: Vec<String>,
) -> Result<Value> {
    let s = session(root_dir, server_url).await?;
    spawn_blocking(move || catalog_store::resolve(&s.dir, &s.server, ids))
        .await
        .map_err(|_| "storage")?
}

#[cfg(test)]
mod tests;
