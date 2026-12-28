use super::PlayerStateDto;
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Closed,
    Loading,
    Restoring,
    Waiting,
    Playing,
    Paused,
    Ended,
    Error,
}

pub struct Session {
    pub state: PlayerStateDto,
    pub resume: f64,
    pub started: Instant,
    pub loaded: bool,
    pub playback_ready: bool,
    pub released: bool,
    pub force: bool,
    pub seek_order: u64,
    pub pause_order: u64,
    pub dirty: bool,
    pub diagnostic: bool,
    pub last_log: Instant,
    adaptive: bool,
    threshold: f64,
    sample: (Instant, f64),
    fast_samples: u8,
    progress: Instant,
    high_water: f64,
}

impl Session {
    pub fn new(id: u64, resume: f64, paused: bool, adaptive: bool) -> Self {
        let now = Instant::now();
        let threshold = if adaptive { 3.0 } else { 10.0 };
        Self {
            state: PlayerStateDto {
                session_id: id,
                initialized: true,
                phase: Phase::Loading,
                paused,
                target_sec: threshold,
                ..Default::default()
            },
            resume,
            started: now,
            loaded: false,
            playback_ready: false,
            released: false,
            force: false,
            seek_order: 0,
            pause_order: 0,
            dirty: true,
            diagnostic: super::enabled("MOVEX_PLAYER_TRACE"),
            last_log: now,
            adaptive,
            threshold,
            sample: (now, 0.0),
            fast_samples: 0,
            progress: now,
            high_water: 0.0,
        }
    }

    pub fn reset_progress(&mut self, now: Instant) {
        self.sample = (now, 0.0);
        self.progress = now;
        self.high_water = 0.0;
        self.fast_samples = 0;
    }

    pub fn needs_tick(&self) -> bool {
        matches!(
            self.state.phase,
            Phase::Loading | Phase::Restoring | Phase::Waiting
        )
    }

    pub fn timed_out(&self, now: Instant) -> bool {
        self.needs_tick() && now.duration_since(self.progress) >= Duration::from_secs(15)
    }

    pub fn accepts_event(&self, session_id: u64) -> bool {
        session_id == self.state.session_id
            && !matches!(self.state.phase, Phase::Closed | Phase::Error)
    }

    pub fn accept_seek(&mut self, id: u64, order: u64) -> bool {
        if !self.accepts_event(id) || order <= self.seek_order {
            return false;
        }
        self.seek_order = order;
        true
    }

    pub fn transition(&mut self, phase: Phase) {
        if self.state.phase != phase {
            self.state.phase = phase;
            self.dirty = true;
        }
    }

    // Only evaluate samples from the restored position. After release mpv
    // owns rebuffering. Its wait option is adjusted for subsequent stalls.
    pub fn update(
        &mut self,
        now: Instant,
        cache: Option<f64>,
        eof_cache: bool,
        stalled: bool,
        eof: bool,
    ) {
        if eof {
            self.state.buffering = false;
            self.state.eof_reached = true;
            self.transition(Phase::Ended);
            return;
        }
        self.state.eof_reached = false;
        if stalled && !self.state.buffering && self.released {
            self.reset_progress(now);
            if self.adaptive {
                self.threshold = (self.threshold + 2.0).min(10.0);
            }
        }
        self.state.buffering = stalled && !self.state.paused;
        let seconds = cache.unwrap_or_default().max(0.0);
        self.state.cache_duration_sec = seconds;
        if seconds > self.high_water {
            self.progress = now;
            self.high_water = seconds;
        }
        let elapsed = now.duration_since(self.sample.0).as_secs_f64();
        if self.adaptive && !self.released && elapsed >= 0.15 && cache.is_some() {
            if seconds - self.sample.1 > elapsed * self.state.speed * 1.25 {
                self.fast_samples += 1;
                if self.fast_samples >= 2 {
                    self.threshold = (self.threshold - 1.0).max(1.0);
                }
            } else {
                self.fast_samples = 0;
                self.threshold = 3.0;
            }
            self.sample = (now, seconds);
        }
        let remaining = if self.state.duration_sec > 0.0 {
            (self.state.duration_sec - self.state.position_sec).max(0.0)
        } else {
            f64::INFINITY
        };
        self.state.target_sec = self.threshold.min((remaining - 0.5).max(0.0));
        self.released |=
            self.force || cache.is_none() || eof_cache || seconds >= self.state.target_sec;
        self.transition(if !self.released {
            Phase::Waiting
        } else if self.state.paused {
            Phase::Paused
        } else if stalled {
            Phase::Waiting
        } else {
            Phase::Playing
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        Session::new(1, 0.0, false, true)
    }
    #[test]
    fn fast_download_reduces_target_and_stalls_raise_it() {
        let mut s = session();
        for (i, target) in [3., 2., 1.].into_iter().enumerate() {
            s.update(
                s.started + Duration::from_millis(200 * (i as u64 + 1)),
                Some((i + 1) as f64 * 0.4),
                false,
                false,
                false,
            );
            assert_eq!(s.state.target_sec, target);
        }
        assert!(s.released);
        for i in 1..=6 {
            let t = s.started + Duration::from_secs(i);
            s.update(t, Some(0.), false, true, false);
            s.update(t, Some(1.), false, false, false);
        }
        assert_eq!(s.state.target_sec, 10.);
    }
    #[test]
    fn unknown_cache_defers_to_mpv() {
        let mut s = session();
        s.update(s.started, None, false, true, false);
        assert!(s.released && s.state.buffering);
    }
    #[test]
    fn short_tail_starts() {
        let mut s = session();
        s.state.duration_sec = 0.4;
        s.update(s.started, Some(0.4), true, false, false);
        assert!(s.released);
    }
    #[test]
    fn manual_pause_survives_buffer_fill() {
        let mut s = session();
        s.state.paused = true;
        s.update(s.started, Some(5.), false, false, false);
        assert_eq!(s.state.phase, Phase::Paused);
    }
    #[test]
    fn ignores_events_from_previous_or_closed_session() {
        let mut s = session();
        assert!(!s.accepts_event(0));
        assert!(s.accepts_event(1));
        s.transition(Phase::Closed);
        assert!(!s.accepts_event(1));
        let next = Session::new(2, 0., false, true);
        assert!(!next.accepts_event(1));
        assert!(next.accepts_event(2));
    }

    #[test]
    fn immediate_start_never_overrides_later_manual_pause() {
        let mut s = session();
        s.force = true;
        s.state.paused = true;
        s.update(s.started, Some(0.), false, false, false);
        assert_eq!(s.state.phase, Phase::Paused);
    }

    #[test]
    fn full_cache_starts_unknown_length_video() {
        let mut s = session();
        s.update(s.started, Some(0.7), true, false, false);
        assert_eq!(s.state.phase, Phase::Playing);
    }

    #[test]
    fn rejects_stale_commands() {
        let mut s = session();
        assert!(!s.accept_seek(0, 8));
        assert!(s.accept_seek(1, 4));
        assert!(!s.accept_seek(1, 3));
    }
    #[test]
    fn end_is_emitted_once() {
        let mut s = session();
        s.update(s.started, None, false, false, true);
        assert_eq!(s.state.phase, Phase::Ended);
        s.dirty = false;
        s.update(s.started, None, false, false, true);
        assert!(!s.dirty);
    }
    #[test]
    fn fixed_profile_retains_ten_seconds() {
        let mut s = Session::new(2, 0., false, false);
        s.update(s.started, Some(9.), false, false, false);
        assert!(!s.released);
        s.update(s.started, Some(10.), false, false, false);
        assert!(s.released);
    }
    #[test]
    fn timeout_tracks_progress() {
        let mut s = session();
        s.update(
            s.started + Duration::from_secs(10),
            Some(1.),
            false,
            false,
            false,
        );
        assert!(!s.timed_out(s.started + Duration::from_secs(15)));
        assert!(s.timed_out(s.started + Duration::from_secs(25)));
    }
}
