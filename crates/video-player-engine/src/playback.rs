use crate::{Result, Source, Timeline, VideoSink};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Status {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub ready: bool,
    pub buffered: f64,
    pub speed: f64,
    pub volume: f32,
    pub ended: bool,
    pub error: Option<String>,
}

struct State {
    status: Status,
    queue: Timeline,
    seek: Option<f64>,
    epoch: u64,
    cover: bool,
    eof: bool,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    cancel: Arc<AtomicBool>,
}

impl Shared {
    fn stop(&self) {
        let _guard = self.state.lock().unwrap();
        self.cancel.store(true, Ordering::Release);
        self.changed.notify_all();
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    fn fail(&self, error: String) {
        self.state.lock().unwrap().status.error = Some(error);
        self.changed.notify_all();
    }

    fn produce(&self, mut source: impl Source) -> Result<()> {
        let duration = source.duration();
        let mut batch = Timeline::default();
        let mut s = self.state.lock().unwrap();
        s.status.duration = duration;
        if duration > 0. && s.seek.is_some_and(|at| at >= duration) {
            let at = (duration - 0.1).max(0.);
            s.queue = Timeline::at(at);
            s.seek = Some(at);
        }
        while !self.stopped() {
            if s.seek.is_none() && (s.eof || s.queue.full()) {
                s = self.changed.wait(s).unwrap();
                continue;
            }
            let seek = s.seek.take();
            batch.position = s.queue.position;
            drop(s);
            if let Some(at) = seek {
                source.seek(at)?;
            }
            let more = source.pump(&mut batch)?;
            s = self.state.lock().unwrap();
            if s.seek.is_some() {
                batch = Timeline::default();
                continue;
            }
            s.queue.append(&mut batch);
            s.queue.check_limits()?;
            s.eof = !more;
            if !s.status.ready || !more {
                self.changed.notify_all();
            }
        }
        Ok(())
    }
}

/// A device calls render for stereo interleaved f32 samples at its hardware rate.
#[derive(Clone)]
pub struct AudioFeed(Arc<Shared>);
impl AudioFeed {
    pub fn render(&self, out: &mut [f32], rate: u32) {
        let Ok(mut s) = self.0.state.try_lock() else {
            out.fill(0.);
            return;
        };
        let status = &s.status;
        let pause = !status.ready || status.paused || self.0.stopped();
        let (volume, speed) = (status.volume, status.speed);
        s.queue.render(out, rate, pause, volume, speed);
        if !pause && !s.queue.full() {
            self.0.changed.notify_all();
        }
    }
    pub fn fail(&self, error: String) {
        self.0.fail(error);
    }
}

pub struct Player {
    shared: Arc<Shared>,
    output: Option<JoinHandle<()>>,
}

impl Player {
    /// Factories run on their own threads. Dropping the returned device stops audio.
    pub fn start<S: Source, A>(
        position: f64,
        paused: bool,
        open: impl FnOnce(Arc<AtomicBool>) -> Result<S> + Send + 'static,
        audio: impl FnOnce(AudioFeed) -> Result<A> + Send + 'static,
        mut sink: impl VideoSink + Send + 'static,
        mut report: impl FnMut(Status) + Send + 'static,
    ) -> Result<Self> {
        let position = position.max(0.);
        let shared = Arc::new(Shared {
            cancel: Arc::default(),
            changed: Condvar::new(),
            state: Mutex::new(State {
                status: Status {
                    position,
                    paused,
                    duration: 0.,
                    ready: false,
                    buffered: 0.,
                    speed: 1.,
                    volume: 1.,
                    ended: false,
                    error: None,
                },
                queue: Timeline::at(position),
                seek: (position > 0.).then_some(position),
                epoch: 0,
                cover: false,
                eof: false,
            }),
        });
        let io = shared.clone();
        let output = thread::Builder::new()
            .name("video-output".into())
            .spawn(move || {
                let device = audio(AudioFeed(io.clone()));
                if let Err(e) = &device {
                    io.fail(e.clone());
                }
                let mut last = None;
                let mut epoch = 0;
                let mut cover = false;
                let mut update = Instant::now();
                let mut previous = None;
                while !io.stopped() {
                    let mut s = io.state.lock().unwrap();
                    if s.epoch != epoch {
                        last = None;
                        epoch = s.epoch;
                    }
                    let next = s.queue.due(last.is_none());
                    let redraw = next.is_some() || cover != s.cover || sink.needs_redraw();
                    cover = s.cover;
                    if let Some(frame) = next {
                        last = Some(frame);
                        io.changed.notify_all();
                    }
                    if let Some(frame) = last.as_ref().filter(|_| redraw) {
                        drop(s);
                        let result = sink.present(frame, cover);
                        s = io.state.lock().unwrap();
                        if epoch != s.epoch {
                            continue;
                        }
                        match result {
                            Ok(()) => s.status.ready = true,
                            Err(e) => s.status.error = Some(e),
                        }
                    }
                    s.status.position = s.queue.position;
                    s.status.buffered = s.queue.buffered();
                    if s.eof && !s.status.ready {
                        s.status.error = Some("No video decoded".into());
                    } else if s.eof && s.queue.drained() && !s.status.paused {
                        if s.status.duration - s.status.position > 2. {
                            s.status.error = Some("Stream ended early".into());
                        } else {
                            s.status.ended = true;
                        }
                    }
                    let done = s.status.ended || s.status.error.is_some();
                    let flags = (
                        s.status.ready,
                        s.status.paused,
                        s.epoch,
                        s.status.buffered == 0.,
                    );
                    let delay = if s.status.paused || !s.status.ready {
                        100
                    } else {
                        8
                    };
                    if done || previous != Some(flags) || Instant::now() >= update {
                        let status = s.status.clone();
                        drop(s);
                        report(status);
                        if done {
                            break;
                        }
                        previous = Some(flags);
                        update = Instant::now() + Duration::from_millis(150);
                        s = io.state.lock().unwrap();
                    }
                    if !io.stopped() {
                        drop(
                            io.changed
                                .wait_timeout(s, Duration::from_millis(delay))
                                .unwrap(),
                        );
                    }
                }
                io.stop();
            })
            .map_err(|e| e.to_string())?;
        let player = Self {
            shared: shared.clone(),
            output: Some(output),
        };
        thread::Builder::new()
            .name("video-decode".into())
            .spawn(move || {
                if let Err(e) =
                    open(shared.cancel.clone()).and_then(|source| shared.produce(source))
                {
                    if !shared.stopped() {
                        shared.fail(e);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(player)
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.shared.state.lock().unwrap());
        self.shared.changed.notify_all();
    }
    pub fn pause(&self, paused: bool) {
        self.change(|s| s.status.paused = paused);
    }
    pub fn speed(&self, speed: f64) {
        self.change(|s| s.status.speed = speed.clamp(0.25, 4.));
    }
    pub fn volume(&self, gain: f32) {
        self.change(|s| s.status.volume = gain.clamp(0., 1.5));
    }
    pub fn cover(&self, value: bool) {
        self.change(|s| s.cover = value);
    }
    pub fn seek(&self, seconds: f64) {
        self.change(|s| {
            let limit = if s.status.duration > 0. {
                (s.status.duration - 0.1).max(0.)
            } else {
                f64::MAX
            };
            let at = seconds.clamp(0., limit);
            s.queue = Timeline::at(at);
            s.status.ready = false;
            s.seek = Some(at);
            s.eof = false;
            s.epoch += 1;
        });
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop();
        // Cancel network I/O asynchronously, but never paint after returning.
        if let Some(thread) = self.output.take() {
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}
