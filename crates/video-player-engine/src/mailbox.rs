//! Latest-frame bridge to GPU-backed UI image renderers. No window/graphics API dependency.
use crate::{Result, Video, VideoSink};
use std::sync::{Arc, Mutex};

pub struct DisplayFrame {
    pub width: u32,
    pub height: u32,
    pub pts: f64,
    pub pixels: Vec<u8>, // tightly packed, top-down opaque BGRA
    pub cover: bool,
}

struct State {
    generation: u64,
    latest: Option<DisplayFrame>,
    visible: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            generation: 0,
            latest: None,
            visible: true,
        }
    }
}
struct Inner {
    state: Mutex<State>,
    notify: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct FrameMailbox(Arc<Inner>);
impl Default for FrameMailbox {
    fn default() -> Self {
        Self::with_notifier(|| {})
    }
}
impl FrameMailbox {
    pub fn with_notifier(notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            state: Mutex::new(State::default()),
            notify: Box::new(notify),
        }))
    }
    /// A new session invalidates prior sinks and drops pending frames.
    pub fn sink(&self) -> MailboxSink {
        let generation = self.invalidate();
        MailboxSink {
            mailbox: self.clone(),
            generation,
        }
    }
    /// UI calls this after a notification; only the newest frame is retained.
    pub fn take_latest(&self) -> Option<DisplayFrame> {
        self.0.state.lock().unwrap().latest.take()
    }
    /// Stop packing/uploading frames when the UI is hidden, without interrupting playback.
    /// On restoration the UI requests a redraw of the player's retained frame.
    pub fn set_visible(&self, visible: bool) {
        let mut state = self.0.state.lock().unwrap();
        state.visible = visible;
        if !visible {
            state.latest = None;
        }
    }

    /// Stop/close invalidates any stale producer. The UI also clears its displayed image.
    pub fn clear(&self) {
        self.invalidate();
    }
    fn invalidate(&self) -> u64 {
        let mut state = self.0.state.lock().unwrap();
        state.generation = state.generation.wrapping_add(1);
        state.latest = None;
        let generation = state.generation;
        let should_notify = state.visible;
        drop(state);
        if should_notify {
            (self.0.notify)();
        }
        generation
    }
}

pub struct MailboxSink {
    mailbox: FrameMailbox,
    generation: u64,
}
impl VideoSink for MailboxSink {
    // Rendering a retained frame on resize belongs to the UI; don't copy on pause/resize.
    fn idle_poll_interval(&self) -> Option<std::time::Duration> {
        None
    }

    fn present(&mut self, frame: &Video, cover: bool) -> Result<()> {
        let inner = &self.mailbox.0;
        {
            let state = inner.state.lock().unwrap();
            if state.generation != self.generation || !state.visible {
                return Ok(());
            }
        }
        let display = pack(frame, cover)?;
        let mut state = inner.state.lock().unwrap();
        if state.generation != self.generation || !state.visible {
            return Ok(());
        }
        let should_notify = state.latest.is_none();
        state.latest = Some(display);
        drop(state);
        if should_notify {
            (inner.notify)();
        }
        Ok(())
    }
}

fn pack(frame: &Video, cover: bool) -> Result<DisplayFrame> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let row = width.checked_mul(4).ok_or("BGRA row overflow")?;
    if row == 0 || height == 0 || frame.stride < row || frame.stride % 4 != 0 {
        return Err("Invalid BGRA size or stride".into());
    }
    let size = row
        .checked_mul(height)
        .filter(|n| *n <= 256 * 1024 * 1024)
        .ok_or("BGRA frame too large")?;
    let required = frame
        .stride
        .checked_mul(height - 1)
        .and_then(|n| n.checked_add(row))
        .ok_or("BGRA stride overflow")?;
    let src = frame.pixels.as_ref().as_ref();
    if src.len() < required {
        return Err("Truncated BGRA frame".into());
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(size).map_err(|e| e.to_string())?;
    for y in 0..height {
        let start = y * frame.stride;
        pixels.extend_from_slice(&src[start..start + row]);
    }
    // A decoder may leave alpha zero; video is opaque, not a transparent UI layer.
    for alpha in pixels.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    Ok(DisplayFrame {
        width: frame.width,
        height: frame.height,
        pts: frame.pts,
        pixels,
        cover,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn frame(pts: f64) -> Video {
        Video {
            pts,
            width: 2,
            height: 2,
            stride: 12,
            pixels: Box::new(vec![
                1, 2, 3, 0, 4, 5, 6, 0, 99, 99, 99, 99, 7, 8, 9, 0, 10, 11, 12, 0,
            ]),
        }
    }
    #[test]
    fn packs_stride_and_forces_opaque_alpha() {
        let m = FrameMailbox::default();
        m.sink().present(&frame(1.), true).unwrap();
        let got = m.take_latest().unwrap();
        assert_eq!(
            (got.width, got.height, got.pts, got.cover),
            (2, 2, 1., true)
        );
        assert_eq!(
            got.pixels,
            vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
    }
    #[test]
    fn coalesces_frames_and_notifications() {
        let calls = Arc::new(AtomicUsize::new(0));
        let copy = calls.clone();
        let m = FrameMailbox::with_notifier(move || {
            copy.fetch_add(1, Ordering::SeqCst);
        });
        let mut sink = m.sink(); // initial invalidation notification
        sink.present(&frame(1.), false).unwrap();
        sink.present(&frame(2.), false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(m.take_latest().unwrap().pts, 2.);
        assert!(m.take_latest().is_none());
        sink.present(&frame(3.), false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }
    #[test]
    fn stale_sink_cannot_publish_after_clear_or_new_session() {
        let m = FrameMailbox::default();
        let mut old = m.sink();
        let mut new = m.sink();
        old.present(&frame(1.), false).unwrap();
        assert!(m.take_latest().is_none());
        new.present(&frame(2.), false).unwrap();
        m.clear();
        new.present(&frame(3.), false).unwrap();
        assert!(m.take_latest().is_none());
    }
    #[test]
    fn hidden_sink_discards_pending_frames_without_copy_or_wake() {
        let calls = Arc::new(AtomicUsize::new(0));
        let copy = calls.clone();
        let m = FrameMailbox::with_notifier(move || {
            copy.fetch_add(1, Ordering::SeqCst);
        });
        let mut sink = m.sink();
        sink.present(&frame(1.), false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        m.set_visible(false);
        assert!(m.take_latest().is_none());
        let mut invalid = frame(2.);
        invalid.stride = 0;
        // Invalid source would fail validation if it was packed.
        sink.present(&invalid, false).unwrap();
        assert!(m.take_latest().is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Sessions started or cleared while hidden don't wake the UI either.
        m.clear();
        let mut sink = m.sink();
        sink.present(&invalid, false).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        m.set_visible(true);
        assert!(m.take_latest().is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        sink.present(&frame(3.), false).unwrap();
        assert_eq!(m.take_latest().unwrap().pts, 3.);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn rejects_truncated_and_invalid_stride() {
        let m = FrameMailbox::default();
        let mut sink = m.sink();
        let mut f = frame(0.);
        f.stride = 4;
        assert!(sink.present(&f, false).is_err());
        f.stride = 12;
        f.pixels = Box::new(vec![0; 19]);
        assert!(sink.present(&f, false).is_err());
    }
}
