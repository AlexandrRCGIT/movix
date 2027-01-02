//! Native catalog views backed by the existing SQLite catalog and account services.
//! Network and storage work runs on a separate Tokio executor.
use crate::{AnimeView, Page};
use gpui::{
    div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, AnyElement,
    ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, ObjectFit, RenderImage,
    Window,
};
use movex_desktop_core::{
    accounts::{self, Action},
    catalog_sync as service,
    image_cache::{ImageCache, ImageCacheStats, DEFAULT_CACHE_LIMIT_BYTES},
    providers::{anilibria::AniLibriaProvider, kodik, AnimeProvider},
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{Arc, OnceLock},
};

const SIZE: usize = 24;
const BG: u32 = 0x111113;
const PANEL: u32 = 0x28282d;
const MUTED: u32 = 0xa7a7b0;
const BLUE: u32 = 0x70b7ff;
const MIB: u64 = 1024 * 1024;
const CACHE_LIMITS: [u64; 3] = [200 * MIB, 500 * MIB, 1024 * MIB];
const WATCH_STATUSES: [(&str, &str); 6] = [
    ("", "Без статуса"),
    ("planned", "В планах"),
    ("watching", "Смотрю"),
    ("completed", "Просмотрено"),
    ("on_hold", "Отложено"),
    ("dropped", "Брошено"),
];

fn prefs_path(root: &std::path::Path) -> PathBuf {
    root.join("gpui-preferences.json")
}
fn read_prefs(root: &std::path::Path) -> Value {
    use std::io::Read;
    std::fs::File::open(prefs_path(root))
        .ok()
        .and_then(|f| {
            let mut buf = Vec::new();
            f.take(8193).read_to_end(&mut buf).ok()?;
            if buf.len() > 8192 {
                return None;
            }
            serde_json::from_slice(&buf).ok()
        })
        .unwrap_or(Value::Null)
}
fn write_prefs(root: &std::path::Path, value: &Value) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|_| "Не удалось сохранить настройки".to_owned())?;
    let target = prefs_path(root);
    let tmp = root.join("gpui-preferences.json.tmp");
    let bytes =
        serde_json::to_vec(value).map_err(|_| "Не удалось сохранить настройки".to_owned())?;
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(&tmp, &target))
        .map_err(|_| "Не удалось сохранить настройки".to_owned())
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Tokio runtime")
    })
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn n(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .unwrap_or_default()
}
fn name(v: &Value) -> String {
    ["title_ru", "title_en", "title_orig"]
        .iter()
        .filter_map(|k| v[*k].as_str())
        .find(|s| !s.trim().is_empty())
        .unwrap_or("Без названия")
        .to_owned()
}
fn compact(v: &Value) -> Value {
    let mut out = json!({});
    for key in [
        "id",
        "provider",
        "title_ru",
        "title_en",
        "year",
        "season",
        "status",
        "episodes_count",
        "genres",
    ] {
        out[key] = v[key].clone();
    }
    out
}
fn action(
    id: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    cx: &Context<AnimeView>,
    f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
) -> AnyElement {
    div()
        .id(Into::<String>::into(id))
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(if selected { 0x34495c } else { PANEL }))
        .text_color(rgb(if selected { BLUE } else { 0xf6f6f8 }))
        .hover(|style| style.bg(rgb(0x3d3d42)))
        .cursor_pointer()
        .child(Into::<String>::into(label))
        .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| f(a, w, cx)))
        .into_any_element()
}
fn header(text: impl Into<String>) -> Div {
    div().text_size(px(26.)).child(Into::<String>::into(text))
}
fn note(text: impl Into<String>) -> Div {
    div()
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .child(Into::<String>::into(text))
}
fn valid_path(path: &str) -> bool {
    let raw = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    ["/serial/", "/seria/", "/video/"].iter().any(|prefix| {
        raw.strip_prefix(prefix)
            .is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
    }) && !path.chars().any(|c| c <= ' ' || c == '\\')
        && !raw.split('/').any(|p| matches!(p, "." | ".."))
        && !["%2f", "%5c", "%2e", "%25"].iter().any(|v| raw.contains(v))
}
#[derive(Clone)]
struct Episode {
    provider: String,
    release: String,
    label: String,
    id: String,
    season: String,
    path: Option<String>,
    title: String,
    name: String,
    voice: String,
    preview: String,
    duration: f64,
}
fn episodes(details: &Value, server: &str) -> Vec<Episode> {
    let mut result = Vec::new();
    for src in list(&details["sources"])
        .iter()
        .filter(|s| s["available"] == true)
    {
        let p = s(&src["provider"]);
        if !matches!(p, "kodik" | "anilibria") {
            continue;
        }
        let release = n(&src["material_id"]);
        let voice = if p == "kodik" {
            s(&src["translation"]["title"])
        } else {
            s(&src["title_ru"])
        };
        for season in list(&src["seasons"])
            .iter()
            .filter(|s| s["available"] == true)
        {
            for ep in list(&season["episodes"])
                .iter()
                .filter(|e| e["available"] == true)
            {
                let path = if p == "kodik" {
                    let path = s(&ep["player"]["path"]);
                    if ep["player"]["origin_key"] != "kodik_player" || !valid_path(path) {
                        continue;
                    }
                    Some(path.to_owned())
                } else {
                    None
                };
                let label = n(&ep["label"]);
                let sl = n(&season["label"]);
                result.push(Episode {
                    provider: p.into(),
                    release: release.clone(),
                    label: label.clone(),
                    id: n(&ep["id"]),
                    season: sl.clone(),
                    path,
                    title: format!("{p} · {voice} · {sl}/{label} {}", s(&ep["title"])),
                    name: s(&ep["title"]).into(),
                    voice: voice.to_owned(),
                    preview: ep["preview"]
                        .as_str()
                        .or_else(|| ep["screenshots"][0].as_str())
                        .filter(|id| {
                            !id.is_empty()
                                && id
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                        })
                        .map(|id| format!("{server}/api/v1/media/{id}/480"))
                        .unwrap_or_default(),
                    duration: ep["duration"].as_f64().unwrap_or_default(),
                });
            }
        }
        let film = s(&src["player"]["path"]);
        if p == "kodik"
            && list(&src["seasons"]).is_empty()
            && src["player"]["origin_key"] == "kodik_player"
            && film.starts_with("/video/")
            && valid_path(film)
        {
            result.push(Episode {
                provider: p.into(),
                release: release.clone(),
                label: "1".into(),
                id: release.clone(),
                season: "1".into(),
                path: Some(film.into()),
                title: format!("{p} · {voice} · Фильм"),
                name: String::new(),
                voice: voice.to_owned(),
                preview: String::new(),
                duration: 0.,
            });
        }
    }
    result.sort_by_key(|e| {
        (
            e.provider.clone(),
            e.release.clone(),
            e.season.parse::<u32>().unwrap_or(u32::MAX),
            e.label.parse::<u32>().unwrap_or(u32::MAX),
        )
    });
    result
}
async fn resolve(
    root: PathBuf,
    server: String,
    ep: Episode,
) -> Result<Vec<(String, String)>, String> {
    let results = if let Some(path) = ep.path {
        let origin = service::catalog_origin(root, server, false)
            .await?
            .ok_or("Источник недоступен")?;
        let url = reqwest::Url::parse(&origin).map_err(|_| "Неверный источник")?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !valid_path(&path)
        {
            return Err("Неверный источник".into());
        }
        kodik::extract_m3u8_sources(&reqwest::Client::new(), &format!("{origin}{path}")).await?
    } else {
        AniLibriaProvider::new()
            .get_stream_sources(&ep.release, ep.label.parse().unwrap_or(1), Some(&ep.id))
            .await?
    };
    let mut streams = Vec::new();
    for r in results {
        if (r.url.starts_with("https://") || r.url.starts_with("http://"))
            && !streams.iter().any(|(_, u): &(String, String)| u == &r.url)
        {
            streams.push((r.quality, r.url));
        }
    }
    if streams.is_empty() {
        Err("Прямой поток недоступен".into())
    } else {
        Ok(streams)
    }
}

pub struct Catalog {
    root: PathBuf,
    server: String,
    cache: Arc<ImageCache>,
    cache_limit: u64,
    cache_stats: Option<ImageCacheStats>,
    cache_busy: bool,
    confirm_cache_clear: bool,
    settings_notice: Option<String>,
    images: HashMap<String, Arc<RenderImage>>,
    pending_images: HashMap<String, (u64, tokio::task::AbortHandle)>,
    art_revision: u64,
    wanted_images: HashSet<String>,
    art_page: Page,
    art_suspended: bool,
    focus: FocusHandle,
    username_focus: FocusHandle,
    password_focus: FocusHandle,
    username: String,
    password: String,
    password_revealed: bool,
    register: bool,
    account_queue: VecDeque<(String, Action)>,
    query: String,
    page_data: Value,
    profile_data: Value,
    saved: Value,
    offset: usize,
    status: usize,
    source: usize,
    era: usize,
    length: usize,
    rating: usize,
    sort: usize,
    genres: Vec<String>,
    list_mode: bool,
    show_filters: bool,
    show_sort: bool,
    library_filter: usize,
    library_offset: usize,
    library_queries: [String; 2],
    detail_track: usize,
    detail_offset: usize,
    episode_query: String,
    episode_focus: FocusHandle,
    detail_menu: Option<&'static str>,
    detail_tracks: Vec<Vec<Episode>>,
    resume_requested: bool,
    history_remove: Option<String>,
    feature: usize,
    revision: u64,
    detail_revision: u64,
    loading: bool,
    syncing: bool,
    account_busy: bool,
    error: Option<String>,
    selected: Option<Value>,
    detail: Value,
    streams: Vec<(String, String)>,
    resolving: bool,
    selected_episode: Option<Episode>,
    playing: Option<(Value, Episode)>,
    catalog_status: service::Status,
}
impl Catalog {
    pub fn new(cx: &mut Context<AnimeView>) -> Self {
        let root = std::env::var_os("MOVEX_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("APPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("app.movex.gpui")
            });
        let server = service::address(
            &std::env::var("MOVEX_SERVER_URL").unwrap_or_else(|_| "https://anime-view.org".into()),
        )
        .unwrap_or_else(|_| "https://anime-view.org".into());
        let prefs = read_prefs(&root);
        let cache_limit = prefs["cache_limit_bytes"]
            .as_u64()
            .filter(|n| CACHE_LIMITS.contains(n))
            .unwrap_or(DEFAULT_CACHE_LIMIT_BYTES);
        let cache = Arc::new(ImageCache::new(
            root.join("gpui-artwork"),
            cache_limit,
            reqwest::Client::new(),
        ));
        Self {
            root,
            server,
            cache,
            cache_limit,
            cache_stats: None,
            cache_busy: false,
            confirm_cache_clear: false,
            settings_notice: None,
            focus: cx.focus_handle(),
            username_focus: cx.focus_handle(),
            password_focus: cx.focus_handle(),
            username: String::new(),
            password: String::new(),
            password_revealed: false,
            register: false,
            account_queue: VecDeque::new(),
            images: HashMap::new(),
            pending_images: HashMap::new(),
            art_revision: 0,
            wanted_images: HashSet::new(),
            art_page: Page::Catalog,
            art_suspended: false,
            query: String::new(),
            page_data: Value::Null,
            profile_data: Value::Null,
            saved: Value::Null,
            offset: 0,
            status: 0,
            source: 0,
            era: 0,
            length: 0,
            rating: 0,
            sort: 0,
            genres: Vec::new(),
            list_mode: prefs["list_mode"].as_bool().unwrap_or(false),
            show_filters: prefs["show_filters"].as_bool().unwrap_or(false),
            show_sort: false,
            library_filter: 0,
            library_offset: 0,
            library_queries: [String::new(), String::new()],
            detail_track: 0,
            detail_offset: 0,
            episode_query: String::new(),
            episode_focus: cx.focus_handle(),
            detail_menu: None,
            detail_tracks: Vec::new(),
            resume_requested: false,
            history_remove: None,
            feature: 0,
            revision: 0,
            detail_revision: 0,
            loading: false,
            syncing: false,
            account_busy: false,
            error: None,
            selected: None,
            detail: Value::Null,
            streams: Vec::new(),
            resolving: false,
            selected_episode: None,
            playing: None,
            catalog_status: Default::default(),
        }
    }
    fn request(&self) -> Value {
        let mut weights = std::collections::BTreeMap::new();
        if self.sort == 5 {
            for record in list(&self.profile_data["records"]) {
                for genre in list(&record["summary"]["genres"])
                    .iter()
                    .filter_map(Value::as_str)
                {
                    *weights.entry(genre).or_insert(0_u32) +=
                        if record["favorite"] == true { 2 } else { 1 };
                }
            }
        }
        json!({"query":self.query.trim(),"weights":weights,"offset":self.offset,"limit":SIZE,"filters":{"genres":self.genres,"source":self.source,"status":self.status,"era":self.era,"length":self.length,"rating":self.rating,"sort":self.sort}})
    }
    fn fetch(&mut self, cx: &mut Context<AnimeView>) {
        self.revision += 1;
        let revision = self.revision;
        self.loading = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let request = self.request();
        let task =
            runtime().spawn(async move { service::catalog_page(root, server, request).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Каталог недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                if cat.revision != revision {
                    return;
                }
                cat.loading = false;
                match result {
                    Ok(data) => {
                        cat.page_data = data;
                        cat.feature = 0;
                        cat.fetch_art(cx);
                    }
                    Err(e) => cat.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn refresh(&mut self, mode: &str, cx: &mut Context<AnimeView>) {
        self.fetch(cx);
        if self.syncing {
            return;
        }
        self.syncing = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let mode = mode.to_owned();
        let task = runtime().spawn(async move { service::catalog_sync(root, server, mode).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Синхронизация недоступна".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                cat.syncing = false;
                match result {
                    Ok(status) => {
                        cat.catalog_status = status;
                        cat.fetch(cx);
                    }
                    Err(e) => cat.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn show_page(&mut self, page: Page, cx: &mut Context<AnimeView>) {
        if self.art_page != page {
            self.library_offset = 0;
            self.detail_menu = None;
            self.history_remove = None;
        }
        self.art_page = page;
        self.art_suspended = page == Page::Player;
        if page != Page::Account {
            self.password_revealed = false;
            self.password.clear();
        }
        self.fetch_art(cx);
        if page == Page::Settings {
            self.update_cache_settings(None, cx);
        } else {
            self.confirm_cache_clear = false;
        }
    }
    pub fn suspend_art(&mut self, cx: &mut Context<AnimeView>) {
        self.art_suspended = true;
        self.fetch_art(cx);
    }
    pub fn resume_art(&mut self, cx: &mut Context<AnimeView>) {
        self.art_suspended = false;
        if self.art_page == Page::Player {
            self.art_page = Page::Catalog;
        }
        self.fetch_art(cx);
    }
    fn fetch_art(&mut self, cx: &mut Context<AnimeView>) {
        let mut urls = Vec::<String>::new();
        if !self.art_suspended {
            match self.art_page {
                Page::Catalog | Page::Favorites | Page::History if self.selected.is_some() => {
                    let t = self.selected.as_ref().unwrap();
                    for key in ["poster_url", "backdrop"] {
                        if let Some(url) = t[key].as_str() {
                            urls.push(url.to_owned());
                        }
                    }
                    urls.extend(self.visible_episodes().into_iter().map(|ep| ep.preview));
                }
                Page::Catalog => {
                    urls.extend(
                        list(&self.page_data["titles"])
                            .iter()
                            .filter_map(|t| t["poster_url"].as_str().map(str::to_owned)),
                    );
                    if let Some(t) = list(&self.page_data["featured"]).get(self.feature) {
                        if let Some(url) = t["backdrop"].as_str() {
                            urls.push(url.to_owned());
                        }
                    }
                }
                Page::Favorites | Page::History => {
                    let favorites = self.art_page == Page::Favorites;
                    urls.extend(
                        self.library_records(favorites)
                            .into_iter()
                            .skip(self.library_offset)
                            .take(SIZE)
                            .filter_map(|r| {
                                self.saved
                                    .get(s(&r["title_id"]))
                                    .and_then(|t| t["poster_url"].as_str())
                                    .map(str::to_owned)
                            }),
                    );
                }
                _ => (),
            }
        }
        urls.retain(|url| url.starts_with(&format!("{}/api/v1/media/", self.server)));
        urls.sort();
        urls.dedup();
        urls.truncate(26);
        self.wanted_images = urls.iter().cloned().collect();
        let wanted = &self.wanted_images;
        self.pending_images.retain(|url, (_, task)| {
            let keep = wanted.contains(url);
            if !keep {
                task.abort();
            }
            keep
        });
        self.images.retain(|url, image| {
            let keep = wanted.contains(url);
            // RenderImage is explicit; don't leave an old decoded atlas entry behind.
            if !keep {
                cx.drop_image(image.clone(), None);
            }
            keep
        });
        for url in urls {
            if self.images.contains_key(&url) || self.pending_images.contains_key(&url) {
                continue;
            }
            self.art_revision += 1;
            let revision = self.art_revision;
            let cache = self.cache.clone();
            let fetch_url = url.clone();
            let task = runtime().spawn(async move {
                static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
                let _permit = SLOTS
                    .get_or_init(|| tokio::sync::Semaphore::new(2))
                    .acquire()
                    .await
                    .ok()?;
                let (bytes, _) = cache.get_or_fetch(&fetch_url).await.ok()?;
                let backdrop = fetch_url.ends_with("/1920");
                tokio::task::spawn_blocking(move || {
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                        .with_guessed_format()
                        .ok()?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(3840);
                    limits.max_image_height = Some(3840);
                    limits.max_alloc = Some(64 * 1024 * 1024);
                    reader.limits(limits);
                    let source = reader.decode().ok()?;
                    let (w, h) = if backdrop { (1152, 648) } else { (360, 480) };
                    let mut rgba = if source.width() > w || source.height() > h {
                        source.thumbnail(w, h).to_rgba8()
                    } else {
                        source.to_rgba8()
                    };
                    // GPUI RenderImage expects BGRA; RgbaImage is only its byte container.
                    for pixel in rgba.pixels_mut() {
                        pixel.0.swap(0, 2);
                    }
                    Some(Arc::new(RenderImage::new(smallvec::smallvec![
                        image::Frame::new(rgba)
                    ])))
                })
                .await
                .ok()
                .flatten()
            });
            self.pending_images
                .insert(url.clone(), (revision, task.abort_handle()));
            cx.spawn(async move |entity, cx| {
                let result = task.await.ok().flatten();
                let _ = entity.update(cx, |a, cx| {
                    let cat = &mut a.catalog;
                    if cat.pending_images.get(&url).map(|p| p.0) != Some(revision) {
                        return;
                    }
                    cat.pending_images.remove(&url);
                    if cat.wanted_images.contains(&url) {
                        if let Some(image) = result {
                            cat.images.insert(url, image);
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
        }
    }
    pub fn profile(&mut self, action: Action, cx: &mut Context<AnimeView>) {
        let owner = self.profile_data["user"]["id"]
            .as_str()
            .unwrap_or("guest")
            .to_owned();
        self.account_queue.push_back((owner, action));
        self.drain_profile(cx);
    }
    fn drain_profile(&mut self, cx: &mut Context<AnimeView>) {
        if self.account_busy {
            return;
        }
        let Some((owner, action)) = self.account_queue.pop_front() else {
            return;
        };
        self.account_busy = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move {
            let result = accounts::profile(root.clone(), server.clone(), owner, action).await?;
            let ids = list(&result["records"])
                .iter()
                .filter_map(|r| r["title_id"].as_str().map(str::to_owned))
                .collect();
            let saved = service::catalog_resolve(root, server, ids)
                .await
                .unwrap_or(Value::Null);
            Ok::<_, String>((result, saved))
        });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Профиль недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                cat.account_busy = false;
                match result {
                    Ok((data, saved)) => {
                        cat.error = match s(&data["error"]) {
                            "credentials" => Some("Неверный логин или пароль".into()),
                            "taken" => Some("Логин занят".into()),
                            "network" => Some("Сервер недоступен".into()),
                            "" => None,
                            _ => Some("Не удалось выполнить действие профиля".into()),
                        };
                        cat.profile_data = data;
                        cat.saved = saved;
                        cat.fetch_art(cx);
                    }
                    Err(_) => cat.error = Some("Не удалось обновить профиль".into()),
                }
                cat.drain_profile(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn record(&self, id: &str) -> &Value {
        list(&self.profile_data["records"])
            .iter()
            .find(|r| r["title_id"] == id)
            .unwrap_or(&Value::Null)
    }
    fn bookmark(&mut self, title: &Value, cx: &mut Context<AnimeView>) {
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        let favorite = self.record(&id)["favorite"] != true;
        self.profile(
            Action::Change {
                id,
                patch: json!({"favorite":favorite,"summary":compact(title)}),
            },
            cx,
        );
    }
    pub fn reset_detail(&mut self) {
        self.detail_revision += 1;
        self.selected = None;
        self.detail = Value::Null;
        self.streams.clear();
        self.resolving = false;
        self.selected_episode = None;
        self.detail_track = 0;
        self.detail_offset = 0;
        self.episode_query.clear();
        self.detail_menu = None;
        self.detail_tracks.clear();
        self.resume_requested = false;
    }
    fn open(&mut self, title: Value, cx: &mut Context<AnimeView>) {
        self.reset_detail();
        let revision = self.detail_revision;
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        self.selected = Some(title);
        self.fetch_art(cx);
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move { service::catalog_title(root, server, id).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Карточка недоступна".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                if cat.detail_revision != revision {
                    return;
                }
                match result {
                    Ok(data) => {
                        cat.detail = data;
                        cat.detail_tracks = cat.make_tracks();
                        if cat.resume_requested {
                            cat.resume_requested = false;
                            if let Some(title) = cat.selected.as_ref() {
                                let p = &cat.record(s(&title["id"]))["progress"];
                                let found =
                                    cat.detail_tracks.iter().enumerate().find_map(|(i, track)| {
                                        track
                                            .iter()
                                            .find(|e| {
                                                p["provider"] == e.provider
                                                    && n(&p["release_id"]) == e.release
                                                    && n(&p["episode"]) == e.label
                                                    && n(&p["season"]) == e.season
                                            })
                                            .cloned()
                                            .map(|e| (i, e))
                                    });
                                if let Some((i, episode)) = found {
                                    cat.detail_track = i;
                                    cat.select_episode(episode, cx);
                                }
                            }
                        }
                        cat.fetch_art(cx);
                    }
                    Err(e) => cat.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn select_episode(&mut self, episode: Episode, cx: &mut Context<AnimeView>) {
        self.detail_revision += 1;
        let revision = self.detail_revision;
        self.resolving = true;
        self.streams.clear();
        self.selected_episode = Some(episode.clone());
        self.error = None;
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move { resolve(root, server, episode).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Поток недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                if cat.detail_revision != revision {
                    return;
                }
                cat.resolving = false;
                match result {
                    Ok(streams) => cat.streams = streams,
                    Err(_) => {
                        cat.error = Some("Прямой поток недоступен, выберите другой источник".into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn detail_active(&self) -> bool {
        self.selected.is_some()
    }
    pub fn search(&self, cx: &Context<AnimeView>) -> AnyElement {
        let collection = match self.art_page {
            Page::Favorites => Some(0),
            Page::History => Some(1),
            _ => None,
        };
        let query = collection
            .map(|i| self.library_queries[i].as_str())
            .unwrap_or(self.query.as_str());
        let placeholder = match collection {
            Some(0) => "В избранном",
            Some(1) => "В истории",
            _ => "Поиск по названию…",
        };
        div()
            .id("catalog-search")
            .track_focus(&self.focus)
            .w_full()
            .h(px(36.))
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(0x1e1e21))
            .rounded_full()
            .px_3()
            .child(div().text_size(px(16.)).text_color(rgb(MUTED)).child("⌕"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(rgb(if query.is_empty() { MUTED } else { 0xf6f6f8 }))
                    .child(if query.is_empty() {
                        placeholder.to_owned()
                    } else {
                        query.to_owned()
                    }),
            )
            .children(collection.is_none().then(|| {
                div()
                    .bg(rgb(0x29292c))
                    .rounded_md()
                    .px_1()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child("↵")
            }))
            .on_click(cx.listener(|a, _: &ClickEvent, w, cx| a.catalog.focus.focus(w, cx)))
            .on_key_down(cx.listener(|a, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let collection = match a.page {
                    Page::Favorites => Some(0),
                    Page::History => Some(1),
                    _ => None,
                };
                if key.key == "enter" {
                    a.catalog.reset_detail();
                    if collection.is_some() {
                        a.catalog.library_offset = 0;
                        a.catalog.fetch_art(cx);
                        cx.notify();
                    } else {
                        a.navigate(Page::Catalog, window, cx);
                        a.catalog.offset = 0;
                        a.catalog.fetch(cx);
                    }
                    return;
                }
                let query = if let Some(i) = collection {
                    &mut a.catalog.library_queries[i]
                } else {
                    &mut a.catalog.query
                };
                let mut changed = false;
                if key.key == "backspace" {
                    changed = query.pop().is_some();
                } else if let Some(ch) = key.key_char.as_ref() {
                    if !ch.chars().any(char::is_control) && query.len() < 256 {
                        query.push_str(ch);
                        changed = true;
                    }
                }
                if collection.is_some() && changed {
                    a.catalog.library_offset = 0;
                    a.catalog.reset_detail();
                    a.catalog.fetch_art(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
    fn art(&self, url: &str, w: f32, h: f32) -> Div {
        let mut panel = div()
            .w(px(w))
            .h(px(h))
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x202026));
        if let Some(image) = self.images.get(url) {
            panel = panel.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover));
        }
        panel
    }
    fn badge(&self, t: &Value, key: usize, hero: bool, cx: &Context<AnimeView>) -> AnyElement {
        let saved = self.record(s(&t["id"]))["favorite"] == true;
        let item = t.clone();
        let size = if hero { 40. } else { 32. };
        div()
            .id(format!(
                "{}-bookmark-{key}",
                if hero { "hero" } else { "tile" }
            ))
            .size(px(size))
            .rounded_full()
            .bg(if saved {
                rgba(0x0b203bf2)
            } else if hero {
                rgba(0xffffff23)
            } else {
                rgba(0x10101599)
            })
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(if saved { 0x8fcaff } else { 0xf6f6f8 }))
            .text_size(px(20.))
            .cursor_pointer()
            .hover(|style| style.bg(rgba(0xffffff40)))
            .child(if saved { "⚑" } else { "⚐" })
            .on_click(cx.listener(move |a, _, _, cx| a.catalog.bookmark(&item, cx)))
            .into_any_element()
    }
    fn tile_meta(&self, t: &Value) -> String {
        std::iter::once(n(&t["year"]))
            .chain(
                list(&t["genres"])
                    .iter()
                    .filter_map(|g| g.as_str().map(str::to_owned))
                    .take(2),
            )
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ")
    }
    fn card(&self, t: &Value, key: usize, w: f32, cx: &Context<AnimeView>) -> Div {
        let title = t.clone();
        let caption = div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(name(t)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(self.tile_meta(t)),
            );
        if self.list_mode {
            return div()
                .w(px(w))
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .child(
                    div()
                        .id(("card", key))
                        .flex()
                        .items_center()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .child(self.art(s(&t["poster_url"]), 68., 96.))
                        .child(caption)
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |a, _, _, cx| a.catalog.open(title.clone(), cx)),
                        ),
                )
                .child(self.badge(t, key, false, cx));
        }
        let h = (w / 0.705).round();
        let mut poster = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(15.))
            .overflow_hidden()
            .bg(rgb(0x25252b));
        if let Some(art) = self
            .images
            .get(s(&t["poster_url"]))
            .or_else(|| self.images.get(s(&t["backdrop"])))
        {
            poster = poster.child(img(art.clone()).size_full().object_fit(ObjectFit::Cover));
        }
        // The clickable poster and the bookmark are siblings, preventing the bookmark from opening details.
        poster = poster.child(
            div()
                .id(("poster-open", key))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .cursor_pointer()
                .on_click(cx.listener({
                    let title = title.clone();
                    move |a, _, _, cx| a.catalog.open(title.clone(), cx)
                })),
        );
        if let Some(score) = list(&t["ratings"]).iter().find_map(|r| {
            r["score"]
                .as_f64()
                .or_else(|| s(&r["score"]).parse().ok())
                .filter(|v| *v > 0. && *v <= 10.)
        }) {
            poster = poster.child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .bg(rgba(0x101015dd))
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .child(
                        div()
                            .text_color(rgb(0xffcd56))
                            .text_size(px(14.))
                            .child("★"),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(score.to_string()),
                    ),
            );
        }
        let amount = if t["format"] == "MOVIE" {
            "Фильм".into()
        } else if t["episodes_count"].as_u64().unwrap_or_default() > 0 {
            format!("{} сер.", n(&t["episodes_count"]))
        } else {
            n(&t["season"])
        };
        if !amount.is_empty() {
            poster = poster.child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .bg(rgba(0x101015a0))
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(amount),
            )
        }
        poster = poster.child(
            div()
                .absolute()
                .top_2()
                .right_2()
                .child(self.badge(t, key, false, cx)),
        );
        div()
            .w(px(w))
            .flex()
            .flex_col()
            .gap_3()
            .child(poster)
            .child(
                div()
                    .id(("card", key))
                    .cursor_pointer()
                    .child(caption)
                    .on_click(cx.listener(move |a, _, _, cx| a.catalog.open(title.clone(), cx))),
            )
    }
    fn grid(&self, items: &[Value], width: f32, cx: &Context<AnimeView>) -> Div {
        let gap = if self.list_mode { 24. } else { 18. };
        let cols = if self.list_mode {
            (if width >= 760. { 2 } else { 1 })
        } else {
            (((width + gap) / 184.).floor() as usize).max(1)
        };
        let w = ((width + gap) / (cols as f32) - gap).floor();
        let mut grid = div()
            .flex()
            .flex_col()
            .gap(px(if self.list_mode { 6. } else { 26. }));
        if self.loading && items.is_empty() {
            grid = grid.child(div().flex().gap(px(gap)).children((0..cols).map(|_| {
                div()
                    .w(px(w))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .w(px(w))
                            .h(px((w / 0.705).round()))
                            .rounded(px(15.))
                            .bg(rgb(0x25252b)),
                    )
                    .child(
                        div()
                            .w(px(w * 0.58))
                            .h(px(14.))
                            .rounded_md()
                            .bg(rgb(0x25252b)),
                    )
                    .child(
                        div()
                            .w(px(w * 0.38))
                            .h(px(11.))
                            .rounded_md()
                            .bg(rgb(0x25252b)),
                    )
            })));
        }
        for (row, group) in items.chunks(cols).enumerate() {
            grid = grid.child(
                div().flex().gap(px(gap)).children(
                    group
                        .iter()
                        .enumerate()
                        .map(|(i, t)| self.card(t, row * cols + i, w, cx)),
                ),
            );
        }
        grid
    }
    fn hero(&self, t: &Value, width: f32, viewport: f32, cx: &Context<AnimeView>) -> Div {
        let h = (viewport * 0.26).clamp(280., 385.);
        let pad = (viewport * 0.03).clamp(28., 52.);
        let title_size = (viewport * 0.033).clamp(30., 58.);
        let copy_width = (width * 0.60).min(680.) - 2. * pad;
        let title = t.clone();
        let mut hero = div()
            .relative()
            .w_full()
            .h(px(h))
            .overflow_hidden()
            .rounded(px(24.))
            .bg(rgb(0x161b22));
        if let Some(art) = self
            .images
            .get(s(&t["backdrop"]))
            .or_else(|| self.images.get(s(&t["poster_url"])))
        {
            hero = hero.child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .w(px(width * 0.78))
                    .h_full()
                    .child(img(art.clone()).size_full().object_fit(ObjectFit::Cover)),
            );
        }
        hero = hero
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(0x141820ff), 0.18),
                        linear_color_stop(rgba(0x14182000), 0.84),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x05060a00), 0.35),
                        linear_color_stop(rgba(0x05060adb), 1.),
                    )),
            );
        let synopsis = s(&t["synopsis"])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        hero = hero.child(
            div()
                .absolute()
                .left(px(pad))
                .bottom(px(pad))
                .w(px(copy_width))
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xe4e6ed))
                        .child(format!("Недавно обновлено  ·  {}", self.tile_meta(t))),
                )
                .child(
                    div()
                        .text_size(px(title_size))
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(title_size * 1.04))
                        .line_clamp(3)
                        .child(name(t)),
                )
                .child(
                    div()
                        .max_w(px(480.))
                        .text_size(px(14.))
                        .line_height(px(20.3))
                        .line_clamp(2)
                        .text_color(rgb(0xdddfe3))
                        .child(synopsis),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pt_2()
                        .child(
                            div()
                                .id("featured-open")
                                .h(px(40.))
                                .px_5()
                                .rounded_full()
                                .bg(rgb(0xffffff))
                                .text_color(rgb(BG))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.))
                                .flex()
                                .items_center()
                                .gap_3()
                                .cursor_pointer()
                                .child("Подробнее")
                                .child("›")
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.catalog.open(title.clone(), cx)
                                })),
                        )
                        .child(self.badge(t, 0, true, cx)),
                ),
        );
        let count = list(&self.page_data["featured"]).len();
        if count > 1 {
            let arrow = |id: &'static str, label: &'static str, back: bool| {
                div()
                    .id(id)
                    .size(px(40.))
                    .rounded_full()
                    .bg(rgba(0xffffff23))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(27.))
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |a, _, _, cx| {
                        let count = list(&a.catalog.page_data["featured"]).len();
                        if count > 0 {
                            let i = a.catalog.feature;
                            a.catalog.feature = if back {
                                (i + count - 1) % count
                            } else {
                                (i + 1) % count
                            };
                            a.catalog.fetch_art(cx);
                            cx.notify();
                        }
                    }))
            };
            hero = hero.child(
                div()
                    .absolute()
                    .right(px(28.))
                    .bottom(px(30.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(arrow("featured-prev", "‹", true))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .children((0..count).map(|i| {
                                div()
                                    .id(("feature-dot", i))
                                    .size(px(if i == self.feature { 9. } else { 7. }))
                                    .rounded_full()
                                    .bg(rgb(if i == self.feature {
                                        0xf6f6f8
                                    } else {
                                        0x59595d
                                    }))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        a.catalog.feature = i;
                                        a.catalog.fetch_art(cx);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(arrow("featured-next", "›", false)),
            );
        }
        hero
    }
    fn chip(
        &self,
        id: String,
        label: String,
        count: String,
        selected: bool,
        cx: &Context<AnimeView>,
        f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .h(px(32.))
            .rounded_full()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(if selected { 0x19344f } else { 0x1c1c1f }))
            .text_color(rgb(if selected { 0x9ed0ff } else { 0xd7d7de }))
            .text_size(px(13.))
            .cursor_pointer()
            .child(label)
            .children((!count.is_empty()).then(|| {
                div()
                    .text_color(rgb(if selected { 0x88aed1 } else { 0xa1a1a7 }))
                    .text_size(px(12.))
                    .child(count)
            }))
            .on_click(cx.listener(move |a, _, w, cx| f(a, w, cx)))
            .into_any_element()
    }
    fn catalog_view(&self, viewport: f32, width: f32, cx: &Context<AnimeView>) -> Div {
        let featured = list(&self.page_data["featured"]);
        let active = [self.status, self.source, self.era, self.length, self.rating]
            .iter()
            .filter(|n| **n != 0)
            .count()
            + self.genres.len();
        let mut body = div().flex().flex_col().gap_3().pt_2();
        if self.offset == 0 && self.query.trim().is_empty() && active == 0 && !self.show_filters {
            if let Some(t) = featured.get(self.feature) {
                body = body.child(self.hero(t, width, viewport, cx));
            }
        }
        let total = self.page_data["total"].as_u64().unwrap_or(0) as usize;
        let sorts = [
            "По обновлению",
            "Сначала новые",
            "Сначала старые",
            "По названию",
            "Больше серий",
            "По моим вкусам",
            "Рейтинг ↓",
            "Рейтинг ↑",
        ];
        let control = |id: &'static str,
                       label: String,
                       active: bool,
                       f: fn(&mut AnimeView, &mut Context<AnimeView>)| {
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(35.))
                .px_3()
                .rounded(px(12.))
                .bg(rgb(0x252529))
                .text_color(rgb(if active { BLUE } else { 0xf6f6f8 }))
                .text_size(px(13.))
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |a, _, _, cx| f(a, cx)))
        };
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .pt_4()
                .child(
                    div()
                        .text_size(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .child(if self.query.trim().is_empty() {
                            "Каталог"
                        } else {
                            "Поиск"
                        }),
                )
                .child(
                    div()
                        .text_size(px(16.))
                        .text_color(rgb(MUTED))
                        .pt_2()
                        .child(if self.loading && self.page_data.is_null() {
                            "…".into()
                        } else {
                            total.to_string()
                        }),
                )
                .child(div().flex_1())
                .child(control(
                    "filters",
                    if active > 0 {
                        format!("☷  Фильтры  {active}")
                    } else {
                        "☷  Фильтры".into()
                    },
                    self.show_filters,
                    |a, cx| {
                        a.catalog.show_filters = !a.catalog.show_filters;
                        a.catalog.show_sort = false;
                        a.catalog.persist_preferences();
                        cx.notify();
                    },
                ))
                .child(control(
                    "sort",
                    format!("{}   ▾", sorts.get(self.sort).unwrap_or(&sorts[0])),
                    self.show_sort,
                    |a, cx| {
                        a.catalog.show_sort = !a.catalog.show_sort;
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .rounded(px(12.))
                        .bg(rgb(0x252529))
                        .p_1()
                        .children([false, true].into_iter().map(|list| {
                            div()
                                .id(if list { "list-layout" } else { "grid-layout" })
                                .w(px(35.))
                                .h(px(28.))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(if list == self.list_mode {
                                    0x414145
                                } else {
                                    0x252529
                                }))
                                .text_color(rgb(if list == self.list_mode {
                                    0xf6f6f8
                                } else {
                                    MUTED
                                }))
                                .text_size(px(18.))
                                .cursor_pointer()
                                .child(if list { "☷" } else { "⊞" })
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.catalog.list_mode = list;
                                    a.catalog.persist_preferences();
                                    cx.notify();
                                }))
                        })),
                ),
        );
        if self.show_sort {
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0x1b1b20))
                    .children(sorts.into_iter().enumerate().map(|(i, label)| {
                        self.chip(
                            format!("sort-{i}"),
                            label.into(),
                            String::new(),
                            self.sort == i,
                            cx,
                            move |a, _, cx| {
                                a.catalog.sort = i;
                                a.catalog.offset = 0;
                                a.catalog.show_sort = false;
                                a.catalog.fetch(cx)
                            },
                        )
                    })),
            );
        }
        let mut quick = div().flex().flex_wrap().gap_2();
        for (i, label) in ["Все", "Выходят", "Завершены"].into_iter().enumerate()
        {
            quick = quick.child(self.chip(
                format!("status-{i}"),
                label.into(),
                n(&self.page_data["counts"]["status"][i]),
                self.status == i,
                cx,
                move |a, _, cx| {
                    a.catalog.status = i;
                    a.catalog.offset = 0;
                    a.catalog.fetch(cx)
                },
            ));
        }
        if !self.show_filters && active == 0 {
            for g in list(&self.page_data["genres"]).iter().take(4) {
                let genre = s(&g[0]).to_owned();
                if !genre.is_empty() {
                    quick = quick.child(self.genre_chip(genre, n(&g[1]), cx));
                }
            }
        } else if !self.show_filters {
            for genre in &self.genres {
                quick = quick.child(self.genre_chip(genre.clone(), String::new(), cx));
            }
            if active > 0 {
                quick = quick.child(self.chip(
                    "reset-filters".into(),
                    "Сбросить".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.catalog.status = 0;
                        a.catalog.source = 0;
                        a.catalog.era = 0;
                        a.catalog.length = 0;
                        a.catalog.rating = 0;
                        a.catalog.genres.clear();
                        a.catalog.offset = 0;
                        a.catalog.fetch(cx)
                    },
                ));
            }
        }
        body = body.child(quick);
        if self.show_filters {
            let mut filters = div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded_lg()
                .bg(rgb(0x1b1b20));
            for (facet, labels, selected) in [
                (
                    "source",
                    vec!["Все источники", "AniLibria", "Kodik", "Оба"],
                    self.source,
                ),
                (
                    "era",
                    vec!["Любой год", "С 2020", "2010–2019", "До 2010"],
                    self.era,
                ),
                (
                    "length",
                    vec!["Любая длина", "Фильмы", "2–13", "14–26", "27+"],
                    self.length,
                ),
                (
                    "rating",
                    vec!["Рейтинг", "★ 6+", "★ 7+", "★ 8+", "★ 9+"],
                    self.rating,
                ),
            ] {
                filters = filters.child(div().flex().flex_wrap().gap_2().children(
                    labels.into_iter().enumerate().map(|(i, label)| {
                        self.chip(
                            format!("{facet}-{i}"),
                            label.into(),
                            n(&self.page_data["counts"][facet][i]),
                            i == selected,
                            cx,
                            move |a, _, cx| {
                                let c = &mut a.catalog;
                                match facet {
                                    "source" => c.source = i,
                                    "era" => c.era = i,
                                    "length" => c.length = i,
                                    _ => c.rating = i,
                                };
                                c.offset = 0;
                                c.fetch(cx);
                            },
                        )
                    }),
                ));
            }
            filters = filters.child(
                div().flex().flex_wrap().gap_2().children(
                    list(&self.page_data["genres"])
                        .iter()
                        .take(40)
                        .filter_map(|g| {
                            g[0].as_str()
                                .map(|genre| self.genre_chip(genre.to_owned(), n(&g[1]), cx))
                        }),
                ),
            );
            body = body.child(filters);
        }
        let items = list(&self.page_data["titles"]);
        if (self.loading || self.syncing) && items.is_empty() {
            body = body.child(note("Загрузка каталога…"));
        } else if items.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py_8()
                    .gap_3()
                    .child(note(if self.query.is_empty() {
                        "В каталоге пока нет тайтлов."
                    } else {
                        "По этим условиям ничего нет."
                    }))
                    .child(action(
                        "refresh",
                        "Обновить каталог",
                        false,
                        cx,
                        |a, _, cx| a.catalog.refresh("refresh", cx),
                    )),
            );
        }
        body = body.child(div().pt_2().child(self.grid(items, width, cx)));
        if total > SIZE || self.offset > 0 {
            let pages = total.div_ceil(SIZE).max(1);
            let current = self.offset / SIZE + 1;
            let start = current.saturating_sub(2).max(1);
            let finish = (start + 4).min(pages);
            let mut page = div().flex().items_center().justify_center().gap_2();
            if current > 1 {
                page = page.child(self.chip(
                    "page-prev".into(),
                    "‹".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.catalog.offset = a.catalog.offset.saturating_sub(SIZE);
                        a.catalog.fetch(cx)
                    },
                ));
            }
            if start > 1 {
                page = page.child(self.page_chip(1, current, cx)).child(note("…"));
            }
            for i in start..=finish {
                page = page.child(self.page_chip(i, current, cx));
            }
            if finish < pages {
                page = page
                    .child(note("…"))
                    .child(self.page_chip(pages, current, cx));
            }
            if current < pages {
                page = page.child(self.chip(
                    "page-next".into(),
                    "›".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.catalog.offset += SIZE;
                        a.catalog.fetch(cx)
                    },
                ));
            }
            body = body
                .child(div().pt_5().child(page))
                .child(div().flex().justify_center().child(note(format!(
                    "{}–{} из {}",
                    self.offset + 1,
                    (self.offset + SIZE).min(total),
                    total
                ))));
        }
        body
    }
    fn genre_chip(&self, genre: String, count: String, cx: &Context<AnimeView>) -> AnyElement {
        let active = self.genres.contains(&genre);
        self.chip(
            format!("genre-{genre}"),
            genre.clone(),
            count,
            active,
            cx,
            move |a, _, cx| {
                let c = &mut a.catalog;
                if c.genres.contains(&genre) {
                    c.genres.retain(|v| v != &genre)
                } else {
                    c.genres.push(genre.clone())
                };
                c.offset = 0;
                c.fetch(cx);
            },
        )
    }
    fn page_chip(&self, i: usize, current: usize, cx: &Context<AnimeView>) -> AnyElement {
        self.chip(
            format!("page-{i}"),
            i.to_string(),
            String::new(),
            i == current,
            cx,
            move |a, _, cx| {
                a.catalog.offset = (i - 1) * SIZE;
                a.catalog.fetch(cx)
            },
        )
    }
    fn make_tracks(&self) -> Vec<Vec<Episode>> {
        let mut tracks: Vec<Vec<Episode>> = Vec::new();
        for e in episodes(&self.detail, &self.server) {
            if let Some(track) = tracks.last_mut().filter(|t| {
                t.first().is_some_and(|first| {
                    first.provider == e.provider
                        && first.release == e.release
                        && first.season == e.season
                })
            }) {
                track.push(e);
            } else {
                tracks.push(vec![e]);
            }
        }
        tracks
    }
    fn active_episodes(&self) -> &[Episode] {
        self.detail_tracks
            .get(self.detail_track)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    fn episode_matches(&self, e: &Episode) -> bool {
        let q = self.episode_query.trim().to_lowercase();
        q.is_empty() || e.label.to_lowercase().contains(&q) || e.name.to_lowercase().contains(&q)
    }
    fn visible_episodes(&self) -> Vec<Episode> {
        self.active_episodes()
            .iter()
            .filter(|e| self.episode_matches(e))
            .skip(self.detail_offset)
            .take(SIZE)
            .cloned()
            .collect()
    }
    fn change_track(&mut self, track: usize, cx: &mut Context<AnimeView>) {
        self.detail_track = track;
        self.detail_offset = 0;
        self.detail_menu = None;
        self.detail_revision += 1;
        self.streams.clear();
        self.resolving = false;
        self.selected_episode = None;
        self.fetch_art(cx);
        cx.notify();
    }
    fn detail_menu_button(
        &self,
        id: &'static str,
        label: String,
        cx: &Context<AnimeView>,
    ) -> AnyElement {
        div()
            .id(id)
            .h(px(34.))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(0x303034))
            .bg(rgb(0x19191d))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .text_size(px(14.))
            .cursor_pointer()
            .child(label)
            .child(div().text_color(rgb(MUTED)).child("▾"))
            .on_click(cx.listener(move |a, _, _, cx| {
                a.catalog.detail_menu = if a.catalog.detail_menu == Some(id) {
                    None
                } else {
                    Some(id)
                };
                cx.notify();
            }))
            .into_any_element()
    }
    fn detail_view(&self, t: &Value, viewport: f32, cx: &Context<AnimeView>) -> Div {
        let width = (viewport.min(1280.) - 2. * (viewport * 0.04).round()).max(180.);
        let inset = (viewport * 0.04).round().min(64.);
        let poster_w = 208_f32.min(width * 0.36);
        let poster_h = (poster_w / 0.705).round();
        let backdrop_h = (viewport * 0.40).clamp(420., 590.);
        let record = self.record(s(&t["id"]));
        let saved = record["favorite"] == true;
        let tracks = &self.detail_tracks;
        let current = tracks.get(self.detail_track);
        let all = current.map(Vec::as_slice).unwrap_or_default();
        let mut root = div().relative().flex().flex_col().w_full().bg(rgb(BG));
        if let Some(art) = self
            .images
            .get(s(&t["backdrop"]))
            .or_else(|| self.images.get(s(&t["poster_url"])))
        {
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(backdrop_h))
                    .overflow_hidden()
                    .child(img(art.clone()).size_full().object_fit(ObjectFit::Cover))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(rgba(0x111113ed), 0.),
                                linear_color_stop(rgba(0x11111345), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgba(0x11111300), 0.25),
                                linear_color_stop(rgba(0x111113ff), 1.),
                            )),
                    ),
            );
        }
        let mut poster = div()
            .w(px(poster_w))
            .h(px(poster_h))
            .rounded(px(15.))
            .overflow_hidden()
            .bg(rgb(0x25252b));
        if let Some(art) = self
            .images
            .get(s(&t["poster_url"]))
            .or_else(|| self.images.get(s(&t["backdrop"])))
        {
            poster = poster.child(img(art.clone()).size_full().object_fit(ObjectFit::Cover));
        }
        let mut info = div().flex().flex_col().gap_3().flex_1().min_w_0().child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px((viewport * 0.03).clamp(28., 46.)))
                .line_height(px((viewport * 0.033).clamp(31., 50.)))
                .child(name(t)),
        );
        let alternate = s(&t["title_en"]);
        if !alternate.is_empty() && alternate != name(t) {
            info = info.child(
                div()
                    .text_size(px(16.))
                    .text_color(rgb(MUTED))
                    .child(alternate.to_owned()),
            );
        }
        let mut ratings = div().flex().flex_wrap().gap_2();
        for rating in list(&t["ratings"]) {
            let Some(score) = rating["score"]
                .as_f64()
                .or_else(|| s(&rating["score"]).parse().ok())
                .filter(|score| *score > 0.)
            else {
                continue;
            };
            let source = match s(&rating["source"]) {
                "imdb" => "IMDb",
                "kinopoisk" => "Кинопоиск",
                "shikimori" => "Shikimori",
                "mydramalist" => "MyDramaList",
                v => v,
            };
            ratings = ratings.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(9.))
                    .bg(rgba(0x00000099))
                    .child(
                        div()
                            .text_size(px(16.))
                            .text_color(rgb(0xffcd56))
                            .child("★"),
                    )
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(score.to_string()),
                    )
                    .child(div().text_size(px(13.)).child(source.to_owned())),
            );
        }
        if !list(&t["ratings"]).is_empty() {
            info = info.child(ratings);
        }
        let mut tags = div().flex().flex_wrap().gap_2();
        let year = n(&t["year"]);
        if !year.is_empty() {
            tags = tags.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .bg(rgb(PANEL))
                    .child(year),
            );
        }
        for genre in list(&t["genres"]).iter().filter_map(Value::as_str) {
            tags = tags.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(0x9ed0ff))
                    .bg(rgba(0xffffff11))
                    .child(genre.to_owned()),
            );
        }
        info = info.child(tags);
        let meta = [
            s(&self.detail["age"]["label"]),
            s(&self.detail["status"]),
            s(&self.detail["format"]),
        ]
        .into_iter()
        .chain(
            list(&self.detail["studios"])
                .iter()
                .filter_map(Value::as_str),
        )
        .chain(
            list(&self.detail["countries"])
                .iter()
                .filter_map(Value::as_str),
        )
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        if !meta.is_empty() {
            info = info.child(div().text_color(rgb(MUTED)).text_size(px(12.)).child(meta));
        }
        let desc = self.detail["synopsis"]
            .as_str()
            .or_else(|| t["synopsis"].as_str())
            .unwrap_or_default();
        if !desc.is_empty() {
            info = info.child(
                div()
                    .max_w(px(672.))
                    .text_size(px(14.))
                    .line_height(px(21.7))
                    .text_color(rgb(0xd4d4d8))
                    .child(desc.to_owned()),
            );
        }
        let status = s(&record["status"]);
        let status_label = WATCH_STATUSES
            .iter()
            .find(|(key, _)| *key == status)
            .map(|(_, label)| *label)
            .unwrap_or("Без статуса");
        let mut controls = div().flex().flex_wrap().items_center().gap_3();
        if let Some(ep) = all
            .iter()
            .find(|e| self.resume_at(t, e) > 0.)
            .or_else(|| all.first())
        {
            let resume = self.resume_at(t, ep) > 0.;
            let episode = ep.clone();
            controls = controls.child(
                div()
                    .id("detail-play")
                    .h(px(36.))
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(BG))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(14.))
                    .cursor_pointer()
                    .child("▶")
                    .child(if resume {
                        "Продолжить"
                    } else {
                        "Смотреть"
                    })
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.catalog.select_episode(episode.clone(), cx)
                    })),
            );
        }
        let title = t.clone();
        controls = controls
            .child(self.detail_menu_button("watch-status", status_label.into(), cx))
            .child(
                div()
                    .id("detail-bookmark")
                    .h(px(36.))
                    .rounded_full()
                    .bg(rgb(if saved { 0x1b3654 } else { PANEL }))
                    .text_color(rgb(if saved { 0x9ed0ff } else { 0xf6f6f8 }))
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .text_size(px(14.))
                    .cursor_pointer()
                    .child(if saved { "⚑" } else { "⚐" })
                    .child(if saved {
                        "Избранное"
                    } else {
                        "В избранное"
                    })
                    .on_click(cx.listener(move |a, _, _, cx| a.catalog.bookmark(&title, cx))),
            );
        info = info.child(controls);
        if self.detail_menu == Some("watch-status") {
            info=info.child(div().flex().flex_wrap().gap_2().p_2().rounded_lg().bg(rgb(0x19191d)).children(WATCH_STATUSES.iter().enumerate().map(|(i,(key,label))|{
                let key=*key;let title=t.clone();
                action(format!("watch-status-{i}"),*label,status==key,cx,move |a,_,cx|{
                    let id=s(&title["id"]).to_owned();a.catalog.detail_menu=None;
                    if !id.is_empty(){a.catalog.profile(Action::Change{id,patch:json!({"status":(!key.is_empty()).then_some(key),"summary":compact(&title)})},cx);}
                    cx.notify();
                })
            })));
        }
        let mut body = div()
            .relative()
            .flex()
            .flex_col()
            .gap_6()
            .w_full()
            .px(px(inset))
            .pt_8()
            .child(
                div()
                    .id("detail-back")
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(14.))
                    .text_color(rgb(MUTED))
                    .cursor_pointer()
                    .child("←")
                    .child("Назад")
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.catalog.reset_detail();
                        a.catalog.fetch_art(cx);
                        cx.notify();
                    })),
            )
            .child(div().flex().gap_6().items_start().child(poster).child(info));
        if self.detail.is_null() {
            body = body.child(note("Загрузка карточки…"));
            return root.child(body);
        }
        let count = all.len();
        let first = all.first();
        let mut titlebar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                div()
                    .text_size(px(21.))
                    .font_weight(FontWeight::BOLD)
                    .child("Серии"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child(count.to_string()),
            );
        let mut providers: Vec<&str> = Vec::new();
        for track in tracks {
            if let Some(e) = track.first() {
                if !providers.contains(&e.provider.as_str()) {
                    providers.push(&e.provider);
                }
            }
        }
        for provider in providers {
            let active = first.is_some_and(|e| e.provider == provider);
            let name = if provider == "kodik" {
                "Kodik"
            } else {
                "AniLibria"
            };
            let index = tracks
                .iter()
                .position(|t| t.first().is_some_and(|e| e.provider == provider))
                .unwrap_or(0);
            titlebar = titlebar.child(
                div()
                    .id(format!("provider-{name}"))
                    .text_size(px(14.))
                    .pb_1()
                    .border_b_2()
                    .border_color(if active {
                        rgba(0xf6f6f8ff)
                    } else {
                        rgba(0x00000000)
                    })
                    .text_color(rgb(if active { 0xf6f6f8 } else { MUTED }))
                    .cursor_pointer()
                    .child(name)
                    .on_click(cx.listener(move |a, _, _, cx| a.catalog.change_track(index, cx))),
            );
        }
        titlebar = titlebar.child(div().flex_1());
        if let Some(ep) = first {
            let voice = if ep.voice.is_empty() {
                if ep.provider == "kodik" {
                    "Kodik"
                } else {
                    "AniLibria"
                }
            } else {
                ep.voice.as_str()
            };
            titlebar = titlebar.child(self.detail_menu_button("release", voice.to_owned(), cx));
            if tracks
                .iter()
                .filter(|t| {
                    t.first()
                        .is_some_and(|e| e.provider == ep.provider && e.release == ep.release)
                })
                .count()
                > 1
            {
                titlebar = titlebar.child(self.detail_menu_button(
                    "season",
                    format!("Сезон {}", ep.season),
                    cx,
                ));
            }
            titlebar = titlebar.child(
                div()
                    .id("episode-search")
                    .track_focus(&self.episode_focus)
                    .w(px(225.))
                    .h(px(34.))
                    .rounded(px(11.))
                    .border_1()
                    .border_color(rgb(0x303034))
                    .bg(rgb(0x19191d))
                    .px_3()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(rgb(if self.episode_query.is_empty() {
                                MUTED
                            } else {
                                0xf6f6f8
                            }))
                            .child(if self.episode_query.is_empty() {
                                "Номер или название серии".into()
                            } else {
                                self.episode_query.clone()
                            }),
                    )
                    .on_click(cx.listener(|a, _, w, cx| a.catalog.episode_focus.focus(w, cx)))
                    .on_key_down(cx.listener(|a, event: &KeyDownEvent, _, cx| {
                        let key = &event.keystroke;
                        if key.key == "enter" {
                            if let Some(ep) = a.catalog.visible_episodes().into_iter().next() {
                                a.catalog.select_episode(ep, cx);
                            }
                            return;
                        }
                        if key.key == "backspace" {
                            a.catalog.episode_query.pop();
                        } else if let Some(ch) = key.key_char.as_ref() {
                            if !ch.chars().any(char::is_control)
                                && a.catalog.episode_query.len() < 128
                            {
                                a.catalog.episode_query.push_str(ch);
                            }
                        }
                        a.catalog.detail_offset = 0;
                        a.catalog.fetch_art(cx);
                        cx.notify();
                    })),
            );
        }
        let mut episodes_body = div().flex().flex_col().gap_4().pt_4().child(titlebar);
        if matches!(self.detail_menu, Some("release" | "season")) {
            let mut options = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(0x19191d));
            for (i, track) in tracks.iter().enumerate() {
                let Some(e) = track.first() else { continue };
                if let Some(current) = first {
                    if e.provider != current.provider
                        || (self.detail_menu == Some("season") && e.release != current.release)
                    {
                        continue;
                    }
                }
                let label = if self.detail_menu == Some("season") {
                    format!("Сезон {}", e.season)
                } else {
                    format!(
                        "{} · Сезон {}",
                        if e.voice.is_empty() {
                            e.provider.as_str()
                        } else {
                            e.voice.as_str()
                        },
                        e.season
                    )
                };
                options = options.child(action(
                    format!("track-{i}"),
                    label,
                    self.detail_track == i,
                    cx,
                    move |a, _, cx| a.catalog.change_track(i, cx),
                ));
            }
            episodes_body = episodes_body.child(options);
        }
        if self.resolving {
            episodes_body = episodes_body.child(note("Получаем варианты качества…"));
        }
        if !self.streams.is_empty() {
            episodes_body = episodes_body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0x19191d))
                    .child(note("Качество видео"))
                    .children(self.streams.iter().enumerate().map(|(i, (quality, url))| {
                        let url = url.clone();
                        let episode = self.selected_episode.clone();
                        let title = t.clone();
                        action(
                            format!("quality-{i}"),
                            quality.clone(),
                            true,
                            cx,
                            move |a, w, cx| {
                                let resume = episode
                                    .as_ref()
                                    .map(|e| a.catalog.resume_at(&title, e))
                                    .unwrap_or(0.);
                                a.open_url_at(url.clone(), resume, w, cx);
                                if let Some(episode) = episode.clone() {
                                    a.catalog.playing = Some((title.clone(), episode));
                                }
                            },
                        )
                    })),
            );
        }
        let matches = all.iter().filter(|e| self.episode_matches(e)).count();
        let visible = self.visible_episodes();
        if visible.is_empty() {
            episodes_body = episodes_body.child(note(if count == 0 {
                "Нет доступных прямых источников."
            } else {
                "Серии не найдены."
            }));
        }
        let cols = if viewport >= 1280. {
            4
        } else if viewport >= 1024. {
            3
        } else if viewport >= 640. {
            2
        } else {
            1
        };
        let card_w = ((width - 14. * (cols - 1) as f32) / cols as f32)
            .floor()
            .max(1.);
        for (row, batch) in visible.chunks(cols).enumerate() {
            episodes_body = episodes_body.child(div().flex().gap(px(14.)).children(
                batch.iter().enumerate().map(|(i, e)| {
                    let episode = e.clone();
                    let mut card = div()
                        .relative()
                        .w(px(card_w))
                        .h(px(card_w * 9. / 16.))
                        .rounded(px(14.))
                        .overflow_hidden()
                        .bg(rgb(PANEL));
                    if let Some(art) = self
                        .images
                        .get(&e.preview)
                        .or_else(|| self.images.get(s(&t["backdrop"])))
                        .or_else(|| self.images.get(s(&t["poster_url"])))
                    {
                        card =
                            card.child(img(art.clone()).size_full().object_fit(ObjectFit::Cover));
                    }
                    card =
                        card.child(div().absolute().top_0().left_0().size_full().bg(
                            linear_gradient(
                                180.,
                                linear_color_stop(rgba(0x00000000), 0.4),
                                linear_color_stop(rgba(0x000000db), 1.),
                            ),
                        ))
                        .child(
                            div()
                                .absolute()
                                .bottom(px(10.))
                                .left(px(12.))
                                .right_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0x9ed0ff))
                                        .child(format!("Серия {}", e.label)),
                                )
                                .children((!e.name.is_empty()).then(|| {
                                    div().truncate().text_size(px(12.)).child(e.name.clone())
                                })),
                        );
                    if e.duration > 0. && e.duration.is_finite() {
                        let secs = e.duration as u64;
                        card = card.child(
                            div()
                                .absolute()
                                .top_2()
                                .right_2()
                                .rounded_md()
                                .px_1()
                                .text_size(px(11.))
                                .bg(rgba(0x000000b8))
                                .child(format!("{}:{:02}", secs / 60, secs % 60)),
                        );
                    }
                    let resume = self.resume_at(t, e);
                    if resume > 0. && e.duration > 0. {
                        card = card.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .h(px(3.))
                                .bg(rgba(0xffffff22))
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(
                                            (resume / e.duration).clamp(0., 1.) as f32
                                        ))
                                        .bg(rgb(0x70b7ff)),
                                ),
                        );
                    }
                    card.id(("episode-card", row * cols + i))
                        .cursor_pointer()
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.catalog.select_episode(episode.clone(), cx)
                        }))
                }),
            ));
        }
        if matches > SIZE || self.detail_offset > 0 {
            let mut pager = div()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(note(format!(
                    "{}–{} из {}",
                    self.detail_offset + 1,
                    (self.detail_offset + SIZE).min(matches),
                    matches
                )));
            if self.detail_offset > 0 {
                pager = pager.child(action("episode-prev", "‹", false, cx, |a, _, cx| {
                    a.catalog.detail_offset = a.catalog.detail_offset.saturating_sub(SIZE);
                    a.catalog.fetch_art(cx);
                    cx.notify()
                }));
            }
            if self.detail_offset + SIZE < matches {
                pager = pager.child(action("episode-next", "›", false, cx, |a, _, cx| {
                    a.catalog.detail_offset += SIZE;
                    a.catalog.fetch_art(cx);
                    cx.notify()
                }));
            }
            episodes_body = episodes_body.child(pager);
        }
        body = body.child(episodes_body);
        root.child(body)
    }
    fn library_match(&self, record: &Value, favorites: bool) -> bool {
        let included = if !favorites {
            !record["progress"].is_null()
        } else if self.library_filter == 0 {
            record["favorite"] == true
        } else {
            WATCH_STATUSES
                .get(self.library_filter)
                .is_some_and(|(key, _)| record["status"] == *key)
        };
        if !included {
            return false;
        }
        let q = self.library_queries[if favorites { 0 } else { 1 }]
            .trim()
            .to_lowercase();
        q.is_empty()
            || ["title_ru", "title_en", "title_orig"]
                .iter()
                .any(|key| s(&record["summary"][*key]).to_lowercase().contains(&q))
    }
    fn library_records(&self, favorites: bool) -> Vec<&Value> {
        let mut records: Vec<_> = list(&self.profile_data["records"])
            .iter()
            .filter(|r| self.library_match(r, favorites))
            .collect();
        if !favorites {
            records.sort_by_key(|r| {
                std::cmp::Reverse(r["progress"]["updated_at"].as_u64().unwrap_or_default())
            });
        }
        records
    }
    fn personal(&self, favorites: bool, width: f32, cx: &Context<AnimeView>) -> Div {
        let records = self.library_records(favorites);
        let total = records.len();
        let title_name = if favorites {
            if self.library_filter == 0 {
                "Избранное"
            } else {
                WATCH_STATUSES
                    .get(self.library_filter)
                    .map(|(_, label)| *label)
                    .unwrap_or("Избранное")
            }
        } else {
            "История"
        };
        let mut heading = div()
            .flex()
            .gap_3()
            .items_center()
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .child(title_name),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(rgb(MUTED))
                    .child(total.to_string()),
            );
        if favorites {
            heading = heading.child(div().flex_1()).child(self.detail_menu_button(
                "library-status",
                "Списки".into(),
                cx,
            ));
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .pt(px(36.))
            .child(heading);
        if favorites && self.detail_menu == Some("library-status") {
            body = body.child(div().flex().flex_wrap().gap_2().children(
                WATCH_STATUSES.iter().enumerate().map(|(i, (_, label))| {
                    self.chip(
                        format!("library-filter-{i}"),
                        if i == 0 {
                            "Избранное".into()
                        } else {
                            (*label).to_owned()
                        },
                        String::new(),
                        self.library_filter == i,
                        cx,
                        move |a, _, cx| {
                            a.catalog.library_filter = i;
                            a.catalog.library_offset = 0;
                            a.catalog.detail_menu = None;
                            a.catalog.fetch_art(cx);
                            cx.notify();
                        },
                    )
                }),
            ));
        }
        let title_for = |r: &Value| {
            let id = s(&r["title_id"]);
            let mut t = self
                .saved
                .get(id)
                .cloned()
                .or_else(|| {
                    list(&self.page_data["titles"])
                        .iter()
                        .find(|t| t["id"] == id)
                        .cloned()
                })
                .unwrap_or_else(|| r["summary"].clone());
            t["id"] = Value::String(id.to_owned());
            t
        };
        let visible = records.iter().skip(self.library_offset).take(SIZE);
        if favorites {
            let items: Vec<_> = visible.map(|r| title_for(r)).collect();
            if !items.is_empty() {
                body = body.child(self.grid(&items, width, cx));
            }
        } else {
            for (i, r) in visible.enumerate() {
                let t = title_for(r);
                let open = t.clone();
                let resume = t.clone();
                let p = &r["progress"];
                let id = s(&r["title_id"]).to_owned();
                let remove_id = id.clone();
                let pos = p["position_sec"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .unwrap_or(0.);
                let duration = p["duration_sec"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .unwrap_or(0.);
                let clock = |s: f64| {
                    let s = s as u64;
                    format!("{}:{:02}", s / 60, s % 60)
                };
                let mut info = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .child(name(&t)),
                    )
                    .child(note(format!(
                        "Серия {}  ·  {} / {}",
                        n(&p["episode"]),
                        clock(pos),
                        clock(duration)
                    )));
                if duration > 0. {
                    info = info.child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(0x333337))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(gpui::relative((pos / duration).clamp(0., 1.) as f32))
                                    .bg(rgb(0x70b7ff)),
                            ),
                    );
                }
                let mut line = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded(px(12.))
                    .bg(rgb(0x19191d))
                    .child(
                        div()
                            .id(("history-open", i))
                            .flex()
                            .items_center()
                            .gap_4()
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .child(self.art(s(&t["poster_url"]), 62., 88.))
                            .child(info)
                            .on_click(
                                cx.listener(move |a, _, _, cx| a.catalog.open(open.clone(), cx)),
                            ),
                    )
                    .child(action(
                        format!("history-resume-{i}"),
                        if p["watched"] == true {
                            "Сначала"
                        } else {
                            "Продолжить"
                        },
                        true,
                        cx,
                        move |a, _, cx| {
                            a.catalog.open(resume.clone(), cx);
                            a.catalog.resume_requested = true;
                        },
                    ));
                if self.history_remove.as_deref() == Some(id.as_str()) {
                    line = line
                        .child(action(
                            format!("history-remove-confirm-{i}"),
                            "Удалить запись",
                            false,
                            cx,
                            move |a, _, cx| {
                                let mut patch = json!({"progress":null,"watched":null});
                                if let Some(record) = a.catalog.record(&remove_id).as_object() {
                                    for key in record.keys().filter(|k| k.starts_with("episode:")) {
                                        patch[key] = Value::Null;
                                    }
                                }
                                a.catalog.history_remove = None;
                                a.catalog.profile(
                                    Action::Change {
                                        id: remove_id.clone(),
                                        patch,
                                    },
                                    cx,
                                );
                            },
                        ))
                        .child(action(
                            format!("history-cancel-{i}"),
                            "Отмена",
                            false,
                            cx,
                            |a, _, cx| {
                                a.catalog.history_remove = None;
                                cx.notify();
                            },
                        ));
                } else {
                    line = line.child(action(
                        format!("history-remove-{i}"),
                        "Убрать",
                        false,
                        cx,
                        move |a, _, cx| {
                            a.catalog.history_remove = Some(id.clone());
                            cx.notify();
                        },
                    ));
                }
                body = body.child(line);
            }
        }
        if total == 0 {
            let message = if !self.library_queries[if favorites { 0 } else { 1 }]
                .trim()
                .is_empty()
            {
                "Совпадений нет"
            } else if favorites {
                "Нажмите на закладку в каталоге, чтобы сохранить тайтл."
            } else {
                "Начните смотреть серию, чтобы продолжить с этого места."
            };
            body = body.child(note(message)).child(div().flex().child(action(
                "open-catalog",
                "Открыть каталог",
                true,
                cx,
                |a, w, cx| a.navigate(Page::Catalog, w, cx),
            )));
        }
        if total > SIZE || self.library_offset > 0 {
            let mut paging = div()
                .flex()
                .justify_center()
                .items_center()
                .gap_2()
                .child(note(format!(
                    "{} / {}",
                    self.library_offset / SIZE + 1,
                    total.div_ceil(SIZE).max(1)
                )));
            if self.library_offset > 0 {
                paging = paging.child(action("library-prev", "‹", false, cx, |a, _, cx| {
                    a.catalog.library_offset = a.catalog.library_offset.saturating_sub(SIZE);
                    a.catalog.fetch_art(cx);
                    cx.notify();
                }));
            }
            if self.library_offset + SIZE < total {
                paging = paging.child(action("library-next", "›", false, cx, |a, _, cx| {
                    a.catalog.library_offset += SIZE;
                    a.catalog.fetch_art(cx);
                    cx.notify();
                }));
            }
            body = body.child(paging);
        }
        if favorites {
            body
        } else {
            div()
                .flex()
                .justify_center()
                .child(body.w(px(width.min(960.))))
        }
    }
    fn persist_preferences(&mut self) {
        let value = json!({"cache_limit_bytes":self.cache_limit,"list_mode":self.list_mode,"show_filters":self.show_filters});
        if let Err(message) = write_prefs(&self.root, &value) {
            self.settings_notice = Some(message);
        }
    }
    fn set_cache_limit(&mut self, limit: u64, cx: &mut Context<AnimeView>) {
        if self.cache_busy || limit == self.cache_limit || !CACHE_LIMITS.contains(&limit) {
            return;
        }
        self.cache_limit = limit;
        self.confirm_cache_clear = false;
        self.cache = Arc::new(ImageCache::new(
            self.root.join("gpui-artwork"),
            limit,
            reqwest::Client::new(),
        ));
        self.settings_notice = None;
        self.persist_preferences();
        self.update_cache_settings(Some(false), cx);
    }
    fn update_cache_settings(&mut self, op: Option<bool>, cx: &mut Context<AnimeView>) {
        if self.cache_busy {
            return;
        }
        self.cache_busy = true;
        let cache = self.cache.clone();
        let task = runtime().spawn_blocking(move || {
            let operation = match op {
                Some(true) => cache.clear(),
                Some(false) => {
                    cache.enforce_limit();
                    Ok(())
                }
                None => Ok(()),
            };
            (operation, cache.stats())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.catalog;
                cat.cache_busy = false;
                match result {
                    Ok((result, stats)) => {
                        if result.is_err() {
                            cat.settings_notice = Some("Не удалось очистить кэш".into());
                        } else if op == Some(true) {
                            cat.settings_notice = Some(
                                if stats.file_count == 0 {
                                    "Кэш изображений очищен"
                                } else {
                                    "Часть файлов занята, повторите очистку позднее"
                                }
                                .into(),
                            );
                        }
                        cat.cache_stats = Some(stats);
                    }
                    Err(_) => {
                        cat.settings_notice = Some("Не удалось прочитать состояние кэша".into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn settings_section(title: &str, path: &str, content: impl IntoElement) -> Div {
        div()
            .flex()
            .w_full()
            .items_start()
            .child(
                div()
                    .w(px(220.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(crate::nav_icon(path, 20., BLUE))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(px(16.))
                            .child(title.to_string()),
                    ),
            )
            .child(div().flex_1().min_w_0().child(content))
    }
    fn section_separator() -> Div {
        div().w_full().h(px(1.)).bg(rgb(0x242428))
    }
    fn profile_pill(
        id: impl Into<String>,
        label: impl Into<String>,
        primary: bool,
        enabled: bool,
        cx: &Context<AnimeView>,
        f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
    ) -> AnyElement {
        let button = div()
            .id(id.into())
            .flex_shrink_0()
            .h(px(37.))
            .px(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_size(px(13.))
            .bg(rgb(if !enabled {
                PANEL
            } else if primary {
                0xf6f6f8
            } else {
                0x19191d
            }))
            .text_color(rgb(if !enabled {
                MUTED
            } else if primary {
                BG
            } else {
                0xf6f6f8
            }))
            .child(label.into());
        if enabled {
            button
                .hover(move |style| style.bg(rgb(if primary { 0xdbeaff } else { 0x343439 })))
                .cursor_pointer()
                .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| f(a, w, cx)))
                .into_any_element()
        } else {
            button.into_any_element()
        }
    }
    fn settings(&self, cx: &Context<AnimeView>) -> Div {
        let stats = self.cache_stats.as_ref();
        let user = self.profile_data["user"]["username"]
            .as_str()
            .filter(|s| !s.is_empty());
        let profile=div().flex().items_center().gap(px(12.))
            .child(div().flex_1().flex().flex_col().gap(px(5.))
                .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(15.)).child(user.unwrap_or("Гость").to_string()))
                .child(note(if user.is_none() {"История и избранное хранятся на этом устройстве. Войдите, чтобы продолжить просмотр на другом."}else{"Управление профилем, синхронизацией и локальной историей."})))
            .child(Self::profile_pill("settings-profile",if user.is_none() {"Войти"}else{"Профиль"},true,true,cx,|a,w,cx|a.navigate(Page::Account,w,cx)));
        let player=div().flex().flex_col().gap(px(8.))
            .children(["Следующая серия","Пропускать опенинг","Пропускать эндинг"].map(|label|
                div().flex().items_center().justify_between().text_color(rgb(MUTED)).text_size(px(14.))
                    .child(label.to_string()).child(div().w(px(30.)).h(px(18.)).rounded_full().bg(rgb(0x303034))
                        .flex().items_center().px(px(3.)).child(div().size(px(12.)).rounded_full().bg(rgb(0x77777e))))))
            .child(note("Переключатели автоматического пропуска и следующей серии ещё не перенесены в новый GPUI-плеер."));
        let sync_status = if self.syncing {
            "Обновление каталога…".to_string()
        } else if self.catalog_status.error.is_some() {
            "Не удалось обновить каталог".to_string()
        } else if let Some(rev) = self.catalog_status.revision {
            format!("Каталог обновлён · ревизия {rev}")
        } else {
            "Локальная копия каталога ещё не загружена".to_string()
        };
        let catalog=div().flex().flex_col().gap(px(10.))
            .child(div().flex().items_center().gap(px(10.)).child(note(sync_status).flex_1())
                .child(Self::profile_pill("settings-refresh","Обновить",false,!self.syncing,cx,|a,_,cx|a.catalog.refresh("refresh",cx))))
            .child(note("Локальная копия позволяет искать и открывать карточки без сети. Обновите каталог, чтобы увидеть новые тайтлы и серии."))
            .child(div().flex().items_center().gap(px(10.))
                .child(note(format!("Сведения о каталоге · {:.1} MB",self.catalog_status.size_bytes as f64/MIB as f64)).flex_1())
                .child(Self::profile_pill("settings-restore","Восстановить",false,!self.syncing,cx,|a,_,cx|a.catalog.refresh("restore",cx))));
        let cache=div().flex().flex_col().gap(px(8.))
            .child(div().flex().items_center().gap(px(12.))
                .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(15.)).child("Изображения"))
                .child(note(stats.map(|s|format!("{:.1} MB · Файлов {}",s.size_bytes as f64/MIB as f64,s.file_count)).unwrap_or_else(||"Статистика пока не измерена".into())).flex_1())
                .child(Self::profile_pill("cache-clear","Очистить",false,!self.cache_busy && stats.is_some_and(|s|s.file_count>0),cx,|a,_,cx|{a.catalog.confirm_cache_clear=true;cx.notify();})))
            .child(note("Постеры и превью серий сохраняются на диске, чтобы быстрее открываться. После очистки они загрузятся заново при просмотре каталога."))
            .child(div().flex().items_center().gap(px(4.)).child(div().text_size(px(14.)).flex_1().child("Лимит кэша изображений"))
                .children(CACHE_LIMITS.into_iter().map(|limit|Self::profile_pill(format!("cache-limit-{limit}"),if limit==1024*MIB {"1 GB".into()}else{format!("{} MB",limit/MIB)},self.cache_limit==limit,!self.cache_busy,cx,move|a,_,cx|a.catalog.set_cache_limit(limit,cx)))))
            .children(self.confirm_cache_clear.then(||div().flex().flex_col().gap_2()
                .child(note("Удалить сохранённые изображения из кэша?"))
                .child(div().flex().items_center().gap_2()
                    .child(Self::profile_pill("cache-confirm","Да, очистить",true,true,cx,|a,_,cx|{a.catalog.confirm_cache_clear=false;a.catalog.settings_notice=None;a.catalog.update_cache_settings(Some(true),cx);}))
                    .child(Self::profile_pill("cache-cancel","Отмена",false,true,cx,|a,_,cx|{a.catalog.confirm_cache_clear=false;cx.notify();})))))
            .children(self.cache_busy.then(||note("Выполняется операция с кэшем…")))
            .children(self.settings_notice.as_ref().map(|s|note(s.clone())))
            .child(Self::profile_pill("cache-size","Проверить размер",false,!self.cache_busy,cx,|a,_,cx|a.catalog.update_cache_settings(None,cx)));
        div().flex().flex_col().gap(px(25.)).max_w(px(768.)).pt(px(52.))
            .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(30.)).child("Настройки"))
            .child(div().h(px(1.)))
            .child(Self::settings_section("Профиль","M12 2a10 10 0 1 0 0 20a10 10 0 0 0 0-20M12 6a3 3 0 1 0 0 6a3 3 0 0 0 0-6M6 19a6 6 0 0 1 12 0",profile))
            .child(Self::section_separator())
            .child(Self::settings_section("Плеер","M3 4h18v16H3z M10 8l6 4-6 4z",player))
            .child(Self::section_separator())
            .child(Self::settings_section("Каталог","M4 3v18M8 3v18M12 4l4 16M17 3l3 17",catalog))
            .child(Self::section_separator())
            .child(Self::settings_section("Кэш","M5 5h14l3 7v7H2v-7zM2 12h20M6 16h2",cache))
            .child(Self::section_separator())
            .child(Self::settings_section("Язык","M4 5h12M10 3v2c0 6-3 9-6 10M6 8c1 3 4 5 7 6M14 20l4-10 4 10M15 17h6",note("Русский. Переключение языка пока не перенесено.")))
            .child(Self::section_separator())
            .child(Self::settings_section("Ваши данные","M3 4h12l5 5v11H3zM15 4v5h5",note("Отдельный профиль GPUI. Локальная библиотека, каталог и изображения хранятся только в его каталоге данных.")))
    }
    fn resume_at(&self, title: &Value, episode: &Episode) -> f64 {
        let record = self.record(s(&title["id"]));
        let key = format!("episode:{}:{}", episode.season, episode.label);
        let mut p = &record[&key];
        if p.is_null() {
            p = &record["progress"];
        }
        let voice = if episode.provider == "kodik" {
            episode.release.as_str()
        } else {
            "anilibria"
        };
        if p["watched"] == true
            || n(&p["episode"]) != episode.label
            || n(&p["season"]) != episode.season
            || p["provider"] != episode.provider
            || p["voice"] != voice
            || n(&p["release_id"]) != episode.release
            || n(&p["episode_id"]) != episode.id
        {
            return 0.;
        }
        p["position_sec"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.)
            .unwrap_or(0.)
    }
    pub fn player_title(&self) -> Option<String> {
        self.playing.as_ref().map(|(title, episode)| {
            format!(
                "{} · Сезон {} · Серия {}",
                name(title),
                episode.season,
                episode.label
            )
        })
    }
    pub fn clear_playing(&mut self) {
        self.playing = None;
    }
    pub fn checkpoint_progress(
        &mut self,
        position: f64,
        duration: f64,
        cx: &mut Context<AnimeView>,
    ) {
        // Do not grow the account queue while a network sync is in flight.
        if self.account_busy {
            return;
        }
        if let Some((t, e)) = self.playing.clone() {
            self.write_progress(t, e, position, duration, cx);
        }
    }
    pub fn save_progress(&mut self, position: f64, duration: f64, cx: &mut Context<AnimeView>) {
        if let Some((title, episode)) = self.playing.take() {
            self.write_progress(title, episode, position, duration, cx);
        }
    }
    fn write_progress(
        &mut self,
        title: Value,
        episode: Episode,
        position: f64,
        duration: f64,
        cx: &mut Context<AnimeView>,
    ) {
        if !duration.is_finite() || duration <= 0. || !position.is_finite() || position <= 0. {
            return;
        }
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        let watched = position >= duration * 0.9;
        let voice = if episode.provider == "kodik" {
            episode.release.clone()
        } else {
            "anilibria".into()
        };
        let progress = json!({"provider":episode.provider,"voice":voice,"release_id":episode.release,"episode_id":episode.id,"season":episode.season,"episode":episode.label,"position_sec":position.clamp(0.,duration),"duration_sec":duration,"watched":watched,
          "updated_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()});
        let mut patch = json!({"summary":compact(&title),"progress":progress,"watched":watched});
        if episode.season.parse::<u32>().is_ok() && episode.label.parse::<u32>().is_ok() {
            patch[format!("episode:{}:{}", episode.season, episode.label)] = progress;
        }
        self.profile(Action::Change { id, patch }, cx);
    }
    fn auth(&mut self, cx: &mut Context<AnimeView>) {
        if self.account_busy || self.username.trim().is_empty() || self.password.is_empty() {
            return;
        }
        let username = self.username.trim().to_owned();
        let password = std::mem::take(&mut self.password);
        self.password_revealed = false;
        self.error = None;
        self.profile(
            Action::Auth {
                mode: if self.register {
                    "register".into()
                } else {
                    "login".into()
                },
                username,
                password,
            },
            cx,
        );
    }
    pub fn focus_account(&self, window: &mut Window, cx: &mut Context<AnimeView>) {
        if self.profile_data["user"].is_null() {
            self.username_focus.focus(window, cx);
        }
    }
    fn account_input(&self, password: bool, cx: &Context<AnimeView>) -> AnyElement {
        let current = if password {
            &self.password
        } else {
            &self.username
        };
        let focus = if password {
            &self.password_focus
        } else {
            &self.username_focus
        };
        let text = if password && !self.password_revealed {
            "•".repeat(current.chars().count())
        } else {
            current.clone()
        };
        let mut field = div()
            .id(if password {
                "account-password"
            } else {
                "account-username"
            })
            .track_focus(focus)
            .w_full()
            .h(px(42.))
            .rounded(px(11.))
            .bg(rgb(0x2b2b31))
            .border_1()
            .border_color(rgb(0x2b2b31))
            .focus(|style| style.border_color(rgb(0x96969c)))
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .text_size(px(14.))
            .child(div().flex_1().min_w_0().overflow_hidden().child(text))
            .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| {
                if password {
                    a.catalog.password_focus.focus(w, cx)
                } else {
                    a.catalog.username_focus.focus(w, cx)
                }
            }))
            .on_key_down(cx.listener(move |a, event: &KeyDownEvent, w, cx| {
                let cat = &mut a.catalog;
                let k = &event.keystroke;
                if k.key == "tab" {
                    if password {
                        cat.username_focus.focus(w, cx)
                    } else {
                        cat.password_focus.focus(w, cx)
                    };
                    cx.stop_propagation();
                    return;
                }
                if k.key == "enter" {
                    if !password {
                        cat.password_focus.focus(w, cx)
                    } else {
                        cat.auth(cx)
                    };
                    return;
                }
                let value = if password {
                    &mut cat.password
                } else {
                    &mut cat.username
                };
                if k.key == "backspace" {
                    value.pop();
                } else if let Some(text) = k.key_char.as_ref() {
                    if !text.chars().any(char::is_control) && value.len() + text.len() <= 256 {
                        value.push_str(text);
                    }
                }
                cx.notify();
            }));
        if password {
            field=field.child(div().id("reveal-password").size(px(26.)).rounded_full().flex().items_center().justify_center()
                .hover(|style|style.bg(rgb(0x35353a))).cursor_pointer()
                .child(crate::nav_icon(if self.password_revealed {"M3 3l18 18M10.6 10.6a2 2 0 0 0 2.8 2.8M9.9 5.2A10.7 10.7 0 0 1 12 5c5.5 0 9 7 9 7a14 14 0 0 1-3.1 3.9M6.3 6.3C4.1 7.8 3 12 3 12s3.5 7 9 7c1.4 0 2.7-.5 3.8-1.1"}else{"M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6"},17.,MUTED))
                .on_click(cx.listener(|a,_:&ClickEvent,_,cx|{a.catalog.password_revealed=!a.catalog.password_revealed;cx.stop_propagation();cx.notify();})));
        }
        field.into_any_element()
    }
    fn account(&self, cx: &Context<AnimeView>) -> Div {
        let user = self.profile_data["user"]["username"]
            .as_str()
            .filter(|s| !s.is_empty());
        let guest = user.is_none() || self.profile_data["error"] == "unauthorized";
        let title = if guest {
            if self.register {
                "Регистрация"
            } else {
                "Вход в профиль"
            }
        } else {
            user.unwrap_or("Профиль")
        };
        let mut card = div()
            .w(px(392.))
            .max_w(gpui::relative(0.95))
            .p(px(30.))
            .rounded(px(22.))
            .bg(rgb(0x1c1c20))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(px(24.))
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .id("close-account")
                            .size(px(31.))
                            .rounded_full()
                            .bg(rgb(0x28282d))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|style| style.bg(rgb(0x35353a)))
                            .cursor_pointer()
                            .child(crate::nav_icon("M18 6L6 18M6 6l12 12", 17., MUTED))
                            .on_click(
                                cx.listener(|a, _: &ClickEvent, w, cx| a.close_account(w, cx)),
                            ),
                    ),
            )
            .child(note(self.server.clone()));
        if guest {
            card=card.child(div().h(px(5.)))
                .child(div().flex().flex_col().gap(px(5.)).text_size(px(13.)).child("Логин").child(self.account_input(false,cx)))
                .child(div().flex().flex_col().gap(px(5.)).text_size(px(13.)).child("Пароль").child(self.account_input(true,cx)))
                .children(self.register.then(||note("Логин от 3 символов, пароль от 6.")))
                .child(div().id("profile-auth").h(px(42.)).rounded(px(11.)).w_full().flex().items_center().justify_center()
                    .bg(rgb(if self.account_busy{PANEL}else{0xf6f6f8})).text_color(rgb(if self.account_busy{MUTED}else{BG})).text_size(px(14.))
                    .hover(|style|style.bg(rgb(0xdbeaff))).cursor_pointer().child(if self.account_busy{"Подождите…"}else if self.register{"Создать аккаунт"}else{"Войти"})
                    .on_click(cx.listener(|a,_:&ClickEvent,_,cx|a.catalog.auth(cx))))
                .child(div().id("auth-mode").h(px(33.)).w_full().flex().items_center().justify_center().text_color(rgb(BLUE)).text_size(px(13.))
                    .cursor_pointer().child(if self.register{"Вернуться ко входу"}else{"Регистрация"})
                    .on_click(cx.listener(|a,_:&ClickEvent,_,cx|if !a.catalog.account_busy{a.catalog.register=!a.catalog.register;a.catalog.password.clear();a.catalog.password_revealed=false;cx.notify();})))
                .child(Self::section_separator())
                .child(note("История гостя хранится на этом устройстве. После входа её можно добавить в профиль."));
            if user.is_some() {
                card = card.child(Self::profile_pill(
                    "profile-logout-expired",
                    "Выйти",
                    false,
                    !self.account_busy,
                    cx,
                    |a, _, cx| a.catalog.profile(Action::Logout, cx),
                ));
            }
        } else {
            card = card
                .child(note(format!(
                    "Изменений в очереди: {}",
                    self.profile_data["pending"].as_u64().unwrap_or(0)
                )))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::profile_pill(
                            "profile-sync",
                            "Обновить",
                            false,
                            !self.account_busy,
                            cx,
                            |a, _, cx| a.catalog.profile(Action::Sync, cx),
                        ))
                        .child(Self::profile_pill(
                            "profile-logout",
                            "Выйти",
                            false,
                            !self.account_busy,
                            cx,
                            |a, _, cx| {
                                a.catalog.password.clear();
                                a.catalog.profile(Action::Logout, cx);
                            },
                        )),
                );
            if self.profile_data["merge_available"] == true {
                card = card
                    .child(Self::section_separator())
                    .child(note("Объединить гостевую библиотеку с аккаунтом?"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::profile_pill(
                                "merge-yes",
                                "Объединить",
                                true,
                                !self.account_busy,
                                cx,
                                |a, _, cx| a.catalog.profile(Action::Merge { accept: true }, cx),
                            ))
                            .child(Self::profile_pill(
                                "merge-no",
                                "Не объединять",
                                false,
                                !self.account_busy,
                                cx,
                                |a, _, cx| a.catalog.profile(Action::Merge { accept: false }, cx),
                            )),
                    );
            }
            for (i, c) in list(&self.profile_data["conflicts"]).iter().enumerate() {
                let id = s(&c["title_id"]).to_owned();
                let field = s(&c["field"]).to_owned();
                let id2 = id.clone();
                let field2 = field.clone();
                card = card
                    .child(note(format!(
                        "Конфликт {}: на устройстве {}, на сервере {}",
                        field, c["local"], c["remote"]
                    )))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::profile_pill(
                                format!("conflict-{i}-local"),
                                "Сохранить локальное",
                                true,
                                !self.account_busy,
                                cx,
                                move |a, _, cx| {
                                    a.catalog.profile(
                                        Action::Resolve {
                                            id: id.clone(),
                                            field: field.clone(),
                                            use_local: true,
                                        },
                                        cx,
                                    )
                                },
                            ))
                            .child(Self::profile_pill(
                                format!("conflict-{i}-remote"),
                                "Версия сервера",
                                false,
                                !self.account_busy,
                                cx,
                                move |a, _, cx| {
                                    a.catalog.profile(
                                        Action::Resolve {
                                            id: id2.clone(),
                                            field: field2.clone(),
                                            use_local: false,
                                        },
                                        cx,
                                    )
                                },
                            )),
                    );
            }
        }
        if let Some(error) = self.error.as_ref() {
            card = card.child(note(error.clone()).text_color(rgb(0xff9a9a)));
        }
        div()
            .size_full()
            .bg(rgb(0x09090d))
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.))
            .child(
                div()
                    .id("account-scroll")
                    .max_h(gpui::relative(0.97))
                    .overflow_y_scroll()
                    .child(card),
            )
    }
    pub fn render(&self, page: Page, viewport: f32, cx: &mut Context<AnimeView>) -> Div {
        if page == Page::Account {
            return self.account(cx);
        }
        let width = if self.selected.is_some()
            && matches!(page, Page::Catalog | Page::Favorites | Page::History)
        {
            viewport.min(1280.)
        } else {
            (viewport * 0.94).min(1550.)
        }
        .max(200.);
        let content = match page {
            Page::Catalog => {
                if let Some(t) = self.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.catalog_view(viewport, width, cx)
                }
            }
            Page::Favorites => {
                if let Some(t) = self.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.personal(true, width, cx)
                }
            }
            Page::History => {
                if let Some(t) = self.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.personal(false, width, cx)
                }
            }
            Page::Account => self.account(cx),
            Page::Settings => self.settings(cx),
            _ => div(),
        };
        let mut body = div().flex().flex_col().size_full().bg(rgb(BG)).gap_4();
        if let Some(err) = self.error.as_ref() {
            body = body.child(note(err.clone()));
        }
        body.child(
            div()
                .id("catalog-scroll")
                .flex()
                .flex_col()
                .size_full()
                .items_center()
                .overflow_y_scroll()
                .child(content.w(px(width)).pb_8()),
        )
    }
}
