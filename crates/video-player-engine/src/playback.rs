use crate::{Result, Source, Timeline, VideoSink};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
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
    revision: u64,
    redraw: bool,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    cancel: Arc<AtomicBool>,
}

impl Shared {
    fn wake(&self, s: &mut State) {
        s.revision = s.revision.wrapping_add(1);
        self.changed.notify_all();
    }

    fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        self.cancel.store(true, Ordering::Release);
        self.wake(&mut s);
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    fn fail(&self, error: String) {
        let mut s = self.state.lock().unwrap();
        s.status.error = Some(error);
        self.wake(&mut s);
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
            if !s.status.ready || !more || (s.status.paused && s.queue.full()) {
                self.wake(&mut s);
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
            self.0.wake(&mut s);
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
                revision: 0,
                redraw: false,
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
                let mut previous_status: Option<Status> = None;
                while !io.stopped() {
                    let mut s = io.state.lock().unwrap();
                    if s.epoch != epoch {
                        last = None;
                        epoch = s.epoch;
                    }
                    let next = s.queue.due(last.is_none());
                    let redraw =
                        next.is_some() || cover != s.cover || s.redraw || sink.needs_redraw();
                    s.redraw = false;
                    cover = s.cover;
                    if let Some(frame) = next {
                        last = Some(frame);
                        io.wake(&mut s);
                    }
                    let mut recheck = false;
                    if let Some(frame) = last.as_ref().filter(|_| redraw) {
                        let revision = s.revision;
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
                        // A command or producer update may arrive while presenting.
                        recheck = s.revision != revision;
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
                        s.status.volume.to_bits(),
                        s.status.speed.to_bits(),
                    );
                    let idle = s.status.paused && s.status.ready;
                    let changed = previous != Some(flags)
                        || (idle && previous_status.as_ref() != Some(&s.status));
                    if done || changed || (!idle && Instant::now() >= update) {
                        let status = s.status.clone();
                        let revision = s.revision;
                        drop(s);
                        report(status.clone());
                        if done {
                            break;
                        }
                        previous = Some(flags);
                        previous_status = Some(status);
                        update = Instant::now() + Duration::from_millis(150);
                        s = io.state.lock().unwrap();
                        // Never fall asleep on a notification made during report().
                        if s.revision != revision {
                            continue;
                        }
                    }
                    if recheck {
                        continue;
                    }
                    if !io.stopped() {
                        let delay = if s.status.paused && s.status.ready {
                            sink.idle_poll_interval()
                        } else if s.status.paused || !s.status.ready {
                            Some(Duration::from_millis(100))
                        } else {
                            Some(Duration::from_millis(8))
                        };
                        if let Some(delay) = delay {
                            drop(io.changed.wait_timeout(s, delay).unwrap());
                        } else {
                            drop(io.changed.wait(s).unwrap());
                        }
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
        let mut s = self.shared.state.lock().unwrap();
        f(&mut s);
        self.shared.wake(&mut s);
    }
    /// Wake an event-driven video sink after a resize or surface invalidation.
    pub fn redraw(&self) {
        self.change(|s| s.redraw = true);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Audio, Video};
    use std::sync::{atomic::AtomicUsize, mpsc};

    struct OneFrame(f64);
    impl Source for OneFrame {
        fn duration(&self) -> f64 {
            20.
        }
        fn seek(&mut self, seconds: f64) -> Result<()> {
            self.0 = seconds;
            Ok(())
        }
        fn pump(&mut self, queue: &mut Timeline) -> Result<bool> {
            queue.push_audio(Audio {
                pts: self.0,
                rate: 4,
                samples: vec![(0., 0.); 4],
            })?;
            queue.push_video(Video {
                pts: self.0,
                width: 1,
                height: 1,
                stride: 4,
                pixels: Box::new(vec![0_u8; 4]),
            })?;
            Ok(false)
        }
    }

    struct EventSink(Arc<AtomicUsize>);
    impl VideoSink for EventSink {
        fn idle_poll_interval(&self) -> Option<Duration> {
            None
        }
        fn present(&mut self, _: &Video, _: bool) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn paused_event_sink_reports_only_changes_and_wakes_for_controls() {
        let presented = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel::<Status>();
        let player = Player::start(
            0.,
            true,
            |_| Ok(OneFrame(0.)),
            |_| Ok(()),
            EventSink(presented.clone()),
            move |status| {
                let _ = tx.send(status);
            },
        )
        .unwrap();
        let wait = |check: &dyn Fn(&Status) -> bool| {
            let end = Instant::now() + Duration::from_secs(3);
            loop {
                let status = rx
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .unwrap();
                assert!(status.error.is_none(), "{status:?}");
                if check(&status) {
                    return status;
                }
            }
        };
        wait(&|s| s.ready && s.paused);
        // Flush any startup reports, then require a genuinely quiet paused session.
        let quiet_deadline = Instant::now() + Duration::from_secs(3);
        while rx.recv_timeout(Duration::from_millis(100)).is_ok() {
            assert!(
                Instant::now() < quiet_deadline,
                "paused status did not settle"
            );
        }
        assert!(rx.recv_timeout(Duration::from_millis(350)).is_err());

        let count = presented.load(Ordering::SeqCst);
        player.redraw();
        let end = Instant::now() + Duration::from_secs(3);
        while presented.load(Ordering::SeqCst) == count && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(presented.load(Ordering::SeqCst) > count);
        player.volume(0.3);
        wait(&|s| s.paused && s.volume == 0.3);
        player.seek(5.);
        wait(&|s| s.ready && s.paused && s.position == 5.);
        player.speed(1.25);
        wait(&|s| s.ready && s.paused && s.position == 5. && s.speed == 1.25);
    }
}
