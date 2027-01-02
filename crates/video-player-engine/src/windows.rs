use crate::{AudioFeed, Result, Video, VideoSink};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::GetClientRect,
};

pub fn speakers(feed: AudioFeed) -> Result<cpal::Stream> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("No audio device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    if config.sample_format() != cpal::SampleFormat::F32 || config.channels() < 2 {
        return Err("Expected floating-point stereo output".into());
    }
    let rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let errors = feed.clone();
    let stream = device
        .build_output_stream(
            &config.into(),
            move |out: &mut [f32], _| {
                let frames = out.len() / channels;
                feed.render(&mut out[..frames * 2], rate);
                if channels > 2 {
                    for i in (0..frames).rev() {
                        out.copy_within(2 * i..2 * i + 2, i * channels);
                        out[i * channels + 2..(i + 1) * channels].fill(0.);
                    }
                }
            },
            move |e| errors.fail(e.to_string()),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

pub struct Window {
    handle: isize,
    size: (i32, i32),
    previous: Option<(i32, i32, i32, i32)>,
}
impl Window {
    /// The caller must own the HWND and keep it alive until Player is dropped.
    pub fn new(handle: isize) -> Self {
        Self {
            handle,
            size: (0, 0),
            previous: None,
        }
    }
    fn dimensions(&self) -> (i32, i32) {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.handle as HWND, &mut r);
            (r.right, r.bottom)
        }
    }
}

impl VideoSink for Window {
    fn needs_redraw(&self) -> bool {
        self.size != self.dimensions()
    }
    fn present(&mut self, frame: &Video, cover: bool) -> Result<()> {
        let (w, h) = self.dimensions();
        self.size = (w, h);
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let (fw, fh) = (frame.width as i32, frame.height as i32);
        let bytes = frame.pixels.as_ref().as_ref();
        if fw <= 0
            || fh <= 0
            || frame.stride % 4 != 0
            || frame.stride / 4 < fw as usize
            || frame.stride / 4 > i32::MAX as usize
            || bytes.len() / frame.stride < fh as usize
        {
            return Err("Invalid BGRA buffer".into());
        }
        let (sx, sy) = (w as f64 / fw as f64, h as f64 / fh as f64);
        let scale = if cover { sx.max(sy) } else { sx.min(sy) };
        let dw = (fw as f64 * scale).round() as i32;
        let dh = (fh as f64 * scale).round() as i32;
        let dest = ((w - dw) / 2, (h - dh) / 2, dw, dh);
        // GDI consumes the borrowed bytes synchronously. A negative height selects
        // top-down rows. The source rectangle excludes the scaler's row padding.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = (frame.stride / 4) as i32;
            info.bmiHeader.biHeight = -fh;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let hwnd = self.handle as HWND;
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return Err("No display context".into());
            }
            if self.previous != Some(dest) {
                PatBlt(dc, 0, 0, w, h, BLACKNESS);
                self.previous = Some(dest);
            }
            let rows = StretchDIBits(
                dc,
                dest.0,
                dest.1,
                dw,
                dh,
                0,
                0,
                fw,
                fh,
                bytes.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(hwnd, dc);
            if rows == -1 {
                return Err("Video output failed".into());
            }
        }
        Ok(())
    }
}
