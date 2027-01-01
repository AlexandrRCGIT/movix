use super::*;
use crate::timeline::{Action as Cue, Chapters, Prefs, Timeline};
use movex_desktop_core::player::{Phase, PlayerController, PlayerStateDto};
use std::time::Instant;

pub const PRESETS: [&str; 5] = [
    "off",
    "mode_a_fast",
    "mode_b_fast",
    "mode_a_hq",
    "mode_c_hq",
];

fn shader_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?;
    let mut dirs = vec![
        beside.join("shaders/anime4k"),
        beside.join("../Resources/shaders/anime4k"),
    ];
    if cfg!(debug_assertions) || beside.parent().is_some_and(|p| p.ends_with("target")) {
        dirs.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../desktop/src-tauri/resources/shaders/anime4k"),
        );
    }
    dirs.into_iter().find(|p| p.is_dir())
}

#[derive(Clone, Copy)]
pub enum Setting {
    Autoplay,
    Opening,
    Ending,
}

#[derive(Clone)]
pub enum Control {
    Tick,
    Playlist,
    Query(String),
    Scrub(f64),
    CommitSeek,
    Voice(usize),
    Fit,
    Mute,
    Toggle(Setting),
    CancelNext,
    NextNow,
    SkipChapter,
    ChaptersLoaded(u64, Chapters),
    Preset(usize),
    Hint(usize),
    Wake,
    Frame(u64, Result<Handle, String>),
    Play(usize),
    Sources(u64, Result<Streams, String>),
    File(PathBuf),
    Direct(String, String),
    Quality(usize),
    Retry,
    Pause,
    Seek(f64),
    Skip(f64),
    Speed(f64),
    Volume(f64),
    Fullscreen,
    Stop,
    Step(i32),
}
pub struct Video {
    player: Arc<PlayerController>,
    generation: u64,
    order: u64,
    frame_request: u64,
    pending_frame: Option<iced::task::Handle>,
    last_save: f64,
    last_input: std::time::Instant,
    pub open: bool,
    pub full: bool,
    pub name: String,
    pub episode: Option<usize>,
    pub streams: Streams,
    pub quality: usize,
    pub frame: Option<Handle>,
    pub state: PlayerStateDto,
    pub failed: bool,
    pub prefs: Prefs,
    pub loading_since: Instant,
    pub drawer: motion::Spring,
    pub query: String,
    pub muted: bool,
    pub cover: bool,
    pub countdown: Option<u64>,
    pub skip: Option<(bool, f64)>,
    pub scrub: Option<f64>,
    pub notice: Option<String>,
    pub gpu: bool,
    pub preset: usize,
    pub output_height: u32,
    pub chapters: Chapters,
    timeline: Timeline,
    episode_token: u64,
    voice_resume: Option<(f64, bool)>,
    previous_volume: f64,
    force_redraw: bool,
    notice_since: Instant,
    shaders: Option<PathBuf>,
    preferred_quality: String,
}
impl Default for Video {
    fn default() -> Self {
        Self {
            player: Arc::new(PlayerController::new()),
            generation: 0,
            order: 0,
            frame_request: 0,
            pending_frame: None,
            last_save: 0.,
            last_input: std::time::Instant::now(),
            open: false,
            full: false,
            name: String::new(),
            episode: None,
            streams: vec![],
            quality: 0,
            frame: None,
            state: Default::default(),
            failed: false,
            prefs: Prefs::default(),
            loading_since: Instant::now(),
            drawer: Default::default(),
            query: String::new(),
            muted: false,
            cover: true,
            countdown: None,
            skip: None,
            scrub: None,
            notice: None,
            gpu: false,
            preset: 0,
            output_height: 0,
            chapters: Chapters::default(),
            timeline: Timeline::default(),
            episode_token: 0,
            voice_resume: None,
            previous_volume: 100.,
            force_redraw: false,
            notice_since: Instant::now(),
            shaders: shader_dir(),
            preferred_quality: String::new(),
        }
    }
}
impl Video {
    pub fn new(root: &std::path::Path) -> Self {
        let mut v = Self::default();
        if let Ok(bytes) = std::fs::read(root.join("native-playback.json")) {
            if let Ok(data) = serde_json::from_slice::<Value>(&bytes) {
                v.prefs.autoplay = data["autoplay"].as_bool().unwrap_or(v.prefs.autoplay);
                v.prefs.auto_opening = data["auto_opening"].as_bool().unwrap_or(false);
                v.prefs.auto_ending = data["auto_ending"].as_bool().unwrap_or(false);
                v.cover = data["cover"].as_bool().unwrap_or(true);
            }
        }
        v
    }
    fn persist(&self, root: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        let p = self.prefs;
        let data = json!({
            "autoplay": p.autoplay,
            "auto_opening": p.auto_opening,
            "auto_ending": p.auto_ending,
            "cover": self.cover,
        });
        std::fs::write(root.join("native-playback.json"), data.to_string())
    }
    fn notify(&mut self, message: &str) {
        self.notice = Some(message.to_owned());
        self.notice_since = Instant::now();
    }
    pub fn anime4k_available(&self) -> bool {
        self.gpu && self.shaders.is_some()
    }
    fn new_episode(&mut self, chapters: Chapters) {
        self.episode_token += 1;
        self.chapters = chapters;
        self.timeline = Timeline::default();
        self.voice_resume = None;
        self.drawer = Default::default();
        self.query.clear();
        self.notice = None;
    }
    fn reset(&mut self) {
        self.loading_since = Instant::now();
        self.pending_frame = None;
        if self.open {
            let _ = self.player.stop(self.generation);
        }
        self.generation += 1;
        self.frame_request += 1;
        self.last_save = 0.;
        self.last_input = Instant::now();
        self.skip = None;
        self.countdown = None;
        self.scrub = None;
        self.output_height = 0;
        self.failed = false;
        self.state = Default::default();
        self.frame = None;
    }
    fn start(&mut self, quality: usize, pos: f64, paused: bool) {
        self.reset();
        self.quality = quality;
        let result = self
            .streams
            .get(quality)
            .ok_or("media".to_string())
            .and_then(|(_, url)| {
                self.gpu = self.player.init_video_surface()?;
                if !self.gpu {
                    self.preset = 0;
                }
                self.player
                    .load_url(url, self.generation, pos, paused, |_| {})
            });
        self.failed = result.is_err();
    }
    pub fn tick_interval(&self) -> Option<Duration> {
        if !self.open {
            return None;
        }
        let loading = !self.failed && (self.frame.is_none() || self.state.buffering);
        if loading || (self.drawer.visible() && (!self.drawer.open || self.drawer.value() != 1.)) {
            return Some(Duration::from_millis(16));
        }
        if self.failed {
            return None;
        }
        // Frames update playback state directly. Keep a fallback for paused
        // seeks, controls, buffering transitions and the autoplay countdown.
        Some(Duration::from_millis(100))
    }
    pub fn chrome(&self) -> bool {
        self.drawer.visible()
            || self.scrub.is_some()
            || self.notice.is_some()
            || self.state.eof_reached
            || !self.ready()
            || self.state.paused
            || self.state.buffering
            || self.last_input.elapsed() < Duration::from_secs(3)
    }
    pub fn ready(&self) -> bool {
        !self.failed && self.state.video_ready && self.state.duration_sec > 0.
    }
}
pub fn shortcut(key: keyboard::Key<&str>, repeat: bool) -> Work {
    use keyboard::{key::Named, Key};
    let c = match key {
        Key::Character("m" | "M" | "ь" | "Ь") if !repeat => Control::Mute,
        Key::Named(Named::Space) | Key::Character("k" | "K" | "л" | "Л") if !repeat => {
            Control::Pause
        }
        Key::Named(Named::ArrowLeft) => Control::Skip(-10.),
        Key::Named(Named::ArrowRight) => Control::Skip(10.),
        Key::Character("f" | "F" | "а" | "А") if !repeat => Control::Fullscreen,
        _ => return Task::none(),
    };
    Task::done(Msg::Video(c))
}
impl App {
    pub fn episode(&self, i: usize) -> Option<&Episode> {
        self.tracks.get(self.track)?.episodes.get(i)
    }
    pub fn markers(&self) -> Vec<f32> {
        self.video.chapters.markers(self.video.state.duration_sec)
    }
    fn checkpoint(&mut self) -> Work {
        let Some(ep) = self.video.episode.and_then(|i| self.episode(i)) else {
            return Task::none();
        };
        let s = &self.video.state;
        let position = if s.eof_reached {
            s.duration_sec
        } else {
            s.position_sec
        };
        if s.duration_sec <= 0. || position <= 0. {
            return Task::none();
        }
        let patch = ep.patch(position, s.duration_sec);
        self.video.last_save = s.position_sec;
        self.change(&self.selected.clone(), patch)
    }
    // Keep at most one read in flight. Waiting for mpv must not wake Iced or
    // rebuild the controls. Resize and shader changes also redraw paused video.
    pub fn request_frame(&mut self) -> Work {
        let v = &mut self.video;
        if !v.open || v.failed || v.state.session_id != v.generation {
            return Task::none();
        }
        let (w, h) = render_size(
            self.width,
            self.height,
            self.scale,
            v.cover,
            v.gpu && v.preset != 0,
        );
        let force = std::mem::take(&mut v.force_redraw) || v.output_height != h;
        if v.pending_frame.is_some() && !force {
            return Task::none();
        }
        v.output_height = h;
        v.frame_request += 1;
        let id = v.frame_request;
        let player = v.player.clone();
        let (task, cancel) = Task::perform(next_frame(player, w, h, force, v.gpu), move |result| {
            Msg::Video(Control::Frame(id, result))
        })
        .abortable();
        v.pending_frame = Some(cancel.abort_on_drop());
        task
    }

    pub fn control(&mut self, c: Control) -> Work {
        use Control::*;
        let has_next = self
            .video
            .episode
            .is_some_and(|i| self.episode(i + 1).is_some());
        let v = &mut self.video;
        if !matches!(c, Tick | Frame(..) | ChaptersLoaded(..)) {
            v.last_input = std::time::Instant::now();
        }
        if matches!(c, Tick) {
            v.drawer.finish(Instant::now());
        }
        if matches!(c, Wake) {
            return Task::none();
        }
        v.order += 1;
        let refresh = matches!(c, Fit | Preset(_));
        match c {
            Playlist if v.episode.is_some() => {
                v.drawer.to(!v.drawer.open);
                if v.drawer.open {
                    v.query.clear();
                    let y = v.episode.unwrap_or(0).saturating_sub(2) as f32 * 48.;
                    return Task::batch([
                        operation::focus("search"),
                        operation::scroll_to(
                            "player-episodes",
                            operation::AbsoluteOffset { x: 0., y },
                        ),
                    ]);
                }
            }
            Query(q) => {
                v.query = q;
                return operation::snap_to(
                    "player-episodes",
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Scrub(pos) if v.ready() => v.scrub = Some(pos.clamp(0., v.state.duration_sec)),
            CommitSeek => {
                if let Some(pos) = v.scrub.take() {
                    return self.control(Seek(pos));
                }
            }
            Voice(index) => {
                let Some(old) = self.video.episode.and_then(|i| self.episode(i)) else {
                    return Task::none();
                };
                let Some(target) = self.tracks.get(index).and_then(|t| {
                    t.episodes
                        .iter()
                        .position(|e| e.label == old.label && e.season == old.season)
                }) else {
                    return Task::none();
                };
                if self.track == index {
                    return Task::none();
                }
                let save = self.checkpoint();
                let resume = (self.video.state.position_sec, self.video.state.paused);
                self.video.episode = None;
                self.track = index;
                let start = self.control(Play(target));
                self.video.voice_resume = Some(resume);
                return Task::batch([save, start, self.artwork()]);
            }
            Toggle(_) | Fit => {
                match c {
                    Toggle(Setting::Autoplay) => {
                        v.prefs.autoplay = !v.prefs.autoplay;
                        if !v.prefs.autoplay {
                            v.timeline.cancel();
                            v.countdown = None
                        }
                    }
                    Toggle(Setting::Opening) => v.prefs.auto_opening = !v.prefs.auto_opening,
                    Toggle(Setting::Ending) => v.prefs.auto_ending = !v.prefs.auto_ending,
                    Fit => v.cover = !v.cover,
                    _ => unreachable!(),
                }
                if let Toggle(setting) = c {
                    let on = match setting {
                        Setting::Autoplay => v.prefs.autoplay,
                        Setting::Opening => v.prefs.auto_opening,
                        Setting::Ending => v.prefs.auto_ending,
                    };
                    self.motion.toggle(setting, on);
                }
                if v.persist(&self.root).is_err() {
                    if v.open {
                        v.notify(if self.en {
                            "Could not save playback settings"
                        } else {
                            "Не удалось сохранить настройки"
                        })
                    } else {
                        self.error = Some("preferences".into())
                    }
                }
            }
            Mute => {
                if v.muted || v.state.volume == 0. {
                    return self.control(Volume(self.video.previous_volume));
                }
                v.previous_volume = v.state.volume;
                return self.control(Volume(0.));
            }
            Hint(i) => {
                if let Some(menu) = &mut self.menu {
                    if menu.kind == view::select::Menu::Upscale {
                        menu.current = i
                    }
                }
            }
            Preset(i) if i < PRESETS.len() => {
                if v.player
                    .set_anime4k(PRESETS[i], v.shaders.as_deref())
                    .is_ok()
                {
                    v.preset = i;
                    v.force_redraw = true;
                    v.notice = None;
                } else {
                    v.notify(if self.en {
                        "Could not apply Anime4K. Check GPU support and shaders."
                    } else {
                        "Не удалось применить Anime4K. Проверьте поддержку GPU и файлы шейдеров."
                    })
                }
            }
            CancelNext => {
                v.timeline.cancel();
                v.countdown = None
            }
            NextNow if has_next => return self.control(Step(1)),
            SkipChapter => {
                if let Some((_, end)) = v.skip {
                    return self.control(Seek(end));
                }
            }
            ChaptersLoaded(token, chapters) if token == v.episode_token => v.chapters = chapters,
            File(path) => {
                return self.control(Direct(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                    path.to_string_lossy().into(),
                ))
            }
            Direct(name, url) => {
                v.new_episode(Chapters::default());
                v.open = true;
                v.episode = None;
                v.name = name;
                v.streams = vec![(String::new(), url)];
                v.start(0, 0., false);
            }
            Play(i) => {
                let Some(ep) = self.episode(i).cloned() else {
                    return Task::none();
                };
                let save = self.checkpoint();
                let name = format!(
                    "{}   ·   {} {}",
                    string(&self.selected["title_ru"]),
                    self.tr("Серия", "Episode"),
                    ep.label
                );
                let v = &mut self.video;
                v.reset();
                v.open = true;
                v.episode = Some(i);
                v.name = name;
                v.new_episode(ep.chapters);
                let token = v.episode_token;
                v.streams.clear();
                let id = v.generation;
                return Task::batch([
                    save,
                    Task::perform(episode_chapters(ep.clone()), move |ch| {
                        Msg::Video(ChaptersLoaded(token, ch))
                    }),
                    Task::perform(
                        async_timeout(self.root.clone(), self.server.clone(), ep),
                        move |r| Msg::Video(Sources(id, r)),
                    ),
                ]);
            }
            Sources(id, result) if v.generation == id && v.open => {
                if let Ok(streams) = result {
                    let pos = v
                        .episode
                        .and_then(|i| self.episode(i))
                        .map(|e| e.resume(self.record(string(&self.selected["id"]))))
                        .unwrap_or_default();
                    let v = &mut self.video;
                    let quality = streams
                        .iter()
                        .position(|(q, _)| q == &v.preferred_quality)
                        .unwrap_or(0);
                    v.streams = streams;
                    let (pos, paused) = v.voice_resume.take().unwrap_or((pos, false));
                    v.start(quality, pos, paused)
                } else {
                    v.failed = true
                }
            }
            Quality(i) if i < v.streams.len() => {
                v.preferred_quality = v.streams[i].0.clone();
                v.start(i, v.state.position_sec, v.state.paused)
            }
            Retry => {
                if let Some(i) = v.episode {
                    return Task::done(Msg::Video(Play(i)));
                } else {
                    v.start(0, 0., false)
                }
            }
            Stop => {
                let save = self.checkpoint();
                let v = &mut self.video;
                v.reset();
                v.new_episode(Chapters::default());
                self.menu = None;
                self.motion.menu = Default::default();
                v.open = false;
                v.episode = None;
                v.streams.clear();
                if v.full {
                    v.full = false;
                    return Task::batch([save, mode(false)]);
                }
                return save;
            }
            Step(n) => {
                if let Some(i) = v.episode.and_then(|i| i.checked_add_signed(n as isize)) {
                    return self.control(Play(i));
                }
            }
            Fullscreen => {
                v.full = !v.full;
                return mode(v.full);
            }
            Tick | Frame(..) if v.open && !v.failed && !v.streams.is_empty() => {
                if let Frame(id, result) = c {
                    if id != v.frame_request {
                        return Task::none();
                    }
                    v.pending_frame = None;
                    let Ok(handle) = result else {
                        v.failed = true;
                        return Task::none();
                    };
                    v.frame = Some(handle);
                }
                v.state = v.player.get_state();
                if v.notice.is_some() && v.notice_since.elapsed() > Duration::from_secs(5) {
                    v.notice = None;
                }
                if v.state.session_id != v.generation {
                    return Task::none();
                }
                if v.state.phase == Phase::Error {
                    v.failed = true;
                    v.pending_frame = None;
                    return self.checkpoint();
                }
                if v.episode.is_some() && v.scrub.is_none() {
                    let now = Instant::now();
                    let cue = v
                        .timeline
                        .tick(now, v.prefs, v.chapters, &v.state, has_next);
                    v.countdown = v.timeline.countdown(now);
                    v.skip = if v.ready() {
                        v.chapters.skip(v.state.position_sec, v.state.duration_sec)
                    } else {
                        None
                    };
                    match cue {
                        Some(Cue::Next) => return self.control(Step(1)),
                        Some(Cue::Seek(to)) => {
                            let _ = v.player.seek(v.generation, v.order, to, false);
                        }
                        None => {}
                    }
                }
                let save = v.episode.is_some()
                    && ((v.state.position_sec - v.last_save).abs() >= 10.
                        || (v.state.eof_reached && v.last_save != v.state.position_sec));
                let frame = self.request_frame();
                return if save {
                    Task::batch([frame, self.checkpoint()])
                } else {
                    frame
                };
            }
            Pause if v.ready() => {
                if v.state.eof_reached {
                    v.timeline = Timeline::default();
                    v.start(v.quality, 0., false)
                } else {
                    let _ = v.player.set_pause(v.generation, v.order, !v.state.paused);
                    return self.checkpoint();
                }
            }
            Skip(delta) if v.ready() => {
                return Task::done(Msg::Video(Seek(v.state.position_sec + delta)))
            }
            Seek(pos) if v.ready() => {
                v.timeline.user_seek(v.chapters, pos);
                v.countdown = None;
                v.skip = None;
                let _ = v.player.seek(
                    v.generation,
                    v.order,
                    pos.clamp(0., v.state.duration_sec),
                    false,
                );
            }
            Volume(vol) if v.ready() => {
                if v.player.set_volume(vol).is_ok() {
                    v.muted = vol == 0.;
                    if vol > 0. {
                        v.previous_volume = vol;
                    }
                }
            }
            Speed(speed) if v.ready() => {
                let _ = v.player.set_speed(speed);
            }
            _ => {}
        }
        if refresh {
            return self.request_frame();
        }
        Task::none()
    }
}
async fn next_frame(
    player: Arc<PlayerController>,
    width: u32,
    height: u32,
    mut force: bool,
    gpu: bool,
) -> Result<Handle, String> {
    loop {
        if !force {
            player.wait_for_frame().await;
        }
        let source = player.clone();
        let pixels = tokio::task::spawn_blocking(move || source.frame_rgba(width, height, force))
            .await
            .map_err(|e| e.to_string())??;
        if let Some(pixels) = pixels {
            let bytes = iced::advanced::graphics::core::Bytes::from_owner(pixels);
            return Ok(Handle::from_rgba(width, height, bytes));
        }
        force = false;
        // The software surface has no frame callback and returns immediately.
        if !gpu {
            tokio::time::sleep(Duration::from_millis(8)).await;
        }
    }
}

async fn async_timeout(root: PathBuf, server: String, ep: Episode) -> Result<Streams, String> {
    tokio::time::timeout(Duration::from_secs(30), resolve(root, server, ep))
        .await
        .map_err(|_| "timeout".to_string())?
}
fn mode(full: bool) -> Work {
    window::oldest().and_then(move |id| {
        window::set_mode(
            id,
            if full {
                window::Mode::Fullscreen
            } else {
                window::Mode::Windowed
            },
        )
    })
}

// Preserve the 16:9 compositing surface. Use physical pixels for GPU upscaling.
pub(crate) fn render_size(
    width: f32,
    height: f32,
    scale: f32,
    cover: bool,
    enhanced: bool,
) -> (u32, u32) {
    let by_height = height * 16. / 9.;
    let logical = if cover {
        width.max(by_height)
    } else {
        width.min(by_height)
    };
    let target = if enhanced { logical * scale } else { logical };
    let w = ((target / 32.).round() as u32 * 32).clamp(640, if enhanced { 3840 } else { 1920 });
    (w, w * 9 / 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires libmpv, OpenGL and MOVEX_TEST_VIDEO (moving silent clip, 5s+)"]
    async fn decoded_frames_arrive_without_ui_polling() {
        let path = std::env::var("MOVEX_TEST_VIDEO").unwrap();
        let player = Arc::new(PlayerController::new());
        assert!(player.init_video_surface().unwrap());
        player.load_url(&path, 1, 0., false, |_| {}).unwrap();
        tokio::time::timeout(Duration::from_secs(12), async {
            let frame = |force| next_frame(player.clone(), 640, 360, force, true);
            let first = frame(true).await.unwrap();
            let Handle::Rgba {
                pixels: initial, ..
            } = first
            else {
                panic!()
            };
            let mut changed = 0;
            while changed < 12 {
                let Handle::Rgba { pixels, .. } = frame(false).await.unwrap() else {
                    panic!()
                };
                assert_eq!(pixels.len(), 640 * 360 * 4);
                if pixels != initial {
                    changed += 1;
                }
            }
            player.set_pause(1, 1, true).unwrap();
            let resized = next_frame(player.clone(), 320, 180, true, true)
                .await
                .unwrap();
            assert!(matches!(
                resized,
                Handle::Rgba {
                    width: 320,
                    height: 180,
                    ..
                }
            ));
            player.set_pause(1, 2, false).unwrap();
            frame(false).await.unwrap();
        })
        .await
        .expect("missed frame notification");
        player.stop(1).unwrap();
    }

    #[test]
    fn playback_options_survive_restart_independently() {
        let root = std::env::temp_dir().join(format!(
            "movex-prefs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut v = Video::new(&root);
        assert!(v.prefs.autoplay && !v.prefs.auto_opening && !v.prefs.auto_ending);
        for bits in 0..8 {
            v.prefs.autoplay = bits & 1 != 0;
            v.prefs.auto_opening = bits & 2 != 0;
            v.prefs.auto_ending = bits & 4 != 0;
            v.persist(&root).unwrap();
            let saved = Video::new(&root).prefs;
            assert_eq!(saved.autoplay, v.prefs.autoplay);
            assert_eq!(saved.auto_opening, v.prefs.auto_opening);
            assert_eq!(saved.auto_ending, v.prefs.auto_ending);
        }
        std::fs::remove_file(root.join("native-playback.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn physical_render_size_respects_crop_and_limits() {
        assert_eq!(render_size(1280., 900., 2., false, true), (2560, 1440));
        assert_eq!(render_size(1280., 900., 2., true, true), (3200, 1800));
        assert_eq!(render_size(4096., 2304., 2., true, true), (3840, 2160));
        assert_eq!(render_size(4096., 2304., 2., true, false), (1920, 1080));
    }
}
