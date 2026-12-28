#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod focus;
mod model;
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
    Profile(bool, Result<Value, String>),
    Cache(bool),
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
struct App {
    root: PathBuf,
    server: String,
    page: Page,
    en: bool,
    width: f32,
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
    images: HashMap<String, Option<Allocation>>,
    cache: Arc<ImageCache>,
    profile: Value,
    queue: VecDeque<(String, Action)>,
    busy: bool,
    closing: bool,
    username: String,
    password: String,
    register: bool,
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
                DEFAULT_CACHE_LIMIT_BYTES,
                reqwest::Client::new(),
            )),
            torrent: Arc::new(TorrentManager::new(root.join("native-torrents"))),
            en: std::fs::read_to_string(root.join("native-locale")).is_ok_and(|s| s == "en"),
            root,
            server,
            page: Page::Catalog,
            width: initial_size().width,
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
            selected: Value::Null,
            detail: Value::Null,
            opening: 0,
            tracks: vec![],
            track: 0,
            find: String::new(),
            video: Video::default(),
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
            window::close_requests().map(|_| Msg::Close),
            window::resize_events().map(|(_, size)| Msg::Resize(size)),
            keyboard::listen().map(Msg::Key),
            iced::time::every(Duration::from_secs(1800)).map(|_| Msg::Sync("auto")),
        ];
        if self.syncing {
            subs.push(iced::time::every(Duration::from_millis(450)).map(|_| Msg::Poll))
        }
        if self.video.open {
            subs.push(
                iced::time::every(Duration::from_millis(16)).map(|_| Msg::Video(Control::Tick)),
            )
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
        &self.queries[(self.page as usize).min(2)]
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
            move |r| Msg::Profile(sync, r),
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
    fn artwork(&mut self) -> Work {
        let mut tasks = vec![];
        let urls = self
            .titles
            .iter()
            .map(|t| string(&t["poster_url"]))
            .chain([string(&self.selected["poster_url"])])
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
            self.images.insert(url.clone(), None);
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
            k if self.video.open => video::shortcut(k, repeat),
            _ => Task::none(),
        }
    }
    fn update(&mut self, msg: Msg) -> Work {
        match msg {
            Msg::Key(k) => return self.key(k),
            Msg::Resize(size) => self.width = size.width,
            Msg::Language => {
                self.en = !self.en;
                let _ = std::fs::write(self.root.join("native-locale"), self.tr("ru", "en"));
            }
            Msg::Page(page) => {
                self.opening += 1;
                self.selected = Value::Null;
                self.detail = Value::Null;
                self.files = None;
                self.error = None;
                self.torrent_loading = false;
                self.page = page;
                self.password.clear();
                return operation::snap_to("main", iced::widget::scrollable::RelativeOffset::START);
            }
            Msg::Back if self.video.full => return self.control(Control::Fullscreen),
            Msg::Back if self.video.open => return self.control(Control::Stop),
            Msg::Back if !self.selected.is_null() => return self.update(Msg::Page(self.page)),
            Msg::Back if self.expanded && self.page == Page::Catalog => self.expanded = false,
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
                            return self.refresh(false);
                        }
                    }
                    Err(e) => {
                        if done {
                            self.error = Some(e)
                        }
                    }
                }
            }
            Msg::Search(q) if (self.page as usize) < 3 => {
                self.queries[self.page as usize] = q;
                if self.page == Page::Catalog {
                    return self.refresh(true);
                }
            }
            Msg::Slide(index) => self.slide = index,
            Msg::Layout => self.list_mode = !self.list_mode,
            Msg::Filters => self.expanded = !self.expanded,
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
                let req = self.filters.request(&self.queries[0], offset);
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
                            h.is_some()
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
                    *slot = h
                }
            }
            Msg::Open(t, resume) => {
                self.opening += 1;
                let id = self.opening;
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
            Msg::Detail(id, resume, result) if id == self.opening => match result {
                Ok(v) if !v.is_null() => {
                    self.tracks = tracks(&v);
                    self.detail = v;
                    let p = &self.record(string(&self.selected["id"]))["progress"];
                    if let Some((idx, ep)) = self.tracks.iter().enumerate().find_map(|(i, t)| {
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
                    }) {
                        self.track = idx;
                        if resume {
                            return self.control(Control::Play(ep));
                        }
                    }
                }
                _ => self.error = Some("missing".into()),
            },
            Msg::Track(i) => {
                self.track = i;
                self.find.clear()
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
            Msg::Profile(sync, r) => {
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
                        if sync
                            && !self.profile["user"].is_null()
                            && self.profile["error"].is_null()
                            && self.queue.is_empty()
                        {
                            return self.account(Action::Sync);
                        }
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
