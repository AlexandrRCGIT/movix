//! GPU and software libmpv output for Iced RGBA textures.
use super::*;

const SW_SIZE: c_int = 17;
const SW_FORMAT: c_int = 18;
const SW_STRIDE: c_int = 19;
const SW_POINTER: c_int = 20;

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
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("Invalid frame size".into());
        }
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
        // render.h requires at least pixel alignment. u32 provides it even on
        // allocators that make no alignment guarantee for a byte buffer.
        let mut pixels = vec![0u32; (width * height) as usize];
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
        for p in &mut pixels {
            *p |= u32::from_ne_bytes([0, 0, 0, 255]);
        }
        Ok(Some(bytemuck::cast_slice(&pixels).to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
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
