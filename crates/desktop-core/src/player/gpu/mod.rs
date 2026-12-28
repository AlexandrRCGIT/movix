//! libmpv requires the same current context for create, update, render and free.
//! Iced may request a frame on any worker, so only RGBA bytes cross this boundary.
use super::*;
use glow::HasContext;
use std::sync::mpsc;
use std::thread::JoinHandle;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
mod platform;

type Frame = Result<Option<Vec<u8>>, String>;
struct Request {
    size: [i32; 2],
    force: bool,
    reply: mpsc::Sender<Frame>,
}

pub(super) struct Worker {
    requests: Option<mpsc::Sender<Request>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Worker {
    pub fn start(mpv: &MpvRaw) -> Result<Self, String> {
        // PlayerController owns this thread and joins it before dropping MpvRaw.
        // Never acquire the player's command lock on this render thread.
        let handle = mpv.handle as usize;
        let create = mpv.mpv_render_context_create;
        let callback = mpv.mpv_render_context_set_update_callback;
        let free = mpv.mpv_render_context_free;
        let update = mpv.mpv_render_context_update;
        let render = mpv.mpv_render_context_render;
        let (ready, result) = mpsc::channel();
        let (requests, frames) = mpsc::channel::<Request>();
        let thread = std::thread::Builder::new()
            .name("movex-opengl".into())
            .spawn(move || {
                let mut target = match Target::new() {
                    Ok(target) => target,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let mut init = MpvOpenglInitParams {
                    get_proc_address: get_proc,
                    get_proc_address_ctx: ptr::from_ref(&*target.library).cast_mut().cast(),
                };
                let mut params = [
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_API_TYPE,
                        data: c"opengl".as_ptr().cast_mut().cast(),
                    },
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                        data: ptr::from_mut(&mut init).cast(),
                    },
                    MpvRenderParam {
                        param_type: MPV_RENDER_PARAM_INVALID,
                        data: ptr::null_mut(),
                    },
                ];
                let mut ctx = ptr::null_mut();
                let rc = unsafe { create(&mut ctx, handle as *mut _, params.as_mut_ptr()) };
                if rc < 0 || ctx.is_null() {
                    let _ = ready.send(Err(format!("libmpv OpenGL: {rc}")));
                    return;
                }
                // Drop before Target even during unwinding.
                let _context = RenderContext { ctx, free };
                unsafe { callback(ctx, noop_update_cb, ptr::null_mut()) };
                let _ = ready.send(Ok(()));
                loop {
                    #[cfg(target_os = "windows")]
                    platform::poll_events();
                    #[cfg(target_os = "windows")]
                    let request = match frames.recv_timeout(std::time::Duration::from_millis(100)) {
                        Ok(request) => request,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    #[cfg(target_os = "macos")]
                    let Ok(request) = frames.recv() else {
                        break;
                    };
                    let dirty = unsafe { update(ctx) } & 1 != 0;
                    let image = if dirty || request.force || target.size != request.size {
                        target
                            .draw(request.size, |params| unsafe { render(ctx, params) })
                            .map(Some)
                    } else {
                        Ok(None)
                    };
                    let _ = request.reply.send(image);
                }
            })
            .map_err(|e| e.to_string())?;
        let worker = Self {
            requests: Some(requests),
            thread: Some(thread),
        };
        result
            .recv()
            .map_err(|_| "OpenGL initialization stopped")??;
        Ok(worker)
    }

    pub fn frame(&self, width: u32, height: u32, force: bool) -> Frame {
        let (reply, result) = mpsc::channel();
        self.requests
            .as_ref()
            .ok_or("OpenGL closed")?
            .send(Request {
                size: [width as i32, height as i32],
                force,
                reply,
            })
            .map_err(|_| "OpenGL thread stopped")?;
        result.recv().map_err(|_| "OpenGL thread stopped")?
    }
}

struct RenderContext {
    ctx: *mut c_void,
    free: unsafe extern "C" fn(*mut c_void),
}
impl Drop for RenderContext {
    fn drop(&mut self) {
        unsafe { (self.free)(self.ctx) }
    }
}

unsafe extern "C" fn get_proc(lib: *mut c_void, name: *const c_char) -> *mut c_void {
    #[cfg(target_os = "windows")]
    if !name.is_null() {
        // opengl32.dll exports only OpenGL 1.1. Newer entry points come from the driver.
        if let Some(function) = windows_sys::Win32::Graphics::OpenGL::wglGetProcAddress(name.cast())
        {
            let addr = function as usize;
            if addr > 3 && addr != usize::MAX {
                return function as *mut c_void;
            }
        }
    }
    gl_get_proc_address(lib, name)
}

struct Target {
    gl: glow::Context,
    framebuffer: glow::Framebuffer,
    color: glow::Renderbuffer,
    size: [i32; 2],
    _context: platform::Context,
    library: Box<Library>,
}

impl Target {
    fn new() -> Result<Self, String> {
        let context = platform::Context::new()?;
        unsafe {
            let library = Box::new(Library::new(platform::LIBRARY).map_err(|e| e.to_string())?);
            let gl = glow::Context::from_loader_function_cstr(|name| {
                get_proc(ptr::from_ref(&*library).cast_mut().cast(), name.as_ptr())
            });
            if (gl.version().major, gl.version().minor) < (3, 3) {
                return Err("OpenGL 3.3 required".into());
            }
            let mut target = Self {
                framebuffer: gl.create_framebuffer()?,
                color: gl.create_renderbuffer()?,
                gl,
                size: [0, 0],
                _context: context,
                library,
            };
            // Detect unsupported framebuffer configurations before starting playback.
            target.resize([16, 16])?;
            Ok(target)
        }
    }

    unsafe fn resize(&mut self, size: [i32; 2]) -> Result<(), String> {
        let gl = &self.gl;
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(self.color));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size[0], size[1]);
        gl.bind_renderbuffer(glow::RENDERBUFFER, None);
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::RENDERBUFFER,
            Some(self.color),
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if status != glow::FRAMEBUFFER_COMPLETE || gl.get_error() != glow::NO_ERROR {
            return Err(format!("OpenGL framebuffer unavailable: {status:#x}"));
        }
        self.size = size;
        Ok(())
    }

    fn draw(
        &mut self,
        size: [i32; 2],
        render: impl FnOnce(*mut MpvRenderParam) -> i32,
    ) -> Result<Vec<u8>, String> {
        if self.size != size {
            unsafe { self.resize(size)? };
        }
        let [w, h] = size;
        let mut fbo = MpvOpenglFbo {
            fbo: self.framebuffer.0.get() as i32,
            w,
            h,
            internal_format: glow::RGBA8 as i32,
        };
        // Without FLIP_Y libmpv writes the top row at y=0, first in glReadPixels.
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                data: ptr::from_mut(&mut fbo).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let rc = render(params.as_mut_ptr());
        if rc < 0 {
            return Err(format!("libmpv OpenGL render: {rc}"));
        }
        // PlayerController::frame bounds each dimension to 4096.
        let mut rgba = vec![0; (w * h * 4) as usize];
        unsafe {
            let gl = &self.gl;
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.framebuffer));
            // Keep the write bounded to w * h * 4 bytes, independent of any
            // pixel-store state used for decoding or shader passes.
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::PACK_SKIP_ROWS, 0);
            gl.pixel_store_i32(glow::PACK_SKIP_PIXELS, 0);
            gl.read_pixels(
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut rgba)),
            );
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            let error = gl.get_error();
            if error != glow::NO_ERROR {
                return Err(format!("OpenGL readback: {error:#x}"));
            }
        }
        Ok(rgba)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_framebuffer(self.framebuffer);
            self.gl.delete_renderbuffer(self.color);
        }
    }
}
