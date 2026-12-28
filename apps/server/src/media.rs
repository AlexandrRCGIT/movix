//! Catalog-only image ingestion. Public routes can read or requeue a known variant.
mod source;
mod store;

use anyhow::Result;
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use store::{Job, Store};
use tokio::{sync::oneshot, task::spawn_blocking, time::sleep};

static REGISTRY: OnceLock<Registry> = OnceLock::new();

#[derive(Clone, Copy)]
pub enum Artwork {
    Poster { eager: bool },
    Background { eager: bool },
    Still,
}

struct Registration {
    url: String,
    id: String,
    widths: &'static [u32],
    eager: bool,
}

impl Registration {
    fn new(url: String, widths: &'static [u32], eager: bool) -> Self {
        let id = format!("{:x}", Sha256::digest(url.as_bytes()));
        Self {
            url,
            id,
            widths,
            eager,
        }
    }
}

enum Command {
    Register(Registration),
    Flush(oneshot::Sender<Result<()>>),
}

struct Registry {
    cache: Arc<Cache>,
    tx: SyncSender<Command>,
}

impl Registry {
    fn start(cache: Arc<Cache>) -> Result<Self> {
        // A bounded queue applies backpressure to the collector without dropping references.
        let (tx, rx) = mpsc::sync_channel(8192);
        let writer = cache.clone();
        std::thread::Builder::new()
            .name("image-registration".into())
            .spawn(move || writer.ingest(rx))?;
        Ok(Self { cache, tx })
    }

    async fn flush(&self) -> Result<()> {
        let (ack, wait) = oneshot::channel();
        let tx = self.tx.clone();
        spawn_blocking(move || {
            tx.send(Command::Flush(ack))
                .map_err(|_| anyhow::anyhow!("image writer stopped"))
        })
        .await??;
        wait.await?
    }

    fn register(&self, url: &str, kind: Artwork) -> Option<String> {
        let (widths, eager): (&'static [u32], bool) = match kind {
            Artwork::Poster { eager } => (&[240, 480, 800], eager),
            Artwork::Background { eager } => (&[1920], eager),
            Artwork::Still => (&[480], false),
        };
        let mut url = Url::parse(url).ok()?;
        url.set_fragment(None);
        if !source::allowed(&url, &self.cache.hosts) {
            self.cache.failures.fetch_add(1, Relaxed);
            return None;
        }
        let item = Registration::new(url.into(), widths, eager);
        let id = item.id.clone();
        self.tx.send(Command::Register(item)).ok()?;
        Some(id)
    }
}

struct Cache {
    store: Mutex<Store>,
    hosts: String,
    hits: AtomicU64,
    misses: AtomicU64,
    failures: AtomicU64,
}

impl Cache {
    fn new(store: Store, hosts: String) -> Self {
        Self {
            store: Mutex::new(store),
            hosts,
            hits: AtomicU64::default(),
            misses: AtomicU64::default(),
            failures: AtomicU64::default(),
        }
    }

    fn ingest(&self, rx: Receiver<Command>) {
        let mut failure = None;
        let mut batch = Vec::with_capacity(512);
        while let Ok(first) = rx.recv() {
            let mut barrier = None;
            for command in std::iter::once(first).chain(rx.try_iter()).take(512) {
                match command {
                    Command::Register(item) => batch.push(item),
                    Command::Flush(ack) => {
                        barrier = Some(ack);
                        break;
                    }
                }
            }
            if !batch.is_empty() {
                let result = self
                    .store
                    .lock()
                    .expect("image store unavailable")
                    .enqueue(&batch);
                if let Err(error) = result {
                    self.failures.fetch_add(batch.len() as u64, Relaxed);
                    tracing::warn!(%error, "image registration failed");
                    failure = Some(error);
                }
                batch.clear();
            }
            if let Some(ack) = barrier {
                let _ = ack.send(failure.take().map_or(Ok(()), Err));
            }
        }
    }

    async fn database<T: Send + 'static>(
        self: &Arc<Self>,
        op: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let cache = self.clone();
        spawn_blocking(move || {
            let mut store = cache
                .store
                .lock()
                .map_err(|_| anyhow::anyhow!("image store unavailable"))?;
            op(&mut store)
        })
        .await?
    }

    async fn process(self: &Arc<Self>, client: &reqwest::Client, job: Job) -> Result<()> {
        let data = source::download(client, &self.hosts, &job.url).await?;
        let (hash, variants) = spawn_blocking(move || -> Result<_> {
            let hash = format!("{:x}", Sha256::digest(&data));
            let original = source::decode(&data)?;
            let mut variants = Vec::new();
            for width in job.widths {
                variants.push((width, source::webp(&original, width)?));
            }
            Ok((hash, variants))
        })
        .await??;
        self.database(move |db| db.save(&job.id, &hash, variants))
            .await
    }

    async fn fetch_job(self: &Arc<Self>, client: &reqwest::Client, job: Job) -> String {
        let id = job.id.clone();
        if self.process(client, job).await.is_err() {
            // reqwest errors may contain signed URLs. Log only the opaque ID.
            self.failures.fetch_add(1, Relaxed);
            tracing::debug!(%id, "image fetch or conversion failed");
            let failed = id.clone();
            if let Err(error) = self.database(move |db| db.postpone(&failed)).await {
                tracing::warn!(%error, "image retry scheduling failed");
                sleep(Duration::from_secs(5)).await;
            }
        }
        id
    }

    async fn run(self: Arc<Self>, client: reqwest::Client) {
        use futures_util::{stream::FuturesUnordered, StreamExt};
        const MAX_ACTIVE: usize = 6;
        let mut pending = FuturesUnordered::new();
        let mut active = Vec::new();
        loop {
            while active.len() < MAX_ACTIVE {
                let excluded = active.clone();
                match self.database(move |db| db.next_excluding(&excluded)).await {
                    Ok(Some(job)) => {
                        active.push(job.id.clone());
                        pending.push(self.fetch_job(&client, job));
                    }
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!(%error, "image queue unavailable");
                        break;
                    }
                }
            }
            tokio::select! {
                Some(id) = pending.next(), if !active.is_empty() => active.retain(|v| v != &id),
                _ = sleep(Duration::from_millis(300)), if active.len() < MAX_ACTIVE => {}
            }
        }
    }

    async fn metrics(self: Arc<Self>) {
        loop {
            sleep(Duration::from_secs(60)).await;
            let hits = self.hits.load(Relaxed);
            let misses = self.misses.load(Relaxed);
            if let Ok(bytes) = self.database(|db| db.bytes()).await {
                tracing::info!(
                    hits,
                    misses,
                    bytes,
                    hit_ratio = hits as f64 / (hits + misses).max(1) as f64,
                    failures = self.failures.load(Relaxed),
                    "image cache"
                );
            }
        }
    }
}

pub fn register(url: &str, kind: Artwork) -> Option<String> {
    REGISTRY.get()?.register(url, kind)
}

/// Await durable registration before the collector publishes a new revision.
pub async fn flush() -> Result<()> {
    if let Some(registry) = REGISTRY.get() {
        registry.flush().await?;
    }
    Ok(())
}

pub async fn router() -> Result<Router> {
    let dir = PathBuf::from(std::env::var("MOVEX_CATALOG_DIR").unwrap_or_else(|_| ".movex".into()))
        .join("media");
    tokio::fs::create_dir_all(&dir).await?;
    let budget = std::env::var("MOVEX_IMAGE_CACHE_BYTES")
        .unwrap_or_else(|_| (50_i64 << 30).to_string())
        .parse()?;
    let hosts = std::env::var("MOVEX_IMAGE_HOSTS").unwrap_or_else(|_| source::HOSTS.to_owned());
    let store = spawn_blocking(move || Store::open(&dir.join("images.sqlite"), budget)).await??;
    let cache = Arc::new(Cache::new(store, hosts));
    let client = source::client()?;
    REGISTRY
        .set(Registry::start(cache.clone())?)
        .map_err(|_| anyhow::anyhow!("image cache already running"))?;
    tokio::spawn(cache.clone().run(client));
    tokio::spawn(cache.clone().metrics());
    Ok(routes(cache))
}

fn routes(cache: Arc<Cache>) -> Router {
    Router::new()
        .route("/api/v1/media/{id}/{size}", get(resolve))
        .route("/media/{hash}/{file}", get(serve))
        .with_state(cache)
}

fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn miss(cache: &Cache) -> Response {
    cache.misses.fetch_add(1, Relaxed);
    (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

async fn resolve(
    State(cache): State<Arc<Cache>>,
    Path((id, width)): Path<(String, u32)>,
) -> Response {
    if !valid_key(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match cache.database(move |db| db.resolve(&id, width)).await {
        Ok(Some(hash)) => (
            [(header::CACHE_CONTROL, "no-store")],
            Redirect::temporary(&format!("/media/{hash}/{width}.webp")),
        )
            .into_response(),
        Ok(None) => miss(&cache),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn serve(
    State(cache): State<Arc<Cache>>,
    Path((hash, file)): Path<(String, String)>,
) -> Response {
    let Some(width) = file
        .strip_suffix(".webp")
        .and_then(|s| s.parse::<u32>().ok())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !valid_key(&hash) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match cache.database(move |db| db.read(&hash, width)).await {
        Ok(Some(data)) => {
            cache.hits.fetch_add(1, Relaxed);
            (
                [
                    (header::CONTENT_TYPE, "image/webp"),
                    (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                data,
            )
                .into_response()
        }
        Ok(None) => miss(&cache),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use tower::ServiceExt;

    async fn get(app: &Router, path: &str) -> Response {
        app.clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn routes_expose_only_registered_variants_and_immutable_webp() -> Result<()> {
        let cache = Arc::new(Cache::new(
            Store::open(std::path::Path::new(":memory:"), 1024)?,
            source::HOSTS.into(),
        ));
        let app = routes(cache.clone());
        let registry = Registry::start(cache.clone())?;
        assert!(registry
            .register("https://127.0.0.1/image", Artwork::Poster { eager: false })
            .is_none());
        assert!(registry
            .register("https://evil.org/image", Artwork::Poster { eager: false })
            .is_none());
        let id = registry
            .register("https://aniliberty.top/image", Artwork::Still)
            .unwrap();
        assert_eq!(
            Some(id.clone()),
            registry.register("https://aniliberty.top/image#x", Artwork::Still)
        );
        registry.flush().await?;
        assert!(cache.store.lock().unwrap().next()?.is_none());
        let path = format!("/api/v1/media/{id}/480");
        let pending = get(&app, &path).await;
        assert_eq!(pending.status(), StatusCode::NOT_FOUND);
        assert_eq!(pending.headers()[header::CACHE_CONTROL], "no-store");
        let hash = format!("{:x}", Sha256::digest(b"source"));
        let webp = source::webp(&image::DynamicImage::new_rgb8(5, 2), 480)?;
        cache
            .store
            .lock()
            .unwrap()
            .save(&id, &hash, vec![(480, webp.clone())])?;
        let ready = get(&app, &path).await;
        assert_eq!(ready.status(), StatusCode::TEMPORARY_REDIRECT);
        let location = ready.headers()[header::LOCATION].to_str()?;
        assert_eq!(location, format!("/media/{hash}/480.webp"));
        let response = get(&app, location).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/webp");
        assert!(response.headers()[header::CACHE_CONTROL]
            .to_str()?
            .contains("immutable"));
        assert_eq!(to_bytes(response.into_body(), 1024).await?, webp);
        for unknown in [
            format!("/api/v1/media/{id}/1920"),
            format!("/media/{hash}/480.png"),
            format!("/media/{hash}/800.webp"),
            "/api/v1/media/https%3A%2F%2Fexample.org/240".to_owned(),
        ] {
            assert_eq!(get(&app, &unknown).await.status(), StatusCode::NOT_FOUND);
        }
        assert!(cache.store.lock().unwrap().next()?.is_none());
        assert_eq!(cache.hits.load(Relaxed), 1);
        assert_eq!(cache.misses.load(Relaxed), 3);
        Ok(())
    }
}
