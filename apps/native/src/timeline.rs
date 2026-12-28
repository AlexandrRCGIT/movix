use movex_desktop_core::player::{Phase, PlayerStateDto};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chapter {
    start: Option<f64>,
    end: Option<f64>,
}

impl Chapter {
    pub fn new(start: Option<f64>, end: Option<f64>) -> Self {
        let start = start.filter(|s| s.is_finite() && *s >= 0.);
        let end = end.filter(|s| s.is_finite() && *s > 0.);
        if start.zip(end).is_some_and(|(start, end)| start >= end) {
            Self::default()
        } else {
            Self { start, end }
        }
    }

    pub fn complete(self) -> bool {
        self.start.is_some() && self.end.is_some()
    }

    pub fn fill_missing(self, other: Self) -> Self {
        let combined = Self::new(self.start.or(other.start), self.end.or(other.end));
        if combined == Self::default() {
            self
        } else {
            combined
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chapters {
    pub opening: Chapter,
    pub ending: Chapter,
}

impl Chapters {
    pub fn complete(self) -> bool {
        self.opening.complete() && self.ending.complete()
    }

    pub fn markers(self, duration: f64) -> Vec<f32> {
        if !duration.is_finite() || duration <= 0. {
            return vec![];
        }
        [self.opening.end, self.ending.start]
            .into_iter()
            .flatten()
            .filter(|&seconds| seconds <= duration)
            .map(|seconds| (seconds / duration) as f32)
            .collect()
    }

    pub fn skip(self, position: f64, duration: f64) -> Option<(bool, f64)> {
        if !duration.is_finite() || duration <= 0. {
            return None;
        }
        [(true, self.opening), (false, self.ending)]
            .into_iter()
            .find_map(|(opening, range)| {
                let (start, end) = (range.start?, range.end?.min(duration));
                (position >= start && position < end - 1.).then_some((opening, end))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub autoplay: bool,
    pub auto_opening: bool,
    pub auto_ending: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            autoplay: true,
            auto_opening: false,
            auto_ending: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Seek(f64),
    Next,
}

#[derive(Default)]
pub struct Timeline {
    opening_seen: bool,
    ending_seen: bool,
    last_position: f64,
    eof_seen: bool,
    deadline: Option<Instant>,
}

impl Timeline {
    pub fn tick(
        &mut self,
        now: Instant,
        prefs: Prefs,
        chapters: Chapters,
        state: &PlayerStateDto,
        has_next: bool,
    ) -> Option<Action> {
        if state.eof_reached || state.phase == Phase::Ended {
            if !has_next || !prefs.autoplay {
                self.deadline = None;
            } else if !self.eof_seen {
                self.deadline = Some(now + Duration::from_secs(5));
            }
            self.eof_seen = true;
            if self.deadline.is_some_and(|end| now >= end) {
                self.deadline = None;
                return Some(Action::Next);
            }
            return None;
        }
        self.deadline = None;
        if !matches!(state.phase, Phase::Playing | Phase::Paused) || !state.video_ready {
            return None;
        }
        self.eof_seen = false;
        self.last_position = state.position_sec;
        if state.phase != Phase::Playing || state.buffering || state.paused {
            return None;
        }
        let (opening, target) = chapters.skip(state.position_sec, state.duration_sec)?;
        let (seen, enabled) = if opening {
            (&mut self.opening_seen, prefs.auto_opening)
        } else {
            (&mut self.ending_seen, prefs.auto_ending)
        };
        if !enabled || *seen {
            return None;
        }
        *seen = true;
        Some(Action::Seek(target))
    }

    pub fn countdown(&self, now: Instant) -> Option<u64> {
        self.deadline.map(|end| {
            let time = end.saturating_duration_since(now);
            time.as_secs() + u64::from(time.subsec_nanos() > 0)
        })
    }

    pub fn cancel(&mut self) {
        self.deadline = None;
        self.eof_seen = true;
    }

    pub fn user_seek(&mut self, chapters: Chapters, to: f64) {
        self.deadline = None;
        // Honor an explicit rewind into or before a previously reached chapter.
        // Old positions from the asynchronous native seek must not skip it again.
        let reached = self.last_position.max(to);
        self.opening_seen |= chapters.opening.start.is_some_and(|start| reached >= start);
        self.ending_seen |= chapters.ending.start.is_some_and(|start| reached >= start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapters() -> Chapters {
        Chapters {
            opening: Chapter::new(Some(0.), Some(90.)),
            ending: Chapter::new(Some(900.), Some(980.)),
        }
    }

    fn playing(position_sec: f64) -> PlayerStateDto {
        PlayerStateDto {
            phase: Phase::Playing,
            paused: false,
            video_ready: true,
            position_sec,
            duration_sec: 1000.,
            ..Default::default()
        }
    }

    fn ended() -> PlayerStateDto {
        PlayerStateDto {
            phase: Phase::Ended,
            eof_reached: true,
            ..playing(1000.)
        }
    }

    #[test]
    fn countdown_fires_once_after_five_seconds_at_eof() {
        let mut timeline = Timeline::default();
        let now = Instant::now();
        let tick = |timeline: &mut Timeline, ms| {
            timeline.tick(
                now + Duration::from_millis(ms),
                Prefs::default(),
                chapters(),
                &ended(),
                true,
            )
        };
        assert_eq!(tick(&mut timeline, 0), None);
        assert_eq!(timeline.countdown(now), Some(5));
        assert_eq!(tick(&mut timeline, 4999), None);
        assert_eq!(
            timeline.countdown(now + Duration::from_millis(4999)),
            Some(1)
        );
        assert_eq!(tick(&mut timeline, 5000), Some(Action::Next));
        assert_eq!(tick(&mut timeline, 11000), None);
        assert_eq!(timeline.countdown(now), None);
    }

    #[test]
    fn cancellation_survives_repeated_eof_samples_and_a_replay_can_rearm_it() {
        let mut timeline = Timeline::default();
        let now = Instant::now();
        let prefs = Prefs::default();
        for (autoplay, has_next) in [(true, false), (false, true)] {
            let mut off = Timeline::default();
            let prefs = Prefs { autoplay, ..prefs };
            assert_eq!(off.tick(now, prefs, chapters(), &ended(), has_next), None);
            assert_eq!(off.countdown(now), None);
        }
        timeline.tick(now, prefs, chapters(), &ended(), true);
        timeline.cancel();
        let later = now + Duration::from_secs(8);
        assert_eq!(
            timeline.tick(later, prefs, chapters(), &ended(), true),
            None
        );
        assert_eq!(timeline.countdown(later), None);
        timeline.tick(later, prefs, chapters(), &playing(100.), true);
        timeline.tick(later, prefs, chapters(), &ended(), true);
        assert_eq!(timeline.countdown(later), Some(5));
        let off = Prefs {
            autoplay: false,
            ..prefs
        };
        timeline.tick(later, off, chapters(), &ended(), true);
        assert_eq!(timeline.countdown(later), None);
    }

    #[test]
    fn skip_preferences_are_independent_and_rewinds_remain_manual() {
        let now = Instant::now();
        let c = chapters();
        assert_eq!(c.skip(0., 1000.), Some((true, 90.)));
        assert_eq!(c.skip(89.5, 1000.), None);
        assert_eq!(c.skip(900., 1000.), Some((false, 980.)));
        assert_eq!(c.markers(1000.), vec![0.09, 0.9]);
        for (op, ed) in [(false, false), (false, true), (true, false), (true, true)] {
            let prefs = Prefs {
                autoplay: false,
                auto_opening: op,
                auto_ending: ed,
            };
            let mut timeline = Timeline::default();
            assert_eq!(
                timeline.tick(now, prefs, c, &playing(5.), false),
                op.then_some(Action::Seek(90.))
            );
            assert_eq!(timeline.tick(now, prefs, c, &playing(5.), false), None);
            assert_eq!(
                timeline.tick(now, prefs, c, &playing(910.), false),
                ed.then_some(Action::Seek(980.))
            );
            timeline.user_seek(c, 4.);
            assert_eq!(timeline.tick(now, prefs, c, &playing(4.), false), None);
            assert_eq!(c.skip(4., 1000.), Some((true, 90.)));
        }
    }

    #[test]
    fn a_seek_into_a_chapter_and_a_paused_frame_never_force_a_skip() {
        let prefs = Prefs {
            auto_opening: true,
            ..Prefs::default()
        };
        let now = Instant::now();
        let mut timeline = Timeline::default();
        let mut state = playing(20.);
        state.paused = true;
        assert_eq!(timeline.tick(now, prefs, chapters(), &state, true), None);
        timeline.user_seek(chapters(), 60.);
        assert_eq!(
            timeline.tick(now, prefs, chapters(), &playing(60.), true),
            None
        );
    }

    #[test]
    fn partial_timecodes_can_make_markers_but_never_supply_missing_skip_targets() {
        let c = Chapters {
            opening: Chapter::new(None, Some(40.)),
            ending: Chapter::new(Some(900.), None),
        };
        assert_eq!(c.markers(1000.), vec![0.04, 0.9]);
        assert_eq!(c.skip(5., 1000.), None);
        assert_eq!(c.skip(950., 1000.), None);
        assert!(c.markers(0.).is_empty());
        assert_eq!(Chapter::new(Some(80.), Some(40.)), Chapter::default());
        let provider = Chapter::new(Some(0.), Some(70.));
        assert_eq!(
            c.opening.fill_missing(provider),
            Chapter::new(Some(0.), Some(40.))
        );
        assert_eq!(c.ending.fill_missing(provider), c.ending);
    }
}
