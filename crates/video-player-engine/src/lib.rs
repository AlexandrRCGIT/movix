//! Pull-based playback. No windowing, network or audio runtime is started on import.
use std::collections::VecDeque;

pub type Result<T> = std::result::Result<T, String>;

pub enum Packet<P> {
    Audio(P),
    Video(P),
}

pub trait Demux {
    type Data;
    fn duration(&self) -> f64;
    fn read(&mut self) -> Result<Option<Packet<Self::Data>>>;
    fn seek(&mut self, seconds: f64) -> Result<()>;
}

pub trait Decoder<P> {
    type Frame;
    /// None drains delayed frames at EOF.
    fn decode(&mut self, packet: Option<&P>) -> Result<Vec<Self::Frame>>;
    fn reset(&mut self);
}

pub trait Convert<F> {
    type Output;
    /// Skip expensive conversion of frames decoded only to rebuild codec state.
    fn before(&self, _frame: &F, _position: f64) -> bool {
        false
    }
    fn convert(&mut self, frame: F) -> Result<Self::Output>;
}

pub struct Video {
    pub pts: f64,
    pub width: u32,
    pub height: u32,
    /// Top-down BGRA with a byte stride, including possible row padding.
    pub stride: usize,
    pub pixels: Box<dyn AsRef<[u8]> + Send>,
}

pub struct Audio {
    pub pts: f64,
    pub rate: u32,
    pub samples: Vec<(f32, f32)>,
}

pub trait VideoSink {
    fn needs_redraw(&self) -> bool {
        false
    }
    /// None when the host explicitly calls Player::redraw on surface invalidation.
    /// Existing sinks may poll their surface dimensions while paused.
    fn idle_poll_interval(&self) -> Option<std::time::Duration> {
        Some(std::time::Duration::from_millis(100))
    }
    fn present(&mut self, frame: &Video, cover: bool) -> Result<()>;
}

pub trait Source {
    fn duration(&self) -> f64;
    fn seek(&mut self, seconds: f64) -> Result<()>;
    /// Returns false after both decoders have drained.
    fn pump(&mut self, queue: &mut Timeline) -> Result<bool>;
}

pub struct Pipeline<D, A, V, R, S> {
    pub demux: D,
    pub audio: A,
    pub video: V,
    pub resample: R,
    pub scale: S,
}

impl<D, A, V, R, S> Source for Pipeline<D, A, V, R, S>
where
    D: Demux,
    A: Decoder<D::Data>,
    V: Decoder<D::Data>,
    R: Convert<A::Frame, Output = Audio>,
    S: Convert<V::Frame, Output = Video>,
{
    fn duration(&self) -> f64 {
        self.demux.duration()
    }
    fn seek(&mut self, seconds: f64) -> Result<()> {
        self.demux.seek(seconds)?;
        self.audio.reset();
        self.video.reset();
        Ok(())
    }
    fn pump(&mut self, queue: &mut Timeline) -> Result<bool> {
        let packet = self.demux.read()?;
        if !matches!(packet, Some(Packet::Video(_))) {
            let input = match &packet {
                Some(Packet::Audio(p)) => Some(p),
                _ => None,
            };
            for frame in self.audio.decode(input)? {
                queue.push_audio(self.resample.convert(frame)?)?;
            }
        }
        if !matches!(packet, Some(Packet::Audio(_))) {
            let input = match &packet {
                Some(Packet::Video(p)) => Some(p),
                _ => None,
            };
            for frame in self.video.decode(input)? {
                if !self.scale.before(&frame, queue.position) {
                    queue.push_video(self.scale.convert(frame)?)?;
                }
            }
        }
        Ok(packet.is_some())
    }
}

/// Single-producer queues. A host may transfer batches to its audio callback
/// with append() without holding a lock across network reads or conversions.
#[derive(Default)]
pub struct Timeline {
    pub position: f64,
    audio: VecDeque<Audio>,
    video: VecDeque<Video>,
    offset: f64,
}

impl Timeline {
    pub fn at(position: f64) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    pub fn push_audio(&mut self, block: Audio) -> Result<()> {
        if block.rate == 0 || !block.pts.is_finite() {
            return Err("Invalid PCM".into());
        }
        if block.pts + block.samples.len() as f64 / block.rate as f64 > self.position {
            self.audio.push_back(block);
        }
        Ok(())
    }

    pub fn push_video(&mut self, frame: Video) -> Result<()> {
        if !frame.pts.is_finite() {
            return Err("Invalid timestamp".into());
        }
        if frame.pts + 0.001 >= self.position {
            self.video.push_back(frame);
        }
        Ok(())
    }

    pub fn append(&mut self, batch: &mut Self) {
        self.audio.append(&mut batch.audio);
        self.video.append(&mut batch.video);
    }

    pub fn buffered(&self) -> f64 {
        self.audio.back().map_or(0., |b| {
            (b.pts + b.samples.len() as f64 / b.rate as f64 - self.position).max(0.)
        })
    }

    pub fn full(&self) -> bool {
        // Avoid blocking the producer before the other track can start.
        !self.video.is_empty()
            && !self.audio.is_empty()
            && (self.audio.len() >= 128 || self.video.len() >= 4)
    }

    pub fn check_limits(&self) -> Result<()> {
        if self.video.len() > 24 || self.audio.len() > 256 {
            return Err("Excessive track skew".into());
        }
        Ok(())
    }

    pub fn drained(&self) -> bool {
        self.audio.is_empty()
    }

    pub fn due(&mut self, first: bool) -> Option<Video> {
        let mut latest = None;
        while self
            .video
            .front()
            .is_some_and(|f| f.pts <= self.position + 0.012)
        {
            latest = self.video.pop_front();
        }
        if first && latest.is_none() {
            self.video.pop_front()
        } else {
            latest
        }
    }

    pub fn render(&mut self, output: &mut [f32], rate: u32, paused: bool, volume: f32, speed: f64) {
        output.fill(0.);
        if paused || rate == 0 || speed <= 0. {
            return;
        }
        for pair in output.chunks_exact_mut(2) {
            loop {
                let Some(b) = self.audio.front() else { return };
                let hz = b.rate as f64;
                if self.offset == 0. {
                    self.offset = ((self.position - b.pts) * hz).max(0.).round();
                }
                let index = self.offset as usize;
                if index >= b.samples.len() {
                    self.offset -= b.samples.len() as f64;
                    self.audio.pop_front();
                    continue;
                }
                let (l, r) = b.samples[index];
                let (nl, nr) = b.samples.get(index + 1).copied().unwrap_or((l, r));
                let t = self.offset.fract() as f32;
                pair[0] = (l + (nl - l) * t) * volume;
                pair[1] = (r + (nr - r) * t) * volume;
                self.offset += speed * hz / rate as f64;
                self.position = b.pts + self.offset / hz;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block() -> Audio {
        Audio {
            pts: 0.,
            rate: 4,
            samples: vec![(0., 0.), (1., 1.), (2., 2.), (3., 3.)],
        }
    }
    #[test]
    fn speed_preserves_fractional_phase_across_blocks() {
        let mut q = Timeline::default();
        q.push_audio(block()).unwrap();
        q.push_audio(Audio { pts: 1., ..block() }).unwrap();
        let mut out = [0.; 6];
        q.render(&mut out, 4, false, 1., 2.75);
        assert_eq!(out, [0., 0., 2.75, 2.75, 1.5, 1.5]);
    }

    #[test]
    fn pause_and_underflow_freeze_clock() {
        let mut q = Timeline::default();
        q.push_audio(block()).unwrap();
        let mut out = [9.; 10];
        q.render(&mut out, 4, true, 1., 1.);
        assert_eq!(out, [0.; 10]);
        assert_eq!(q.position, 0.);
        q.render(&mut out, 4, false, 1., 1.);
        assert_eq!(q.position, 1.);
        assert_eq!(out[8], 0.);
        assert!(q.drained());
    }
    #[test]
    fn seek_trims_preroll_and_speed_changes_clock() {
        let mut q = Timeline::at(0.5);
        q.push_audio(block()).unwrap();
        let mut out = [0.; 2];
        q.render(&mut out, 4, false, 0.5, 2.);
        assert_eq!(out, [1.; 2]);
        assert_eq!(q.position, 1.);
    }
}

#[cfg(feature = "ffmpeg")]
pub mod ffmpeg;

mod playback;
pub use playback::{AudioFeed, Player, Status};
pub mod mailbox;
pub use mailbox::{DisplayFrame, FrameMailbox, MailboxSink};
#[cfg(all(windows, feature = "windows-output"))]
pub mod windows;
