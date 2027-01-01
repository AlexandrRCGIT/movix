//! GPU and software libmpv output for native textures.
#[cfg(target_os = "macos")]
pub use super::gpu::SharedFrame;
use super::*;
use std::sync::Weak;

const SW_SIZE: c_int = 17;
const SW_FORMAT: c_int = 18;
const SW_STRIDE: c_int = 19;
const SW_POINTER: c_int = 20;

// Keep at most one spare allocation per GL worker. A frame belongs to the
// consumer until its last image handle is released, even after a resize.
pub(super) struct FramePixels {
    bytes: Vec<u8>,
    start: usize,
    spare: Weak<Mutex<Vec<u8>>>,
}

impl FramePixels {
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    pub(super) fn acquire(spare: &Arc<Mutex<Vec<u8>>>, len: usize) -> Self {
        let mut bytes = std::mem::take(&mut *spare.lock().unwrap());
        if bytes.capacity() < len || bytes.capacity() > 2 * len {
            bytes = vec![0; len];
        } else {
            bytes.resize(len, 0);
        }
        Self {
            bytes,
            start: 0,
            spare: Arc::downgrade(spare),
        }
    }

    fn software(len: usize) -> Self {
        // libmpv prefers 64-byte alignment for SIMD. Keep the allocation's
        // original layout and expose only the aligned pixel range.
        let mut bytes = vec![0; len + 63];
        let start = bytes.as_ptr().align_offset(64);
        bytes.truncate(start + len);
        Self {
            bytes,
            start,
            spare: Weak::new(),
        }
    }

    fn into_vec(mut self) -> Vec<u8> {
        if self.start != 0 {
            self.bytes.copy_within(self.start.., 0);
            self.bytes.truncate(self.bytes.len() - self.start);
        }
        std::mem::take(&mut self.bytes)
    }
}

impl AsRef<[u8]> for FramePixels {
    fn as_ref(&self) -> &[u8] {
        &self.bytes[self.start..]
    }
}

impl AsMut<[u8]> for FramePixels {
    fn as_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[self.start..]
    }
}

impl Drop for FramePixels {
    fn drop(&mut self) {
        if !self.bytes.is_empty() {
            if let Some(spare) = self.spare.upgrade() {
                *spare.lock().unwrap() = std::mem::take(&mut self.bytes);
            }
        }
    }
}

impl PlayerController {
    /// Prefer hardware rendering. False means playback is available without shaders.
    pub fn init_video_surface(&self) -> Result<bool, String> {
        self.init_native_surface(true)
    }

    /// Explicit software rendering for devices without OpenGL and diagnostics.
    pub fn init_surface(&self) -> Result<(), String> {
        self.init_native_surface(false).map(|_| ())
    }

    pub(super) fn has_gpu_surface(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        return self.gpu.get().is_some();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        false
    }

    fn init_native_surface(&self, prefer_gpu: bool) -> Result<bool, String> {
        self.ensure_created(None)?;
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not created")?;
        if self.has_gpu_surface() {
            return if prefer_gpu {
                Ok(true)
            } else {
                Err("OpenGL already active".into())
            };
        }
        if !mpv.render_ctx.is_null() {
            return if mpv._gl_lib.is_none() {
                Ok(false)
            } else {
                Err("OpenGL already active".into())
            };
        }
        mpv.set_double("panscan", 0.);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if prefer_gpu {
            // Anime4K's intermediate CNN features include signed values.
            let gpu = mpv
                .set_str("fbo-format", "rgba16f")
                .and_then(|_| gpu::Worker::start(mpv));
            match gpu {
                Ok(worker) => {
                    self.gpu.set(worker).map_err(|_| "OpenGL already active")?;
                    return Ok(true);
                }
                Err(error) => {
                    eprintln!("OpenGL unavailable, using software playback: {error}");
                }
            }
        }
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: c"sw".as_ptr().cast_mut().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let mut ctx = ptr::null_mut();
        // All parameter storage lives through the synchronous render API call.
        let rc =
            unsafe { (mpv.mpv_render_context_create)(&mut ctx, mpv.handle, params.as_mut_ptr()) };
        if rc < 0 || ctx.is_null() {
            return Err(format!("libmpv sw: {rc}"));
        }
        mpv.render_ctx = ctx;
        unsafe {
            (mpv.mpv_render_context_set_update_callback)(ctx, noop_update_cb, ptr::null_mut())
        };
        Ok(false)
    }

    pub fn frame(&self, width: u32, height: u32, force: bool) -> Result<Option<Vec<u8>>, String> {
        self.render_frame(width, height, force)
            .map(|frame| frame.map(FramePixels::into_vec))
    }

    /// Wait for a GPU notification, or return immediately on software output.
    /// Callers must also handle independent resize and redraw requests.
    pub async fn wait_for_frame(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(worker) = self.gpu.get() {
            worker.wait_for_frame().await;
        }
    }

    /// Pass the owner directly to Bytes::from_owner so the renderer can
    /// return the allocation when the last reference to the frame is gone.
    pub fn frame_rgba(
        &self,
        width: u32,
        height: u32,
        force: bool,
    ) -> Result<Option<impl AsRef<[u8]> + Send + 'static>, String> {
        self.render_frame(width, height, force)
    }

    /// Render into a leased BGRA8 IOSurface on macOS. If sharing is unavailable,
    /// call frame_rgba with force=true since libmpv may have consumed the update.
    #[cfg(target_os = "macos")]
    pub fn frame_shared(
        &self,
        width: u32,
        height: u32,
        force: bool,
    ) -> Result<Option<SharedFrame>, String> {
        Self::validate_frame_size(width, height)?;
        self.gpu
            .get()
            .ok_or("IOSurface requires OpenGL")?
            .frame_shared(width, height, force)
    }

    fn validate_frame_size(width: u32, height: u32) -> Result<(), String> {
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("Invalid frame size".into());
        }
        Ok(())
    }

    fn render_frame(
        &self,
        width: u32,
        height: u32,
        force: bool,
    ) -> Result<Option<FramePixels>, String> {
        Self::validate_frame_size(width, height)?;
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(worker) = self.gpu.get() {
            return worker.frame(width, height, force);
        }
        let guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_ref().ok_or("Player not created")?;
        let ctx = mpv.render_ctx;
        if ctx.is_null() || mpv._gl_lib.is_some() {
            return Err("Missing software surface".into());
        }
        if unsafe { (mpv.mpv_render_context_update)(ctx) } & 1 == 0 && !force {
            return Ok(None);
        }
        let mut size = [width as c_int, height as c_int];
        let mut stride = width as usize * 4;
        let mut frame = FramePixels::software(stride * height as usize);
        let pixels: &mut [u32] = bytemuck::cast_slice_mut(frame.as_mut());
        let mut params = [
            MpvRenderParam {
                param_type: SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: SW_FORMAT,
                data: c"rgb0".as_ptr().cast_mut().cast(),
            },
            MpvRenderParam {
                param_type: SW_STRIDE,
                data: ptr::from_mut(&mut stride).cast(),
            },
            MpvRenderParam {
                param_type: SW_POINTER,
                data: pixels.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        // The lock keeps the context alive. Output covers height * stride bytes.
        let rc = unsafe { (mpv.mpv_render_context_render)(ctx, params.as_mut_ptr()) };
        if rc < 0 {
            return Err(format!("libmpv render: {rc}"));
        }
        drop(guard);
        for p in pixels {
            *p |= u32::from_ne_bytes([0, 0, 0, 255]);
        }
        Ok(Some(frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn readback_reuses_only_released_frames() {
        let spare = Arc::new(Mutex::new(Vec::new()));
        let mut first = FramePixels::acquire(&spare, 64);
        first.as_mut().fill(42);
        let second = FramePixels::acquire(&spare, 64);
        assert_ne!(first.as_ref().as_ptr(), second.as_ref().as_ptr());
        let addr = first.as_ref().as_ptr();
        drop(first);
        let smaller = FramePixels::acquire(&spare, 48);
        assert_eq!(addr, smaller.as_ref().as_ptr());
        assert_eq!(smaller.as_ref().len(), 48);
        drop(spare);
        assert_eq!(second.into_vec(), vec![0; 64]);
    }

    #[test]
    fn software_pixels_are_aligned_and_tightly_packed() {
        let mut frame = FramePixels::software(7 * 5 * 4);
        assert_eq!(frame.as_ref().as_ptr().align_offset(64), 0);
        frame.as_mut().fill(255);
        assert_eq!(frame.into_vec(), vec![255; 7 * 5 * 4]);
    }

    #[test]
    #[ignore = "requires libmpv"]
    fn native_play_pause_seek() {
        exercise_playback(false);
    }

    #[test]
    #[ignore = "requires libmpv, OpenGL and Anime4K shader resources"]
    fn native_gpu_play_pause_seek_anime4k() {
        exercise_playback(true);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires libmpv, accelerated CGL and IOSurface"]
    fn native_iosurface_matches_rgba() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("colors.y4m");
        // Red above blue makes both Y inversion and BGRA swizzles visible.
        let mut clip = b"YUV4MPEG2 W160 H88 F24:1 Ip A1:1 C420jpeg\n".to_vec();
        for _ in 0..48 {
            clip.extend_from_slice(b"FRAME\n");
            for (top, bottom, half) in [(81, 41, 160 * 44), (90, 240, 80 * 22), (240, 110, 80 * 22)]
            {
                clip.resize(clip.len() + half, top);
                clip.resize(clip.len() + half, bottom);
            }
        }
        std::fs::write(&path, clip).unwrap();
        let player = PlayerController::new();
        assert!(player.init_video_surface().unwrap());
        player
            .load_url(path.to_str().unwrap(), 1, 0., true, |_| {})
            .unwrap();
        // Exercise non-aligned row strides and rendering while paused.
        let (w, h) = (322, 178);
        let start = Instant::now();
        let first = loop {
            let frame = player.frame_shared(w, h, false).unwrap();
            if let Some(frame) = frame {
                let pixels = frame.to_rgba().unwrap();
                if pixels[4 * (w * 40 + w / 2) as usize] > 200
                    && pixels[4 * (w * 135 + w / 2) as usize + 2] > 200
                {
                    break frame;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "missing red/blue frame: {:?}",
                player.get_state()
            );
            std::thread::sleep(Duration::from_millis(16));
        };
        let reference = player.frame_rgba(w, h, true).unwrap().unwrap();
        let compare = |frame: &SharedFrame| {
            assert_eq!((frame.width(), frame.height()), (w, h));
            let pixels = frame.to_rgba().unwrap();
            assert_eq!(pixels.len(), reference.as_ref().len());
            let max_error = pixels
                .iter()
                .zip(reference.as_ref())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(max_error <= 1, "maximum RGBA difference: {max_error}");
        };
        compare(&first);
        let clone = first.clone();
        let id = first.id();
        let address = first.as_ptr();
        drop(first);
        let second = player.frame_shared(w, h, true).unwrap().unwrap();
        assert_ne!(second.as_ptr(), address);
        compare(&second);
        drop(clone);
        let recycled = player.frame_shared(w, h, true).unwrap().unwrap();
        assert_eq!(recycled.as_ptr(), address);
        assert_ne!(recycled.id(), id);
        let resized = player.frame_shared(640, 352, false).unwrap().unwrap();
        assert_eq!((resized.width(), resized.height()), (640, 352));
        let fourth = player.frame_shared(640, 352, true).unwrap().unwrap();
        assert_ne!(fourth.as_ptr(), resized.as_ptr());
        assert_eq!(
            player.frame_shared(w, h, true).unwrap_err(),
            SharedFrame::POOL_BUSY
        );
        assert!(player.frame_rgba(w, h, true).unwrap().is_some());
        drop(fourth);
        let recovered = player.frame_shared(w, h, true).unwrap().unwrap();
        compare(&recovered);
        assert!(player.stop(1).unwrap());
        // A subsequent request waits behind stop's asynchronous GL cleanup.
        let _ = player.frame_shared(w, h, true).unwrap();
        compare(&recycled);
    }

    fn exercise_playback(gpu: bool) {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let clip = temp.path().join("motion.y4m");
        if std::env::var_os("MOVEX_TEST_VIDEO").is_none() {
            let mut file = std::fs::File::create(&clip).unwrap();
            file.write_all(b"YUV4MPEG2 W160 H90 F24:1 Ip A1:1 C420jpeg\n")
                .unwrap();
            for frame in 0..192 {
                file.write_all(b"FRAME\n").unwrap();
                // Keep the first two seconds identical, so a late frame at pause
                // cannot masquerade as an effect of changing shaders.
                let mut luma = [if frame < 48 { 16 } else { frame + 16 }; 160 * 90];
                for y in 0..45 {
                    luma[y * 160..y * 160 + 80 + y].fill(235);
                }
                file.write_all(&luma).unwrap();
                file.write_all(&[128; 160 * 90 / 2]).unwrap();
            }
        }
        let path = std::env::var_os("MOVEX_TEST_VIDEO")
            .map(std::path::PathBuf::from)
            .unwrap_or(clip);
        let player = PlayerController::new();
        if gpu {
            assert!(player.init_video_surface().unwrap());
            assert!(player.init_video_surface().unwrap());
        } else {
            player.init_surface().unwrap();
            assert!(!player.init_video_surface().unwrap());
            assert!(player.set_anime4k("mode_a_fast", None).is_err());
        }
        player
            .load_url(path.to_str().unwrap(), 1, 0., false, |_| {})
            .unwrap();
        let wait = |predicate: fn(&PlayerStateDto) -> bool| {
            let start = Instant::now();
            loop {
                player.frame(320, 180, false).unwrap();
                let state = player.get_state();
                if predicate(&state) {
                    return state;
                }
                assert!(start.elapsed() < Duration::from_secs(12), "{state:?}");
                std::thread::sleep(Duration::from_millis(16));
            }
        };
        wait(|s| s.video_ready && !s.paused && s.position_sec > 0.3);
        player.set_pause(1, 1, true).unwrap();
        wait(|s| s.paused);
        let before = player.frame(320, 180, true).unwrap().unwrap();
        if gpu && std::env::var_os("MOVEX_TEST_VIDEO").is_none() {
            assert!(before[0] > before[179 * 320 * 4], "upside-down image");
            assert!(before.iter().skip(3).step_by(4).all(|alpha| *alpha == 255));
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/desktop/src-tauri/resources/shaders/anime4k");
            let mut reference = before.clone();
            for preset in [
                "mode_a_fast",
                "mode_b_fast",
                "mode_a_hq",
                "mode_c_hq",
                "off",
            ] {
                player.set_anime4k(preset, Some(&dir)).unwrap();
                let start = Instant::now();
                loop {
                    let frame = player.frame(320, 180, false).unwrap();
                    if let Some(frame) = frame {
                        let changed = reference
                            .iter()
                            .zip(&frame)
                            .filter(|(a, b)| a.abs_diff(**b) > 2)
                            .count();
                        let restored = preset != "off"
                            || frame.iter().zip(&before).all(|(a, b)| a.abs_diff(*b) <= 2);
                        if changed > 100 && restored {
                            eprintln!("{preset}: {changed} changed components");
                            reference = frame;
                            break;
                        }
                    }
                    assert!(
                        start.elapsed() < Duration::from_secs(8),
                        "no visual change: {preset}"
                    );
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
            assert_eq!(
                player.frame(640, 360, false).unwrap().unwrap().len(),
                640 * 360 * 4
            );
        }
        player.seek(1, 2, 4., false).unwrap();
        wait(|s| s.paused && (s.position_sec - 4.).abs() < 0.25);
        let start = Instant::now();
        while before == player.frame(320, 180, true).unwrap().unwrap() {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "seek did not present a different frame"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        player.set_pause(1, 3, false).unwrap();
        wait(|s| !s.paused && s.position_sec > 4.3);
        assert!(player.stop(1).unwrap());
    }
}
