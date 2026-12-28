//! CPU fallback for compositing libmpv frames into an Iced texture on either OS.
use super::*;

const SW_SIZE: c_int = 17;
const SW_FORMAT: c_int = 18;
const SW_STRIDE: c_int = 19;
const SW_POINTER: c_int = 20;

impl PlayerController {
    pub fn init_surface(&self) -> Result<(), String> {
        self.ensure_created(None)?;
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not created")?;
        if !mpv.render_ctx.is_null() {
            return if mpv._gl_lib.is_none() {
                Ok(())
            } else {
                Err("OpenGL already active".into())
            };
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
        mpv.set_double("panscan", 0.);
        Ok(())
    }

    pub fn frame(&self, width: u32, height: u32, force: bool) -> Result<Option<Vec<u8>>, String> {
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("Invalid frame size".into());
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
    #[ignore = "requires libmpv and MOVEX_TEST_VIDEO pointing to a moving clip longer than six seconds"]
    fn native_play_pause_seek() {
        let player = PlayerController::new();
        player.init_surface().unwrap();
        player
            .load_url(
                &std::env::var("MOVEX_TEST_VIDEO").unwrap(),
                1,
                0.,
                false,
                |_| {},
            )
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
