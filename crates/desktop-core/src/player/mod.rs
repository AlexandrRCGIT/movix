mod events;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod gpu;
mod session;
use libloading::Library;
use serde::Serialize;
pub use session::Phase;
use session::Session;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::{Arc, Mutex};

fn enabled(key: &str) -> bool {
    std::env::var(key).as_deref() == Ok("1")
}

// Both WebView commands and the mpv worker append to this stream.
pub fn write_trace(line: serde_json::Value) {
    use std::io::Write;
    static LOCK: Mutex<()> = Mutex::new(());
    let Ok(_lock) = LOCK.lock() else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("movex-player.jsonl"))
    {
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;

#[repr(C)]
struct MpvRenderParam {
    param_type: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerStateDto {
    pub session_id: u64,
    pub sequence: u64,
    pub phase: Phase,
    pub target_sec: f64,
    pub initialized: bool,
    pub video_ready: bool,
    /// Decoded pixel dimensions for the native player, before upscaling.
    #[serde(skip)]
    pub source_size: Option<(u32, u32)>,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub paused: bool,
    pub volume: f64,
    pub preset: String,
    pub speed: f64,
    pub eof_reached: bool,
    pub cache_duration_sec: f64,
    pub buffering: bool,
}

impl Default for PlayerStateDto {
    fn default() -> Self {
        Self {
            session_id: 0,
            sequence: 0,
            phase: Phase::Closed,
            target_sec: 10.,
            initialized: false,
            video_ready: false,
            source_size: None,
            position_sec: 0.0,
            duration_sec: 0.0,
            paused: true,
            volume: 100.0,
            preset: "off".into(),
            speed: 1.0,
            eof_reached: false,
            cache_duration_sec: 0.0,
            buffering: false,
        }
    }
}

struct MpvRaw {
    session: Session,
    preset: String,
    original_scaling: Option<[String; 4]>,
    _lib: Library,
    _gl_lib: Option<Box<Library>>,
    handle: *mut c_void,
    render_ctx: *mut c_void,
    mpv_terminate_destroy: unsafe extern "C" fn(*mut c_void),
    mpv_set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    mpv_command: unsafe extern "C" fn(*mut c_void, *mut *const c_char) -> c_int,
    mpv_set_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    mpv_set_property_string:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    mpv_get_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    mpv_render_context_create:
        unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int,
    mpv_render_context_set_update_callback:
        unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(*mut c_void), *mut c_void),
    mpv_render_context_update: unsafe extern "C" fn(*mut c_void) -> u64,
    mpv_render_context_render: unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int,
    mpv_render_context_free: unsafe extern "C" fn(*mut c_void),
}

unsafe impl Send for MpvRaw {}
unsafe impl Sync for MpvRaw {}

impl Drop for MpvRaw {
    fn drop(&mut self) {
        if !self.render_ctx.is_null() {
            unsafe {
                (self.mpv_render_context_set_update_callback)(
                    self.render_ctx,
                    noop_update_cb,
                    ptr::null_mut(),
                );
                (self.mpv_render_context_free)(self.render_ctx);
            }
            self.render_ctx = ptr::null_mut();
        }
        if !self.handle.is_null() {
            unsafe { (self.mpv_terminate_destroy)(self.handle) };
            self.handle = ptr::null_mut();
        }
    }
}

unsafe extern "C" fn noop_update_cb(_ctx: *mut c_void) {}

unsafe extern "C" fn gl_get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let lib = &*(ctx as *const Library);
    let c_name = CStr::from_ptr(name);
    match lib.get::<unsafe extern "C" fn()>(c_name.to_bytes_with_nul()) {
        Ok(sym) => *sym as *mut c_void,
        Err(_) => ptr::null_mut(),
    }
}

impl MpvRaw {
    fn create_libmpv(parent: Option<isize>) -> Result<Self, String> {
        let candidates: &[&str] = if cfg!(target_os = "macos") {
            &[
                "/opt/homebrew/lib/libmpv.2.dylib",
                "/opt/homebrew/lib/libmpv.dylib",
                "/usr/local/lib/libmpv.2.dylib",
                "libmpv.2.dylib",
                "libmpv.dylib",
            ]
        } else if cfg!(target_os = "windows") {
            &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
        } else {
            &["libmpv.so.2", "libmpv.so"]
        };

        let mut last_err = String::new();
        let mut loaded = None;
        for path in candidates {
            match unsafe { Library::new(path) } {
                Ok(lib) => {
                    loaded = Some(lib);
                    break;
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        let lib = loaded.ok_or_else(|| format!("Failed to load libmpv: {last_err}"))?;

        unsafe {
            let mpv_create: unsafe extern "C" fn() -> *mut c_void = *lib
                .get::<unsafe extern "C" fn() -> *mut c_void>(b"mpv_create\0")
                .map_err(|e| e.to_string())?;
            let mpv_initialize = *lib
                .get::<unsafe extern "C" fn(*mut c_void) -> c_int>(b"mpv_initialize\0")
                .map_err(|e| e.to_string())?;
            let mpv_terminate_destroy = *lib
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_terminate_destroy\0")
                .map_err(|e| e.to_string())?;
            let mpv_set_option_string = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int>(
                    b"mpv_set_option_string\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_command = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *mut *const c_char) -> c_int>(
                    b"mpv_command\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_set_property = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int>(
                    b"mpv_set_property\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_set_property_string = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int>(
                    b"mpv_set_property_string\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_get_property = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int>(
                    b"mpv_get_property\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_render_context_create =
                *lib.get::<unsafe extern "C" fn(
                    *mut *mut c_void,
                    *mut c_void,
                    *mut MpvRenderParam,
                ) -> c_int>(b"mpv_render_context_create\0")
                    .map_err(|e| e.to_string())?;
            let mpv_render_context_set_update_callback =
                *lib.get::<unsafe extern "C" fn(
                    *mut c_void,
                    unsafe extern "C" fn(*mut c_void),
                    *mut c_void,
                )>(b"mpv_render_context_set_update_callback\0")
                    .map_err(|e| e.to_string())?;
            let mpv_render_context_update = *lib
                .get::<unsafe extern "C" fn(*mut c_void) -> u64>(b"mpv_render_context_update\0")
                .map_err(|e| e.to_string())?;
            let mpv_render_context_render = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int>(
                    b"mpv_render_context_render\0",
                )
                .map_err(|e| e.to_string())?;
            let mpv_render_context_free = *lib
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_render_context_free\0")
                .map_err(|e| e.to_string())?;

            let handle = mpv_create();
            if handle.is_null() {
                return Err("mpv_create returned null".into());
            }

            let raw = Self {
                session: Session::new(0, 0., true, false),
                preset: "off".into(),
                original_scaling: None,
                _lib: lib,
                _gl_lib: None,
                handle,
                render_ctx: ptr::null_mut(),
                mpv_terminate_destroy,
                mpv_set_option_string,
                mpv_command,
                mpv_set_property,
                mpv_set_property_string,
                mpv_get_property,
                mpv_render_context_create,
                mpv_render_context_set_update_callback,
                mpv_render_context_update,
                mpv_render_context_render,
                mpv_render_context_free,
            };

            if let Some(hwnd) = parent {
                // mpv owns a child window and tracks the Tauri client's size.
                raw.set_opt("wid", &hwnd.to_string());
                raw.set_opt("vo", "gpu-next");
                raw.set_opt("gpu-api", "d3d11");
                raw.set_opt("input-cursor", "no");
            } else {
                raw.set_opt("vo", "libmpv");
            }
            // mpv probes direct decoder interop first (VideoToolbox on CGL,
            // D3D11VA on D3D11), then copy-back and software decoding. WGL
            // cannot assume D3D11 sharing. Allow bypassing faulty interop.
            if enabled("MOVEX_HWDEC_COPY") {
                raw.set_opt("hwdec", "auto-copy-safe");
            } else {
                raw.set_opt("hwdec", "auto-safe");
            }
            raw.set_opt("fbo-format", "rgba8");
            raw.set_opt("panscan", "1");
            raw.set_opt("keep-open", "yes");
            raw.set_opt("osc", "no");
            raw.set_opt("input-default-bindings", "no");
            raw.set_opt("input-vo-keyboard", "no");
            raw.set_opt("sub-auto", "fuzzy");
            raw.set_opt("cache", "yes");
            // On network streams cache-secs can extend the demuxer window.
            // Bound both by time and by compressed packet bytes, never by
            // changing the selected video track, decode precision or frame rate.
            let readahead = std::env::var("MOVEX_READAHEAD").ok();
            let seconds = match readahead.as_deref() {
                Some(s @ ("10" | "20")) => s,
                _ => "30",
            };
            raw.set_opt("demuxer-readahead-secs", seconds);
            raw.set_opt("cache-secs", seconds);
            raw.set_opt(
                "demuxer-max-bytes",
                match std::env::var("MOVEX_CACHE_MIB").as_deref() {
                    Ok("32") => "32MiB",
                    Ok("150") => "150MiB",
                    _ => "64MiB",
                },
            );
            raw.set_opt("demuxer-max-back-bytes", "16MiB");
            raw.set_opt("demuxer-donate-buffer", "no");
            raw.set_opt("cache-pause", "yes");
            raw.set_opt("cache-pause-wait", "3");

            let rc = (mpv_initialize)(raw.handle);
            if rc < 0 {
                return Err(format!("mpv_initialize failed with code {rc}"));
            }

            Ok(raw)
        }
    }

    /// Must be called on the thread where the OpenGL context is current.
    unsafe fn init_gl_render_context(
        &mut self,
        update_cb: unsafe extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    ) -> Result<(), String> {
        if !self.render_ctx.is_null() {
            return Ok(());
        }

        let gl_lib = Box::new(
            Library::new("/System/Library/Frameworks/OpenGL.framework/OpenGL")
                .map_err(|e| format!("Failed to load OpenGL.framework: {e}"))?,
        );
        let gl_lib_ptr = &*gl_lib as *const Library as *mut c_void;

        let api_type = CString::new("opengl").unwrap();
        let mut init_params = MpvOpenglInitParams {
            get_proc_address: gl_get_proc_address,
            get_proc_address_ctx: gl_lib_ptr,
        };

        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: &mut init_params as *mut MpvOpenglInitParams as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        let mut ctx: *mut c_void = ptr::null_mut();
        let rc = (self.mpv_render_context_create)(&mut ctx, self.handle, params.as_mut_ptr());
        if rc < 0 || ctx.is_null() {
            return Err(format!("mpv_render_context_create failed with code {rc}"));
        }

        (self.mpv_render_context_set_update_callback)(ctx, update_cb, cb_ctx);
        self._gl_lib = Some(gl_lib);
        self.render_ctx = ctx;
        Ok(())
    }

    unsafe fn render_gl_frame(&self, width: i32, height: i32, redraw: bool) -> bool {
        if self.render_ctx.is_null() || self._gl_lib.is_none() || width <= 0 || height <= 0 {
            return false;
        }
        let flags = (self.mpv_render_context_update)(self.render_ctx);
        if !redraw && (flags & 1) == 0 {
            return false;
        }
        let mut fbo = MpvOpenglFbo {
            fbo: 0,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip_y: c_int = 1;
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                data: &mut fbo as *mut MpvOpenglFbo as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_FLIP_Y,
                data: &mut flip_y as *mut c_int as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        (self.mpv_render_context_render)(self.render_ctx, params.as_mut_ptr());
        true
    }

    fn set_opt(&self, key: &str, val: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
            unsafe {
                (self.mpv_set_option_string)(self.handle, k.as_ptr(), v.as_ptr());
            }
        }
    }

    fn command(&self, args: &[&str]) -> Result<(), String> {
        let cstrings: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.mpv_command)(self.handle, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(format!("mpv command failed: {rc}"))
        } else {
            Ok(())
        }
    }

    fn set_double(&self, prop: &str, mut val: f64) {
        if let Ok(k) = CString::new(prop) {
            unsafe {
                (self.mpv_set_property)(
                    self.handle,
                    k.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    &mut val as *mut f64 as *mut c_void,
                );
            }
        }
    }

    fn set_flag(&self, prop: &str, val: bool) {
        if let Ok(k) = CString::new(prop) {
            let mut flag: c_int = if val { 1 } else { 0 };
            unsafe {
                (self.mpv_set_property)(
                    self.handle,
                    k.as_ptr(),
                    MPV_FORMAT_FLAG,
                    &mut flag as *mut c_int as *mut c_void,
                );
            }
        }
    }

    fn string(&self, key: &str) -> Option<String> {
        let name = CString::new(key).ok()?;
        unsafe {
            let free = self
                ._lib
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\0")
                .ok()?;
            let mut out: *mut c_char = ptr::null_mut();
            if (self.mpv_get_property)(self.handle, name.as_ptr(), 1, ptr::addr_of_mut!(out).cast())
                < 0
                || out.is_null()
            {
                return None;
            }
            let value = CStr::from_ptr(out).to_string_lossy().into_owned();
            free(out.cast());
            Some(value)
        }
    }

    fn set_str(&self, prop: &str, val: &str) -> Result<(), String> {
        let k = CString::new(prop).map_err(|e| e.to_string())?;
        let v = CString::new(val).map_err(|e| e.to_string())?;
        if unsafe { (self.mpv_set_property_string)(self.handle, k.as_ptr(), v.as_ptr()) } < 0 {
            return Err(format!("mpv rejected {prop}"));
        }
        Ok(())
    }

    fn apply_shaders(&mut self, preset: &str, chain: &str) -> Result<(), String> {
        let keys = ["scale", "cscale", "dscale", "glsl-shaders"];
        let read = |key| self.string(key).ok_or_else(|| format!("Cannot read {key}"));
        let previous = [
            read(keys[0])?,
            read(keys[1])?,
            read(keys[2])?,
            read(keys[3])?,
        ];
        let scale = if cfg!(target_os = "macos") {
            "spline36"
        } else {
            "ewa_lanczossharp"
        };
        let next = if preset == "off" {
            // Different libmpv versions ship different defaults. Restore all
            // four settings as they were before the first active preset.
            self.original_scaling
                .as_ref()
                .ok_or("Missing initial scaling settings")?
                .each_ref()
                .map(String::as_str)
        } else {
            [scale, scale, "mitchell", chain]
        };
        for (i, key) in keys.iter().enumerate() {
            if previous[i] != next[i] {
                if let Err(e) = self.set_str(key, next[i]) {
                    for j in (0..i).rev() {
                        let _ = self.set_str(keys[j], &previous[j]);
                    }
                    return Err(e);
                }
            }
        }
        if preset == "off" {
            self.original_scaling = None;
        } else if self.original_scaling.is_none() {
            self.original_scaling = Some(previous);
        }
        self.preset = preset.into();
        self.session.state.preset = self.preset.clone();
        self.session.dirty = true;
        self.trace("preset");
        Ok(())
    }

    fn get_double(&self, prop: &str) -> Option<f64> {
        let k = CString::new(prop).ok()?;
        let mut out: f64 = 0.0;
        let rc = unsafe {
            (self.mpv_get_property)(
                self.handle,
                k.as_ptr(),
                MPV_FORMAT_DOUBLE,
                &mut out as *mut f64 as *mut c_void,
            )
        };
        if rc >= 0 {
            Some(out)
        } else {
            None
        }
    }

    fn get_flag(&self, prop: &str) -> Option<bool> {
        let k = CString::new(prop).ok()?;
        let mut out: c_int = 0;
        let rc = unsafe {
            (self.mpv_get_property)(
                self.handle,
                k.as_ptr(),
                MPV_FORMAT_FLAG,
                &mut out as *mut c_int as *mut c_void,
            )
        };
        if rc >= 0 {
            Some(out != 0)
        } else {
            None
        }
    }
}

#[derive(Default)]
pub struct PlayerController {
    // Drop the worker before the final Arc to libmpv.
    worker: Mutex<(u64, Option<events::Worker>)>,
    // The GPU thread must free its render context before libmpv is unloaded.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    gpu: std::sync::OnceLock<gpu::Worker>,
    mpv: Arc<Mutex<Option<MpvRaw>>>,
    render_lock: Mutex<()>,
}

impl PlayerController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ensure_created(&self, parent: Option<isize>) -> Result<(), String> {
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        if guard.is_none() {
            *guard = Some(MpvRaw::create_libmpv(parent)?);
        }
        Ok(())
    }

    /// Initializes a caller-owned OpenGL surface.
    ///
    /// # Safety
    /// The caller must keep the OpenGL context current on this thread during
    /// initialization, rendering and teardown. The callback and its data must
    /// remain valid until the render context is freed.
    pub unsafe fn init_gl_render(
        self: &Arc<Self>,
        update_cb: unsafe extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    ) -> Result<(), String> {
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not created")?;
        if self.has_gpu_surface() || (!mpv.render_ctx.is_null() && mpv._gl_lib.is_none()) {
            return Err("The player already owns a video surface".into());
        }
        mpv.init_gl_render_context(update_cb, cb_ctx)
    }

    /// # Safety
    /// The context passed to `init_gl_render` must be current on the calling thread.
    pub unsafe fn render_gl_frame(&self, width: i32, height: i32, redraw: bool) -> bool {
        let _rl = self.render_lock.lock();
        if let Ok(guard) = self.mpv.lock() {
            if let Some(mpv) = guard.as_ref() {
                return mpv.render_gl_frame(width, height, redraw);
            }
        }
        false
    }

    pub fn load_url(
        &self,
        url: &str,
        id: u64,
        resume: f64,
        paused: bool,
        emit: impl Fn(PlayerStateDto) + Send + 'static,
    ) -> Result<(), String> {
        let mut active = self.worker.lock().map_err(|e| e.to_string())?;
        if id <= active.0 {
            return Err("Session expired".into());
        }
        active.0 = id;
        active.1.take();
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not initialized")?;
        let _ = mpv.command(&["stop"]);
        mpv.session = Session::new(id, resume, paused, enabled("MOVEX_PLAYER_ADAPTIVE"));
        mpv.session.state.preset = mpv.preset.clone();
        mpv.session.state.volume = mpv.get_double("volume").unwrap_or(100.);
        mpv.session.state.speed = mpv.get_double("speed").unwrap_or(1.);
        mpv.set_flag("pause", true);
        mpv.set_double("cache-pause-wait", 3.);
        let worker = events::Worker::start(mpv, self.mpv.clone(), emit)?;
        mpv.trace("load");
        let result = mpv.command(&["loadfile", url, "replace"]);
        drop(guard);
        result?;
        active.1 = Some(worker);
        Ok(())
    }

    pub fn set_pause(&self, id: u64, order: u64, paused: bool) -> Result<(), String> {
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not initialized")?;
        let s = &mut mpv.session;
        if !s.accepts_event(id) || order <= s.pause_order {
            return Ok(());
        }
        s.pause_order = order;
        s.state.paused = paused;
        s.force = !paused;
        s.dirty = true;
        if s.released {
            mpv.set_flag("pause", paused);
        }
        mpv.trace("pause_command");
        Ok(())
    }

    pub fn seek(&self, id: u64, order: u64, pos: f64, quick: bool) -> Result<(), String> {
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not initialized")?;
        let s = &mut mpv.session;
        if !s.accept_seek(id, order) {
            return Ok(());
        }
        s.resume = pos;
        if !s.loaded {
            return Ok(());
        }
        if !s.released {
            s.transition(Phase::Restoring);
        }
        s.reset_progress(std::time::Instant::now());
        mpv.trace("seek");
        mpv.seek_to(pos, quick)
    }

    pub fn set_volume(&self, volume: f64) -> Result<(), String> {
        let guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_ref().ok_or("Player not initialized")?;
        mpv.set_double("volume", volume.clamp(0.0, 150.0));
        Ok(())
    }

    pub fn set_fill(&self, fill: bool) -> Result<(), String> {
        let guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_ref().ok_or("Player not initialized")?;
        mpv.set_str("panscan", if fill { "1" } else { "0" })
    }

    pub fn set_speed(&self, speed: f64) -> Result<(), String> {
        let guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_ref().ok_or("Player not initialized")?;
        mpv.set_double("speed", speed.clamp(0.25, 4.0));
        Ok(())
    }

    pub fn set_anime4k(
        &self,
        preset: &str,
        shader_dir: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        let mpv = guard.as_mut().ok_or("Player not initialized")?;
        if mpv.preset == preset {
            return Ok(());
        }
        if preset == "off" {
            return mpv.apply_shaders(preset, "");
        }
        if !mpv.render_ctx.is_null() && mpv._gl_lib.is_none() {
            return Err("Anime4K requires GPU rendering".into());
        }
        let files: &[&str] = match preset {
            "mode_a_fast" => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_M.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_S.glsl",
            ],
            "mode_b_fast" => &[
                "Anime4K_Clamp_Highlights.glsl",
                "Anime4K_Restore_CNN_Soft_M.glsl",
                "Anime4K_Upscale_CNN_x2_M.glsl",
                "Anime4K_AutoDownscalePre_x2.glsl",
                "Anime4K_AutoDownscalePre_x4.glsl",
                "Anime4K_Upscale_CNN_x2_S.glsl",
            ],
            "mode_a_hq" | "hq" => {
                if cfg!(target_os = "macos") {
                    &[
                        "Anime4K_Clamp_Highlights.glsl",
                        "Anime4K_Restore_CNN_L.glsl",
                        "Anime4K_Upscale_CNN_x2_L.glsl",
                        "Anime4K_AutoDownscalePre_x2.glsl",
                        "Anime4K_AutoDownscalePre_x4.glsl",
                        "Anime4K_Upscale_CNN_x2_S.glsl",
                    ]
                } else {
                    &[
                        "Anime4K_Clamp_Highlights.glsl",
                        "Anime4K_Restore_CNN_VL.glsl",
                        "Anime4K_Upscale_CNN_x2_VL.glsl",
                        "Anime4K_Restore_CNN_M.glsl",
                        "Anime4K_AutoDownscalePre_x2.glsl",
                        "Anime4K_AutoDownscalePre_x4.glsl",
                        "Anime4K_Upscale_CNN_x2_M.glsl",
                    ]
                }
            }
            "mode_c_hq" => {
                if cfg!(target_os = "macos") {
                    &[
                        "Anime4K_Clamp_Highlights.glsl",
                        "Anime4K_Upscale_Denoise_CNN_x2_L.glsl",
                        "Anime4K_AutoDownscalePre_x2.glsl",
                        "Anime4K_AutoDownscalePre_x4.glsl",
                        "Anime4K_Restore_CNN_S.glsl",
                        "Anime4K_Upscale_CNN_x2_S.glsl",
                    ]
                } else {
                    &[
                        "Anime4K_Clamp_Highlights.glsl",
                        "Anime4K_Upscale_Denoise_CNN_x2_VL.glsl",
                        "Anime4K_AutoDownscalePre_x2.glsl",
                        "Anime4K_AutoDownscalePre_x4.glsl",
                        "Anime4K_Restore_CNN_M.glsl",
                        "Anime4K_Upscale_CNN_x2_M.glsl",
                    ]
                }
            }
            _ => return Err("Unknown preset".into()),
        };
        let Some(dir) = shader_dir else {
            return Err("Anime4K shader directory not found".into());
        };

        let mut paths = Vec::with_capacity(files.len());
        for f in files {
            let full = dir.join(f);
            if !full.is_file() {
                return Err(format!("Missing Anime4K shader: {}", full.display()));
            }
            paths.push(full.to_string_lossy().to_string());
        }

        let sep = if cfg!(target_os = "windows") {
            ";"
        } else {
            ":"
        };
        let joined = paths.join(sep);
        mpv.apply_shaders(preset, &joined)
    }

    pub fn stop(&self, id: u64) -> Result<bool, String> {
        let mut active = self.worker.lock().map_err(|e| e.to_string())?;
        if id < active.0 {
            return Ok(false);
        }
        active.0 = id;
        active.1.take();
        let mut guard = self.mpv.lock().map_err(|e| e.to_string())?;
        if let Some(mpv) = guard.as_mut() {
            mpv.session.transition(Phase::Closed);
            mpv.trace("stop");
            mpv.session.state = PlayerStateDto::default();
            mpv.command(&["stop"])?;
        }
        drop(guard);
        #[cfg(target_os = "macos")]
        if let Some(worker) = self.gpu.get() {
            worker.release_surfaces();
        }
        Ok(true)
    }

    pub fn get_state(&self) -> PlayerStateDto {
        self.mpv
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|m| m.session.state.clone()))
            .unwrap_or_default()
    }
}

mod surface;
#[cfg(target_os = "macos")]
pub use surface::SharedFrame;
