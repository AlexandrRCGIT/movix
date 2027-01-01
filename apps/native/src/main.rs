#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod focus;
mod model;
mod motion;
mod present;
mod timeline;
mod video;
mod view;
use iced::{
    keyboard,
    widget::{
        image::{Allocation, Handle},
        operation,
    },
    window, Size, Subscription, Task,
};
use model::*;
use movex_desktop_core::{
    accounts::{self, Action},
    catalog_sync as catalog,
    image_cache::{ImageCache, DEFAULT_CACHE_LIMIT_BYTES},
    torrent::{TorrentManager, TorrentSessionDto},
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use video::{Control, Video};

fn initial_size() -> Size {
    #[cfg(debug_assertions)]
    if std::env::var_os("MOVEX_COMPACT").is_some() {
        return Size::new(960., 640.);
    }
    Size::new(1280., 800.)
}
fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title("AnimeView")
        .default_font(view::FACE)
        .window(window::Settings {
            size: initial_size(),
            exit_on_close_request: false,
            min_size: Some(Size::new(960., 640.)),
            icon: window::icon::from_file_data(
                include_bytes!("../../desktop/src-tauri/icons/128x128.png"),
                None,
            )
            .ok(),
            ..Default::default()
        })
        .subscription(App::subscription)
        .theme(view::theme)
        .antialiasing(true)
        .run()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Catalog,
    Favorites,
    History,
    Account,
    Settings,
}
#[derive(Clone)]
enum Msg {
    Page(Page),
    Back,
    Resize(Size),
    Scale(f32),
    ReadScale,
    MotionFrame,
    ShowMenu(view::select::Menu, usize),
    MenuMove(usize),
    MenuQuery(String),
    Pick(Box<Msg>),
    CloseMenu,
    ReturnToMenu,
    Key(keyboard::Event),
    Language,
    Search(String),
    Layout,
    Slide(usize),
    Filters,
    Filter(usize, usize),
    Genre(String),
    GenreSearch(String),
    Reset,
    Offset(usize),
    Fetch(u64, usize),
    Sync(&'static str),
    Poll,
    Status(bool, Result<catalog::Status, String>),
    Results(u64, usize, Result<Value, String>),
    Art(String, Option<Allocation>),
    Open(Value, bool),
    Detail(u64, bool, Result<Value, String>),
    Track(usize),
    Find(String),
    Bookmark(Value),
    StatusChange(&'static str),
    Remove(String),
    User(String),
    Password(String),
    Register,
    Authenticate,
    Logout,
    SyncAccount,
    Merge(bool),
    Resolve(usize, bool),
    Profile(bool, Option<String>, Result<Value, String>),
    Cache(bool),
    Reveal,
    DataInfo,
    Saved(u64, Result<Value, String>),
    CacheDetails,
    CacheLimit(u64),
    AccountBackground(u64, Option<Handle>),
    Cleared(Result<(), String>),
    Dismiss,
    File,
    Local(Option<PathBuf>),
    Video(Control),
    Torrent(u64),
    Files(u64, Result<TorrentSessionDto, String>),
    TorrentFile(usize),
    Close,
}
// Do not include passwords, tokens or stream URLs in diagnostic output.
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::mem::discriminant(self).fmt(f)
    }
}
type Work = Task<Msg>;

enum Artwork {
    Loading,
    Ready(Allocation, std::time::Instant),
    Failed,
}

struct App {
    root: PathBuf,
    server: String,
    page: Page,
    menu: Option<view::select::Selection>,
    motion: motion::Motion,
    tab_motion: Option<(Page, std::time::Instant)>,
    en: bool,
    width: f32,
    height: f32,
    scale: f32,
    queries: [String; 3],
    offset: usize,
    slide: usize,
    list_mode: bool,
    genre_search: String,
    filters: Filters,
    expanded: bool,
    revision: u64,
    loading: bool,
    syncing: bool,
    status: catalog::Status,
    titles: Vec<Value>,
    meta: Value,
    images: HashMap<String, Artwork>,
    cache: Arc<ImageCache>,
    profile: Value,
    queue: VecDeque<(String, Action)>,
    busy: bool,
    closing: bool,
    username: String,
    password: String,
    register: bool,
    reveal: bool,
    data_info: bool,
    saved: Value,
    saved_revision: u64,
    cache_details: bool,
    background: Option<Handle>,
    previous: Page,
    selected: Value,
    detail: Value,
    opening: u64,
    tracks: Vec<Track>,
    track: usize,
    find: String,
    video: Video,
    error: Option<String>,
    torrent: Arc<TorrentManager>,
    files: Option<TorrentSessionDto>,
    torrent_loading: bool,
    clearing: bool,
    logo: Handle,
}
impl App {
    fn new() -> (Self, Work) {
        let root = std::env::var_os("MOVEX_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                directories::BaseDirs::new()
                    .expect("Missing application data directory")
                    .data_dir()
                    .join("app.movex.desktop")
            });
        let server =
            std::env::var("MOVEX_SERVER_URL").unwrap_or_else(|_| "https://anime-view.org".into());
        let server = catalog::address(&server).unwrap_or(server);
        let mut app = Self {
            cache: Arc::new(ImageCache::new(
                root.join("native-art"),
                std::fs::read_to_string(root.join("native-cache-limit"))
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .filter(|n| matches!(n, 209715200 | 524288000 | 1073741824))
                    .unwrap_or(DEFAULT_CACHE_LIMIT_BYTES),
                reqwest::Client::new(),
            )),
            torrent: Arc::new(TorrentManager::new(root.join("native-torrents"))),
            en: std::fs::read_to_string(root.join("native-locale")).is_ok_and(|s| s == "en"),
            video: Video::new(&root),
            root,
            server,
            page: Page::Catalog,
            menu: None,
            motion: Default::default(),
            tab_motion: None,
            width: initial_size().width,
            height: initial_size().height,
            scale: 1.,
            queries: Default::default(),
            offset: 0,
            slide: 0,
            list_mode: false,
            genre_search: String::new(),
            filters: Filters::default(),
            expanded: false,
            revision: 0,
            loading: false,
            syncing: false,
            status: Default::default(),
            titles: vec![],
            meta: Value::Null,
            images: HashMap::new(),
            profile: Value::Null,
            queue: VecDeque::new(),
            busy: false,
            closing: false,
            username: String::new(),
            password: String::new(),
            register: false,
            reveal: false,
            data_info: false,
            saved: Value::Null,
            saved_revision: 0,
            cache_details: false,
            background: None,
            previous: Page::Catalog,
            selected: Value::Null,
            detail: Value::Null,
            opening: 0,
            tracks: vec![],
            track: 0,
            find: String::new(),

            error: None,
            files: None,
            torrent_loading: false,
            clearing: false,
            logo: Handle::from_bytes(
                include_bytes!("../../desktop/src-tauri/icons/128x128.png").as_slice(),
            ),
        };
        let mut work = vec![
            app.update(Msg::Sync("auto")),
            app.update(Msg::Poll),
            app.account(Action::View),
        ];
        if let Some(path) = std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        {
            work.push(app.update(Msg::Local(Some(path))))
        }
        (app, Task::batch(work))
    }
    fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            window::open_events().map(|_| Msg::ReadScale),
            window::close_requests().map(|_| Msg::Close),
            window::resize_events().map(|(_, size)| Msg::Resize(size)),
            keyboard::listen().map(Msg::Key),
            iced::time::every(Duration::from_secs(1800)).map(|_| Msg::Sync("auto")),
        ];
        if self.tab_motion.is_some() || self.motion.active() {
            subs.push(window::frames().map(|_| Msg::MotionFrame))
        }
        if self.syncing {
            subs.push(iced::time::every(Duration::from_millis(450)).map(|_| Msg::Poll))
        }
        if let Some(interval) = self.video.tick_interval() {
            subs.push(iced::time::every(interval).map(|_| Msg::Video(Control::Tick)))
        }
        Subscription::batch(subs)
    }
    fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.en {
            en
        } else {
            ru
        }
    }
    fn query(&self) -> &str {
        self.queries
            .get(self.page as usize)
            .unwrap_or(&self.queries[0])
    }
    fn record(&self, id: &str) -> &Value {
        list(&self.profile["records"])
            .iter()
            .find(|r| r["title_id"] == id)
            .unwrap_or(&Value::Null)
    }
    fn owner(&self) -> String {
        self.profile["user"]["id"]
            .as_str()
            .unwrap_or("guest")
            .into()
    }
    fn account(&mut self, action: Action) -> Work {
        self.queue.push_back((self.owner(), action));
        self.drain()
    }
    fn drain(&mut self) -> Work {
        if self.busy {
            return Task::none();
        }
        let Some((owner, action)) = self.queue.pop_front() else {
            return Task::none();
        };
        self.busy = true;
        let bookmark = match &action {
            Action::Change { id, patch } if patch["favorite"] == true => Some(id.clone()),
            _ => None,
        };
        let sync = matches!(
            action,
            Action::Auth { .. }
                | Action::View
                | Action::Change { .. }
                | Action::Merge { .. }
                | Action::Resolve { .. }
        );
        Task::perform(
            accounts::profile(self.root.clone(), self.server.clone(), owner, action),
            move |r| Msg::Profile(sync, bookmark, r),
        )
    }
    fn change(&mut self, title: &Value, mut patch: Value) -> Work {
        patch["summary"] = compact(title);
        self.account(Action::Change {
            id: string(&title["id"]).into(),
            patch,
        })
    }
    fn refresh(&mut self, delay: bool) -> Work {
        self.revision += 1;
        self.loading = true;
        let rev = self.revision;
        if delay {
            Task::perform(
                async { tokio::time::sleep(Duration::from_millis(180)).await },
                move |_| Msg::Fetch(rev, 0),
            )
        } else {
            self.update(Msg::Fetch(rev, 0))
        }
    }
    fn resolve_saved(&mut self) -> Work {
        self.saved_revision += 1;
        let rev = self.saved_revision;
        let ids = list(&self.profile["records"])
            .iter()
            .filter_map(|r| r["title_id"].as_str().map(String::from))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            self.saved = Value::Null;
            return Task::none();
        }
        Task::perform(
            catalog::catalog_resolve(self.root.clone(), self.server.clone(), ids),
            move |r| Msg::Saved(rev, r),
        )
    }
    fn artwork(&mut self) -> Work {
        let mut tasks = vec![];
        let urls = self
            .titles
            .iter()
            .map(|t| string(&t["poster_url"]))
            .chain(
                self.saved
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values().take(80).map(|t| string(&t["poster_url"]))),
            )
            .chain([
                string(&self.selected["poster_url"]),
                string(&self.selected["backdrop"]),
            ])
            .chain(
                self.tracks
                    .get(self.track)
                    .into_iter()
                    .flat_map(|t| t.episodes.iter().take(36).map(|ep| ep.preview.as_str())),
            )
            .chain(
                list(&self.meta["featured"])
                    .iter()
                    .map(|t| string(&t["backdrop"])),
            );
        for url in urls.filter(|s| !s.is_empty()) {
            if self.images.contains_key(url)
                || !url.starts_with(&format!("{}/api/v1/media/", self.server))
            {
                continue;
            }
            let url = url.to_owned();
            self.images.insert(url.clone(), Artwork::Loading);
            let cache = self.cache.clone();
            tasks.push(
                Task::perform(
                    async move {
                        let mut bytes = None;
                        for attempt in 0..3 {
                            if attempt > 0 {
                                tokio::time::sleep(Duration::from_secs(attempt)).await
                            }
                            if let Ok((data, _)) = cache.get_or_fetch(&url).await {
                                bytes = Some(Handle::from_bytes(data));
                                break;
                            }
                        }
                        (url, bytes)
                    },
                    |result| result,
                )
                .then(|(url, h)| match h {
                    Some(handle) => iced::widget::image::allocate(handle)
                        .map(move |a| Msg::Art(url.clone(), a.ok())),
                    None => Task::done(Msg::Art(url, None)),
                }),
            )
        }
        Task::batch(tasks)
    }
    fn key(&self, k: keyboard::Event) -> Work {
        use keyboard::{key::Named, Key};
        let keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        } = k
        else {
            return Task::none();
        };
        match key.as_ref() {
            Key::Named(Named::Escape) if !repeat => Task::done(Msg::Back),
            Key::Named(Named::Tab) => {
                if modifiers.shift() {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                }
            }
            Key::Character("1" | "2" | "3" | "4" | "5")
                if modifiers.command() && !self.video.open =>
            {
                let page = match key.as_ref() {
                    Key::Character("1") => Page::Catalog,
                    Key::Character("2") => Page::Favorites,
                    Key::Character("3") => Page::History,
                    Key::Character("4") => Page::Account,
                    _ => Page::Settings,
                };
                Task::done(Msg::Page(page))
            }
            Key::Character("k") if modifiers.command() => operation::focus("search"),
            Key::Character("o") if modifiers.command() && !self.video.open => Task::done(Msg::File),
            k if self.video.open && !modifiers.command() && !modifiers.alt() => {
                video::shortcut(k, repeat)
            }
            _ => Task::none(),
        }
    }
    fn scroll_menu(index: usize) -> Work {
        operation::scroll_to(
            "select-list",
            operation::AbsoluteOffset {
                x: 0.,
                y: index.saturating_sub(3) as f32 * 34.,
            },
        )
    }
    fn update(&mut self, msg: Msg) -> Work {
        if matches!(
            msg,
            Msg::Page(_) | Msg::Resize(_) | Msg::Open(..) | Msg::Back
        ) {
            self.menu = None;
            self.motion.menu = Default::default();
        } else if matches!(msg, Msg::CloseMenu | Msg::Pick(_)) {
            self.motion.menu.to(false);
        }
        match msg {
            Msg::ShowMenu(kind, current) => {
                if self.menu.as_ref().is_some_and(|s| s.kind != kind) {
                    self.motion.menu = Default::default();
                }
                self.motion.menu.to(true);
                self.menu = Some(view::select::Selection {
                    kind,
                    current,
                    query: String::new(),
                });
                return Task::batch([
                    operation::focus("select-search"),
                    Self::scroll_menu(current),
                ]);
            }
            Msg::MenuQuery(q) => {
                if let Some(menu) = &mut self.menu {
                    menu.query = q;
                    menu.current = 0
                }
                return Self::scroll_menu(0);
            }
            Msg::MenuMove(i) => {
                if let Some(menu) = &mut self.menu {
                    menu.current = i
                }
                return Self::scroll_menu(i);
            }
            Msg::Pick(action) => return self.update(*action),
            Msg::ReturnToMenu => {
                if let Some(kind) = self.menu.as_ref().map(|m| m.kind) {
                    return Task::batch([self.update(Msg::CloseMenu), operation::focus(kind.id())]);
                }
            }
            Msg::CloseMenu => {
                if self.video.open {
                    return self.control(Control::Wake);
                }
            }
            Msg::Key(k) => return self.key(k),
            Msg::MotionFrame => {
                self.motion.finish_frame(std::time::Instant::now());
                if !self.motion.menu.visible() {
                    self.menu = None;
                }
                if self
                    .tab_motion
                    .is_some_and(|(_, time)| time.elapsed() >= Duration::from_millis(260))
                {
                    self.tab_motion = None
                }
            }
            Msg::Resize(size) => {
                self.width = size.width;
                self.height = size.height;
                return Task::batch([self.update(Msg::ReadScale), self.request_frame()]);
            }
            Msg::ReadScale => {
                return window::oldest()
                    .and_then(window::scale_factor)
                    .map(Msg::Scale)
            }
            Msg::Scale(scale) => {
                self.scale = scale;
                return self.request_frame();
            }
            Msg::Language => {
                self.en = !self.en;
                let _ = std::fs::write(self.root.join("native-locale"), self.tr("ru", "en"));
            }
            Msg::Page(Page::Account) if self.page != Page::Account => {
                let id = self.opening;
                self.previous = self.page;
                self.page = Page::Account;
                self.data_info = false;
                self.reveal = false;
                self.error = None;
                return Task::batch([
                    operation::focus("username"),
                    window::oldest()
                        .and_then(window::screenshot)
                        .then(move |shot| {
                            Task::perform(
                                async move {
                                    tokio::task::spawn_blocking(move || {
                                        let frame = image::RgbaImage::from_raw(
                                            shot.size.width,
                                            shot.size.height,
                                            shot.rgba.to_vec(),
                                        )?;
                                        let small = image::imageops::resize(
                                            &frame,
                                            (frame.width() / 12).max(1),
                                            (frame.height() / 12).max(1),
                                            image::imageops::FilterType::Nearest,
                                        );
                                        let blurred = image::imageops::blur(&small, 1.8);
                                        Some(Handle::from_rgba(
                                            blurred.width(),
                                            blurred.height(),
                                            blurred.into_raw(),
                                        ))
                                    })
                                    .await
                                    .ok()
                                    .flatten()
                                },
                                move |h| Msg::AccountBackground(id, h),
                            )
                        }),
                ]);
            }
            Msg::AccountBackground(id, h) if self.page == Page::Account && id == self.opening => {
                self.background = h
            }
            Msg::Reveal => self.reveal = !self.reveal,
            Msg::DataInfo => self.data_info = !self.data_info,
            Msg::CacheDetails => self.cache_details = !self.cache_details,
            Msg::CacheLimit(n) => {
                if let Err(e) = std::fs::write(self.root.join("native-cache-limit"), n.to_string())
                {
                    self.error = Some(e.to_string());
                    return Task::none();
                }
                self.cache = Arc::new(ImageCache::new(
                    self.root.join("native-art"),
                    n,
                    reqwest::Client::new(),
                ));
                let cache = self.cache.clone();
                return Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || cache.enforce_limit()).await;
                        Ok(())
                    },
                    Msg::Cleared,
                );
            }
            Msg::Page(Page::Account) => return Task::none(),
            Msg::Page(page) => {
                self.background = None;
                self.data_info = false;
                self.reveal = false;
                self.opening += 1;
                self.motion.detail_started = None;
                self.motion.detail_done = None;
                self.selected = Value::Null;
                self.detail = Value::Null;
                self.files = None;
                self.error = None;
                self.torrent_loading = false;
                self.tracks.clear();
                self.tab_motion =
                    (self.page != page && (page as usize) < 3 && (self.page as usize) < 3)
                        .then(|| (self.page, std::time::Instant::now()));
                self.page = page;
                self.password.clear();
                return operation::snap_to("main", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::Back if self.page == Page::Account && !self.video.open => {
                self.page = self.previous;
                self.password.clear();
                self.background = None;
                self.error = None;
                self.data_info = false;
                self.reveal = false;
            }
            Msg::Back if self.video.open && self.video.drawer.open => {
                return self.control(Control::Playlist)
            }
            Msg::Back if self.video.full => return self.control(Control::Fullscreen),
            Msg::Back if self.video.open => return self.control(Control::Stop),
            Msg::Back if !self.selected.is_null() => return self.update(Msg::Page(self.page)),
            Msg::Back if self.expanded && self.page == Page::Catalog => {
                return self.update(Msg::Filters)
            }
            Msg::Back => return self.update(Msg::Page(Page::Catalog)),
            Msg::Dismiss => self.error = None,
            Msg::Sync(mode) if !self.syncing => {
                self.syncing = true;
                self.error = None;
                return Task::perform(
                    catalog::catalog_sync(self.root.clone(), self.server.clone(), mode.into()),
                    |r| Msg::Status(true, r),
                );
            }
            Msg::Poll => {
                return Task::perform(
                    catalog::catalog_status(self.root.clone(), self.server.clone()),
                    |r| Msg::Status(false, r),
                )
            }
            Msg::Status(done, result) if self.syncing => {
                if done {
                    self.syncing = false
                }
                match result {
                    Ok(s) => {
                        let changed = self.status.revision != s.revision
                            || self.status.dataset_id != s.dataset_id;
                        self.status = s;
                        if self.status.revision.is_some()
                            && (changed || (done && self.meta.is_null()))
                        {
                            return Task::batch([self.resolve_saved(), self.refresh(false)]);
                        }
                    }
                    Err(e) => {
                        if done {
                            self.error = Some(e)
                        }
                    }
                }
            }
            Msg::Search(q) => {
                if !self.selected.is_null() || self.page == Page::Settings {
                    let _ = self.update(Msg::Page(Page::Catalog));
                }
                self.queries[self.page as usize] = q;
                if self.page == Page::Catalog {
                    return self.refresh(true);
                }
            }
            Msg::Slide(index) => {
                let len = list(&self.meta["featured"]).len();
                if index < len && index != self.slide % len {
                    self.motion.slide = Some((self.slide % len, std::time::Instant::now()));
                    self.slide = index;
                }
            }
            Msg::Layout => {
                self.list_mode = !self.list_mode;
                self.motion.layout.to(self.list_mode);
            }
            Msg::Filters => {
                self.expanded = !self.expanded;
                self.motion.filters.to(self.expanded);
            }
            Msg::Filter(i, v) => {
                self.filters.choices[i] = v;
                return self.refresh(false);
            }
            Msg::GenreSearch(s) => self.genre_search = s,
            Msg::Genre(name) => {
                let g = &mut self.filters.genres;
                if g.contains(&name) {
                    g.retain(|v| v != &name)
                } else {
                    g.push(name)
                }
                return self.refresh(false);
            }
            Msg::Reset => {
                self.genre_search.clear();
                self.filters = Filters::default();
                return self.update(Msg::Search(String::new()));
            }
            Msg::Offset(offset) => {
                self.revision += 1;
                return self.update(Msg::Fetch(self.revision, offset));
            }
            Msg::Fetch(rev, offset) if rev == self.revision => {
                self.loading = true;
                let mut req = self.filters.request(&self.queries[0], offset);
                if self.filters.choices[5] == 5 {
                    let mut weights = std::collections::BTreeMap::new();
                    for r in list(&self.profile["records"]) {
                        for genre in list(&r["summary"]["genres"])
                            .iter()
                            .filter_map(Value::as_str)
                        {
                            *weights.entry(genre).or_insert(0u32) +=
                                if r["favorite"] == true { 2 } else { 1 };
                        }
                    }
                    req["weights"] = json!(weights);
                }
                return Task::perform(
                    catalog::catalog_page(self.root.clone(), self.server.clone(), req),
                    move |r| Msg::Results(rev, offset, r),
                );
            }
            Msg::Results(rev, offset, result) if rev == self.revision => {
                self.loading = false;
                match result {
                    Ok(mut v) => {
                        let moved = self.offset != offset;
                        self.offset = offset;
                        self.titles.clear();
                        self.images.retain(|k, h| {
                            matches!(h, Artwork::Ready(..))
                                && (self.selected["poster_url"] == k.as_str()
                                    || list(&v["titles"])
                                        .iter()
                                        .any(|t| t["poster_url"] == k.as_str())
                                    || list(&v["featured"])
                                        .iter()
                                        .any(|t| t["backdrop"] == k.as_str()))
                        });
                        self.titles.extend(list(&v["titles"]).iter().cloned());
                        v["titles"] = Value::Null;
                        self.motion.slide = None;
                        self.meta = v;
                        let images = self.artwork();
                        if moved && self.page == Page::Catalog && self.selected.is_null() {
                            return Task::batch([
                                images,
                                operation::snap_to(
                                    "main",
                                    iced::widget::scrollable::RelativeOffset::START,
                                ),
                            ]);
                        }
                        return images;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Art(url, h) => {
                if let Some(slot) = self.images.get_mut(&url) {
                    *slot = match h {
                        Some(art) => Artwork::Ready(art, self.motion.artwork()),
                        None => Artwork::Failed,
                    };
                }
            }
            Msg::Open(t, resume) => {
                self.motion.detail_started = Some(std::time::Instant::now());
                self.motion.detail_done = None;
                self.opening += 1;
                let id = self.opening;
                self.images.retain(|url, _| {
                    self.titles.iter().any(|t| t["poster_url"] == url.as_str())
                        || list(&self.meta["featured"])
                            .iter()
                            .any(|t| t["backdrop"] == url.as_str())
                });
                self.selected = t;
                self.detail = Value::Null;
                self.find.clear();
                self.tracks.clear();
                self.track = 0;
                self.files = None;
                self.error = None;
                return Task::batch([
                    operation::snap_to("main", iced::widget::scrollable::RelativeOffset::START),
                    Task::perform(
                        catalog::catalog_title(
                            self.root.clone(),
                            self.server.clone(),
                            string(&self.selected["id"]).into(),
                        ),
                        move |r| Msg::Detail(id, resume, r),
                    ),
                ]);
            }
            Msg::Detail(id, resume, result) if id == self.opening => {
                self.motion.detail_done = Some(std::time::Instant::now());
                match result {
                    Ok(v) if !v.is_null() => {
                        self.tracks = tracks(&v, &self.server);
                        self.detail = v;
                        let p = &self.record(string(&self.selected["id"]))["progress"];
                        if let Some((idx, ep)) =
                            self.tracks.iter().enumerate().find_map(|(i, t)| {
                                t.episodes
                                    .iter()
                                    .position(|e| {
                                        e.label == number(&p["episode"])
                                            && e.season == number(&p["season"])
                                            && e.provider == p["provider"]
                                            && e.voice == p["voice"]
                                            && (e.provider == "kodik"
                                                || e.release == p["release_id"]
                                                || p["release_id"].is_null())
                                    })
                                    .map(|j| (i, j))
                            })
                        {
                            self.track = idx;
                            if resume {
                                return self.control(Control::Play(ep));
                            }
                        }
                        return self.artwork();
                    }
                    _ => self.error = Some("missing".into()),
                }
            }
            Msg::Track(i) => {
                self.track = i;
                self.find.clear();
                return self.artwork();
            }
            Msg::Find(q) => self.find = q,
            Msg::Bookmark(t) => {
                let favorite = self.record(string(&t["id"]))["favorite"] != true;
                return self.change(&t, json!({"favorite":favorite.then_some(true)}));
            }
            Msg::StatusChange(s) => {
                return self.change(
                    &self.selected.clone(),
                    json!({"status":(!s.is_empty()).then_some(s)}),
                )
            }
            Msg::Remove(id) => {
                let mut patch = json!({"progress":null,"watched":null});
                if let Some(r) = self.record(&id).as_object() {
                    for k in r.keys().filter(|k| k.starts_with("episode:")) {
                        patch[k] = Value::Null
                    }
                }
                return self.account(Action::Change { id, patch });
            }
            Msg::User(s) => self.username = s,
            Msg::Password(s) => self.password = s,
            Msg::Register => {
                self.reveal = false;
                self.register = !self.register;
                self.password.clear();
                self.error = None
            }
            Msg::Authenticate if !self.busy => {
                if self.username.trim().chars().count() < 3 || self.password.chars().count() < 6 {
                    self.error = Some("invalid".into());
                    return Task::none();
                }
                self.error = None;
                let password = std::mem::take(&mut self.password);
                return self.account(Action::Auth {
                    mode: if self.register { "register" } else { "login" }.into(),
                    username: self.username.trim().into(),
                    password,
                });
            }
            Msg::Logout => return self.account(Action::Logout),
            Msg::SyncAccount => return self.account(Action::Sync),
            Msg::Merge(accept) => return self.account(Action::Merge { accept }),
            Msg::Resolve(i, use_local) => {
                let c = &self.profile["conflicts"][i];
                return self.account(Action::Resolve {
                    id: string(&c["title_id"]).into(),
                    field: string(&c["field"]).into(),
                    use_local,
                });
            }
            Msg::Saved(rev, Ok(v)) if rev == self.saved_revision => {
                self.saved = v;
                return self.artwork();
            }
            Msg::Profile(sync, bookmark, r) => {
                self.busy = false;
                if self.closing && self.queue.is_empty() {
                    return iced::exit();
                }
                match r {
                    Ok(v) => {
                        if let Some(e) = v["error"].as_str() {
                            self.error = Some(e.into())
                        }
                        if self.profile["error"].as_str() == self.error.as_deref()
                            && v["error"].is_null()
                        {
                            self.error = None
                        }
                        self.profile = v;
                        if let Some(id) = bookmark {
                            if self.record(&id)["favorite"] == true {
                                self.motion.bookmark(id);
                            }
                        }
                        let art = self.resolve_saved();
                        if sync
                            && !self.profile["user"].is_null()
                            && self.profile["error"].is_null()
                            && self.queue.is_empty()
                        {
                            return Task::batch([art, self.account(Action::Sync)]);
                        }
                        return Task::batch([art, self.drain()]);
                    }
                    Err(e) => self.error = Some(e),
                }
                return self.drain();
            }
            Msg::Cache(torrent) => {
                self.clearing = true;
                let files = self.torrent.clone();
                let cache = self.cache.clone();
                return Task::perform(
                    async move {
                        if torrent {
                            files.clear_cache().await
                        } else {
                            cache.clear()
                        }
                    },
                    Msg::Cleared,
                );
            }
            Msg::Cleared(r) => {
                self.clearing = false;
                if let Err(e) = r {
                    self.error = Some(e)
                }
            }
            Msg::File => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("Video", &["mp4", "mkv", "webm", "mov", "avi", "m4v"])
                            .pick_file()
                            .await
                            .map(|p| p.path().to_owned())
                    },
                    Msg::Local,
                )
            }
            Msg::Local(Some(path)) => return self.control(Control::File(path)),
            Msg::Video(c) => return self.control(c),
            Msg::Torrent(id) => {
                let manager = self.torrent.clone();
                let generation = self.opening;
                self.torrent_loading = true;
                return Task::perform(
                    async move {
                        manager
                            .open_torrent(
                                &reqwest::Client::new(),
                                &format!("https://aniliberty.top/api/v1/anime/torrents/{id}/file"),
                                None,
                            )
                            .await
                    },
                    move |r| Msg::Files(generation, r),
                );
            }
            Msg::Files(id, r) if id == self.opening => {
                self.torrent_loading = false;
                match r {
                    Ok(files) => self.files = Some(files),
                    Err(_) => self.error = Some("source".into()),
                }
            }
            Msg::TorrentFile(i) => {
                if let Some(f) = self.files.as_ref().and_then(|s| s.files.get(i)) {
                    return self.control(Control::Direct(f.name.clone(), f.stream_url.clone()));
                }
            }
            Msg::Close => {
                if self.closing {
                    return iced::exit();
                }
                self.closing = true;
                let task = if self.video.open {
                    self.control(Control::Stop)
                } else {
                    Task::none()
                };
                if !self.busy {
                    return iced::exit();
                }
                return Task::batch([
                    task,
                    Task::perform(
                        async { tokio::time::sleep(Duration::from_secs(3)).await },
                        |_| Msg::Close,
                    ),
                ]);
            }
            _ => {}
        }
        Task::none()
    }
}
