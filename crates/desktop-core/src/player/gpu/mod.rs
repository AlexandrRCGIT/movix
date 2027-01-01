//! libmpv requires the same current context for create, update, render and free.
//! Only owned pixels or a read-only IOSurface lease cross the GL thread boundary.
use super::surface::FramePixels;
use super::*;
use glow::HasContext;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
mod platform;

#[cfg(target_os = "macos")]
pub use platform::SharedFrame;

type Frame<T> = Result<Option<T>, String>;

enum Reply {
    Rgba(mpsc::Sender<Frame<FramePixels>>),
    #[cfg(target_os = "macos")]
    Shared(mpsc::Sender<Frame<SharedFrame>>),
}

#[derive(Default)]
struct Updates {
    pending: AtomicBool,
    wake: tokio::sync::Notify,
}

unsafe extern "C" fn mark_pending(data: *mut c_void) {
    // The worker retains the Arc until the render context has been freed.
    let updates = &*data.cast::<Updates>();
    updates.pending.store(true, Ordering::Release);
    updates.wake.notify_waiters();
}

enum Request {
    Draw {
        size: [i32; 2],
        force: bool,
        reply: Reply,
    },
    #[cfg(target_os = "macos")]
    ReleaseSurfaces,
}

pub(super) struct Worker {
    updates: Arc<Updates>,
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
        let pending = Arc::new(Updates::default());
        let updates = Arc::clone(&pending);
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
                unsafe { callback(ctx, mark_pending, Arc::as_ptr(&updates).cast_mut().cast()) };
                let mut last_size = [0, 0];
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
                    let (size, force, reply) = match request {
                        Request::Draw { size, force, reply } => (size, force, reply),
                        #[cfg(target_os = "macos")]
                        Request::ReleaseSurfaces => {
                            target._context.release_surfaces(&target.gl);
                            last_size = [0, 0];
                            continue;
                        }
                    };
                    // Clear before update so a notification during render survives.
                    updates.pending.store(false, Ordering::Release);
                    let dirty = unsafe { update(ctx) } & 1 != 0;
                    let redraw = dirty || force || last_size != size;
                    let draw = |params| unsafe { render(ctx, params) };
                    match reply {
                        Reply::Rgba(reply) => {
                            let frame = redraw.then(|| target.draw(size, draw)).transpose();
                            if frame.is_ok() {
                                last_size = size;
                            }
                            let _ = reply.send(frame);
                        }
                        #[cfg(target_os = "macos")]
                        Reply::Shared(reply) => {
                            let frame = redraw.then(|| target.draw_shared(size, draw)).transpose();
                            if frame.is_ok() {
                                last_size = size;
                            }
                            let _ = reply.send(frame);
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let worker = Self {
            updates: pending,
            requests: Some(requests),
            thread: Some(thread),
        };
        result
            .recv()
            .map_err(|_| "OpenGL initialization stopped")??;
        Ok(worker)
    }

    fn pending(&self) -> bool {
        self.updates.pending.load(Ordering::Acquire)
    }

    pub async fn wait_for_frame(&self) {
        // Create the future first: notify_waiters also wakes unpolled futures
        // created before notification, closing the check-to-await race.
        let notified = self.updates.wake.notified();
        if !self.pending() {
            notified.await;
        }
    }

    pub fn frame(&self, width: u32, height: u32, force: bool) -> Frame<FramePixels> {
        self.request(width, height, force, Reply::Rgba)
    }

    #[cfg(target_os = "macos")]
    pub fn frame_shared(&self, width: u32, height: u32, force: bool) -> Frame<SharedFrame> {
        self.request(width, height, force, Reply::Shared)
    }

    /// Queue GL cleanup without waiting for the render thread under the mpv lock.
    #[cfg(target_os = "macos")]
    pub fn release_surfaces(&self) {
        if let Some(requests) = &self.requests {
            let _ = requests.send(Request::ReleaseSurfaces);
        }
    }

    fn request<T>(
        &self,
        width: u32,
        height: u32,
        force: bool,
        output: impl FnOnce(mpsc::Sender<Frame<T>>) -> Reply,
    ) -> Frame<T> {
        let (reply, result) = mpsc::channel();
        self.requests
            .as_ref()
            .ok_or("OpenGL closed")?
            .send(Request::Draw {
                size: [width as i32, height as i32],
                force,
                reply: output(reply),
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
    spare: Arc<Mutex<Vec<u8>>>,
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
                spare: Arc::default(),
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

    fn render_to(
        framebuffer: glow::Framebuffer,
        size: [i32; 2],
        render: impl FnOnce(*mut MpvRenderParam) -> i32,
    ) -> Result<(), String> {
        let [w, h] = size;
        let mut fbo = MpvOpenglFbo {
            fbo: framebuffer.0.get() as i32,
            w,
            h,
            internal_format: glow::RGBA8 as i32,
        };
        // Without FLIP_Y libmpv writes the top row at y=0, first in both outputs.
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
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn draw_shared(
        &mut self,
        size: [i32; 2],
        render: impl FnOnce(*mut MpvRenderParam) -> i32,
    ) -> Result<SharedFrame, String> {
        let (framebuffer, frame) = self._context.acquire(&self.gl, size)?;
        Self::render_to(framebuffer, size, render)?;
        // Metal has no GL fence to wait on. Complete all writes before publishing
        // the lease, keeping the image on the GPU throughout.
        unsafe {
            self.gl.finish();
            let error = self.gl.get_error();
            if error != glow::NO_ERROR {
                return Err(format!("OpenGL IOSurface render: {error:#x}"));
            }
        }
        Ok(frame)
    }

    fn draw(
        &mut self,
        size: [i32; 2],
        render: impl FnOnce(*mut MpvRenderParam) -> i32,
    ) -> Result<FramePixels, String> {
        if self.size != size {
            unsafe { self.resize(size)? };
        }
        Self::render_to(self.framebuffer, size, render)?;
        let [w, h] = size;
        // PlayerController::frame bounds each dimension to 4096.
        let mut rgba = FramePixels::acquire(&self.spare, (w * h * 4) as usize);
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
                glow::PixelPackData::Slice(Some(rgba.as_mut())),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn update_wakes_waiter_and_remains_pending_until_render() {
        let worker = Worker {
            updates: Arc::default(),
            requests: None,
            thread: None,
        };
        let wait = worker.wait_for_frame();
        tokio::pin!(wait);
        tokio::select! {
            biased;
            _ = &mut wait => panic!("unexpected initial frame"),
            _ = std::future::ready(()) => {}
        }
        unsafe { mark_pending(Arc::as_ptr(&worker.updates).cast_mut().cast()) };
        let timeout = Duration::from_secs(1);
        tokio::time::timeout(timeout, wait).await.unwrap();
        assert!(worker.pending());
        tokio::time::timeout(timeout, worker.wait_for_frame())
            .await
            .unwrap();
    }
}
