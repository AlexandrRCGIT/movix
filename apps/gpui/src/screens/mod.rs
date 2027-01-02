//! Native catalog views backed by the existing SQLite catalog and account services.
//! Network and storage work runs on a separate Tokio executor.
use crate::{AnimeView, Page};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, AnyElement, ClickEvent,
    Context, Div, FocusHandle, FontWeight, KeyDownEvent, RenderImage, Window,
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
use crate::{components::*, theme::*};
mod sources;
use sources::*;
mod account;
mod filters;
use crate::dropdown;
mod artwork;
mod browse;
mod card;
mod catalog;
mod detail;
mod episodes;
mod grid;
mod hero;
mod library;
mod preferences;
mod progress;
mod search;
mod selection;
mod session;
mod settings;
mod unavailable;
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
struct ArtworkState {
    images: HashMap<String, artwork::Artwork>,
    pending_images: HashMap<String, (u64, tokio::task::AbortHandle)>,
    art_revision: u64,
    wanted_images: HashSet<String>,
    art_page: Page,
    art_suspended: bool,
}
struct PreferencesState {
    writing: bool,
    dirty: bool,
    cache_limit: u64,
    cache_stats: Option<ImageCacheStats>,
    cache_busy: bool,
    confirm_cache_clear: bool,
    settings_notice: Option<String>,
}
struct ProfileState {
    username_focus: FocusHandle,
    password_focus: FocusHandle,
    username: String,
    password: String,
    password_revealed: bool,
    register: bool,
    account_queue: VecDeque<(String, Action)>,
    profile_data: Value,
    record_index: HashMap<String, usize>,
    account_busy: bool,
}
struct LibraryState {
    saved: Value,
    library_filter: usize,
    library_offset: usize,
    library_queries: [String; 2],
    history_remove: Option<String>,
}
struct TitleState {
    unavailable: Option<FocusHandle>,
    detail_track: usize,
    detail_offset: usize,
    episode_query: String,
    episode_focus: FocusHandle,

    detail_tracks: Vec<Vec<Episode>>,
    resume_requested: bool,
    detail_revision: u64,
    selected: Option<Value>,
    detail: Value,
    streams: Vec<(String, String)>,
    resolving: bool,
    selected_episode: Option<Episode>,
}
struct BrowseState {
    focus: FocusHandle,
    query: String,
    page_data: browse::CatalogPage,
    offset: usize,
    filters: filters::Filters,
    sort: usize,
    list_mode: bool,
    feature: usize,
    revision: u64,
    loading: bool,
    syncing: bool,
    catalog_status: service::Status,
}
pub struct Screens {
    draft: Option<filters::Draft>,
    catalog_scroll: gpui::ScrollHandle,
    artwork: ArtworkState,
    preferences: PreferencesState,
    profile: ProfileState,
    library: LibraryState,
    title: TitleState,
    browse: BrowseState,
    root: PathBuf,
    server: String,
    cache: Arc<ImageCache>,
    error: Option<String>,
    playing: Option<(Value, Episode)>,
}
impl Screens {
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
            draft: None,
            catalog_scroll: gpui::ScrollHandle::new(),
            artwork: ArtworkState {
                images: HashMap::new(),
                pending_images: HashMap::new(),
                art_revision: 0,
                wanted_images: HashSet::new(),
                art_page: Page::Catalog,
                art_suspended: false,
            },
            preferences: PreferencesState {
                writing: false,
                dirty: false,
                cache_limit,
                cache_stats: None,
                cache_busy: false,
                confirm_cache_clear: false,
                settings_notice: None,
            },
            profile: ProfileState {
                username_focus: cx.focus_handle(),
                password_focus: cx.focus_handle(),
                username: String::new(),
                password: String::new(),
                password_revealed: false,
                register: false,
                account_queue: VecDeque::new(),
                profile_data: Value::Null,
                record_index: HashMap::new(),
                account_busy: false,
            },
            library: LibraryState {
                saved: Value::Null,
                library_filter: 0,
                library_offset: 0,
                library_queries: [String::new(), String::new()],
                history_remove: None,
            },
            title: TitleState {
                unavailable: None,
                detail_track: 0,
                detail_offset: 0,
                episode_query: String::new(),
                episode_focus: cx.focus_handle(),

                detail_tracks: Vec::new(),
                resume_requested: false,
                detail_revision: 0,
                selected: None,
                detail: Value::Null,
                streams: Vec::new(),
                resolving: false,
                selected_episode: None,
            },
            browse: BrowseState {
                focus: cx.focus_handle(),
                query: String::new(),
                page_data: Default::default(),
                offset: 0,
                filters: Default::default(),
                sort: 0,
                list_mode: prefs["list_mode"].as_bool().unwrap_or(false),
                feature: 0,
                revision: 0,
                loading: false,
                syncing: false,
                catalog_status: Default::default(),
            },
            root,
            server,
            cache,
            error: None,
            playing: None,
        }
    }
    pub fn show_page(&mut self, page: Page, cx: &mut Context<AnimeView>) {
        if self.artwork.art_page != page {
            self.library.library_offset = 0;
            self.draft = None;
            self.title.unavailable = None;
            self.library.history_remove = None;
        }
        self.artwork.art_page = page;
        self.artwork.art_suspended = page == Page::Player;
        if page != Page::Account {
            self.profile.password_revealed = false;
            self.profile.password.clear();
        }
        self.fetch_art(cx);
        if page == Page::Settings {
            self.update_cache_settings(None, cx);
        } else {
            self.preferences.confirm_cache_clear = false;
        }
    }
    pub fn render(&self, page: Page, viewport: f32, cx: &mut Context<AnimeView>) -> Div {
        if page == Page::Account {
            return self.account(cx);
        }
        let width = if self.title.selected.is_some()
            && matches!(page, Page::Catalog | Page::Favorites | Page::History)
        {
            viewport.min(1280.)
        } else {
            (viewport * 0.94).min(1550.)
        }
        .max(200.);
        let content = match page {
            Page::Catalog => {
                if let Some(t) = self.title.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.catalog_view(viewport, width, cx)
                }
            }
            Page::Favorites => {
                if let Some(t) = self.title.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.personal(true, width, cx)
                }
            }
            Page::History => {
                if let Some(t) = self.title.selected.as_ref() {
                    self.detail_view(t, viewport, cx)
                } else {
                    self.personal(false, width, cx)
                }
            }
            Page::Account => self.account(cx),
            Page::Settings => self.settings(cx),
            _ => div(),
        };
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .gap_4();
        if let Some(err) = self.error.as_ref() {
            body = body.child(note(err.clone()));
        }
        body.child(
            div()
                .id(
                    if self.title.selected.is_some()
                        && matches!(page, Page::Catalog | Page::Favorites | Page::History)
                    {
                        "detail-scroll"
                    } else {
                        page.name()
                    },
                )
                .flex()
                .flex_col()
                .w_full()
                .flex_1()
                .min_h_0()
                .items_center()
                .overflow_y_scroll()
                .when(
                    page == Page::Catalog && self.title.selected.is_none(),
                    |v| v.track_scroll(&self.catalog_scroll),
                )
                .child(content.w(px(width)).flex_shrink_0().pb_10()),
        )
    }
}
