use super::*;
use movex_desktop_core::player::{Phase, PlayerController, PlayerStateDto};

#[derive(Clone)]
pub enum Control {
    Tick,
    Wake,
    Frame(u64, Result<Option<Allocation>, String>),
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
    reading: bool,
    last_save: f64,
    last_input: std::time::Instant,
    pub open: bool,
    pub full: bool,
    pub name: String,
    pub episode: Option<usize>,
    pub streams: Streams,
    pub quality: usize,
    pub frame: Option<Allocation>,
    pub state: PlayerStateDto,
    pub failed: bool,
}
impl Default for Video {
    fn default() -> Self {
        Self {
            player: Arc::new(PlayerController::new()),
            generation: 0,
            order: 0,
            reading: false,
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
        }
    }
}
impl Video {
    fn reset(&mut self) {
        if self.open {
            let _ = self.player.stop(self.generation);
        }
        self.generation += 1;
        self.reading = false;
        self.last_save = 0.;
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
                self.player.init_surface()?;
                self.player
                    .load_url(url, self.generation, pos, paused, |_| {})
            });
        self.failed = result.is_err();
    }
    pub fn chrome(&self) -> bool {
        !self.ready()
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
        Key::Named(Named::Space) if !repeat => Control::Pause,
        Key::Named(Named::ArrowLeft) => Control::Skip(-10.),
        Key::Named(Named::ArrowRight) => Control::Skip(10.),
        Key::Character("f") if !repeat => Control::Fullscreen,
        _ => return Task::none(),
    };
    Task::done(Msg::Video(c))
}
impl App {
    pub fn episode(&self, i: usize) -> Option<&Episode> {
        self.tracks.get(self.track)?.episodes.get(i)
    }
    fn checkpoint(&mut self) -> Work {
        let Some(ep) = self.video.episode.and_then(|i| self.episode(i)) else {
            return Task::none();
        };
        let s = &self.video.state;
        if s.duration_sec <= 0. || s.position_sec <= 0. {
            return Task::none();
        }
        let patch = ep.patch(s.position_sec, s.duration_sec);
        self.video.last_save = s.position_sec;
        self.change(&self.selected.clone(), patch)
    }
    pub fn control(&mut self, c: Control) -> Work {
        use Control::*;
        let v = &mut self.video;
        if !matches!(c, Tick | Frame(..)) {
            v.last_input = std::time::Instant::now();
        }
        if matches!(c, Wake) {
            return Task::none();
        }
        v.order += 1;
        match c {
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
                v.streams.clear();
                let id = v.generation;
                return Task::batch([
                    save,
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
                    self.video.streams = streams;
                    self.video.start(0, pos, false)
                } else {
                    v.failed = true
                }
            }
            Quality(i) => v.start(i, v.state.position_sec, v.state.paused),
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
            Tick if v.open && !v.failed && !v.streams.is_empty() => {
                v.state = v.player.get_state();
                if v.state.phase == Phase::Error {
                    v.failed = true;
                    return self.checkpoint();
                }
                let mut tasks = vec![];
                if !v.reading {
                    v.reading = true;
                    let p = v.player.clone();
                    let id = v.generation;
                    let w = ((self.width as u32 / 32) * 32).clamp(640, 1920);
                    let h = w * 9 / 16;
                    tasks.push(
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    p.frame(w, h, false)
                                        .map(|opt| opt.map(|px| Handle::from_rgba(w, h, px)))
                                })
                                .await
                                .unwrap_or_else(|_| Err("frame".into()))
                            },
                            |r| r,
                        )
                        // Keep the previous frame alive until the renderer has uploaded its successor.
                        .then(move |frame| match frame {
                            Ok(Some(handle)) => {
                                iced::widget::image::allocate(handle).map(move |a| {
                                    Msg::Video(Frame(id, a.map(Some).map_err(|_| "frame".into())))
                                })
                            }
                            Ok(None) => Task::done(Msg::Video(Frame(id, Ok(None)))),
                            Err(e) => Task::done(Msg::Video(Frame(id, Err(e)))),
                        }),
                    )
                }
                if v.episode.is_some()
                    && ((v.state.position_sec - v.last_save).abs() >= 10.
                        || (v.state.eof_reached && v.last_save != v.state.position_sec))
                {
                    tasks.push(self.checkpoint())
                }
                return Task::batch(tasks);
            }
            Frame(id, result) if id == v.generation => {
                v.reading = false;
                match result {
                    Ok(Some(h)) => v.frame = Some(h),
                    Err(_) => v.failed = true,
                    _ => {}
                }
            }
            Pause if v.ready() => {
                if v.state.eof_reached {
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
                let _ = v.player.seek(
                    v.generation,
                    v.order,
                    pos.clamp(0., v.state.duration_sec),
                    false,
                );
            }
            Volume(vol) if v.ready() => {
                let _ = v.player.set_volume(vol);
            }
            Speed(speed) if v.ready() => {
                let _ = v.player.set_speed(speed);
            }
            _ => {}
        }
        Task::none()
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
