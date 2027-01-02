mod accounts;
mod catalog_store;
mod catalog_sync;
mod image_cache;
mod library_store;
mod player;
mod providers;
mod torrent;

use image_cache::{decode_query_url, ImageCache, ImageCacheStats};
use movex_shared::{Episode, SearchFilter, StreamSource, TitleDetails, TitleSummary};
#[cfg(all(windows, feature = "rust-player"))]
use player::router::Router as PlayerController;
#[cfg(not(all(windows, feature = "rust-player")))]
use player::PlayerController;
use player::PlayerStateDto;
use providers::{
    anilibria::{AniLibriaProvider, TorrentReleaseDto},
    AnimeProvider,
};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::{
    ffi::c_void,
    sync::atomic::{AtomicIsize, Ordering},
};
use tauri::{http::Response, Manager, State, WebviewWindow};
use torrent::{TorrentCacheStats, TorrentManager, TorrentSessionDto};

struct AppCoreState {
    stopped: tokio::sync::watch::Sender<u64>,
    provider: Arc<AniLibriaProvider>,
    http: reqwest::Client,
    player: Arc<PlayerController>,
    #[cfg(target_os = "macos")]
    video_view_ptr: AtomicIsize,
    image_cache: Arc<ImageCache>,
    torrent: Arc<TorrentManager>,
}

#[tauri::command]
async fn discovery_page(
    state: State<'_, AppCoreState>,
    page: u32,
) -> Result<serde_json::Value, String> {
    state.provider.discovery(page).await
}

#[tauri::command]
async fn search_anime(
    state: State<'_, AppCoreState>,
    query: Option<String>,
) -> Result<Vec<TitleSummary>, String> {
    let _ = state.provider.id();
    state
        .provider
        .search(SearchFilter {
            query,
            ..Default::default()
        })
        .await
}

#[tauri::command]
async fn title_bundle(
    state: State<'_, AppCoreState>,
    id: String,
) -> Result<(TitleDetails, Vec<Episode>), String> {
    state.provider.title_bundle(&id).await
}

#[tauri::command]
async fn unified_catalog(
    state: State<'_, AppCoreState>,
    server_url: String,
) -> Result<String, String> {
    state
        .http
        .get(format!("{}/api/catalog", server_url.trim_end_matches('/')))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "server_unavailable")?
        .text()
        .await
        .map_err(|_| "provider_error".into())
}

#[tauri::command]
async fn get_stream_sources(
    state: State<'_, AppCoreState>,
    title_id: String,
    episode_number: u32,
    episode_id: Option<String>,
    session_id: u64,
) -> Result<Vec<StreamSource>, String> {
    let mut stopped = state.stopped.subscribe();
    tokio::select! {
        _ = stopped.wait_for(|id| *id >= session_id) => Err("Cancelled".into()),
        result = state.provider.get_stream_sources(&title_id,episode_number,episode_id.as_deref()) => result,
    }
}

#[tauri::command]
async fn kodik_search(
    state: State<'_, AppCoreState>,
    server_url: String,
    title: Option<String>,
    material_id: Option<String>,
    shikimori_id: Option<String>,
    kinopoisk_id: Option<String>,
    types: Option<String>,
) -> Result<serde_json::Value, String> {
    let url = format!("{}/api/kodik/search", server_url.trim_end_matches('/'));
    let mut query: Vec<(&str, String)> = Vec::new();
    if let Some(id) = material_id {
        query.push(("id", id));
    }
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        query.push(("title", t));
    }
    if let Some(id) = shikimori_id.filter(|s| !s.trim().is_empty()) {
        query.push(("shikimori_id", id));
    }
    if let Some(kp) = kinopoisk_id.filter(|s| !s.trim().is_empty()) {
        query.push(("kinopoisk_id", kp));
    }
    if let Some(tp) = types.filter(|s| !s.trim().is_empty()) {
        query.push(("types", tp));
    }

    kodik_request(&state.http, &url, &query).await
}

#[tauri::command]
async fn kodik_list(
    state: State<'_, AppCoreState>,
    server_url: String,
    types: Option<String>,
    limit: Option<u32>,
    next: Option<String>,
) -> Result<serde_json::Value, String> {
    let url = format!("{}/api/kodik/list", server_url.trim_end_matches('/'));
    let mut query: Vec<(&str, String)> = Vec::new();
    if let Some(tp) = types.filter(|s| !s.trim().is_empty()) {
        query.push(("types", tp));
    }
    if let Some(l) = limit {
        query.push(("limit", l.to_string()));
    }
    if let Some(n) = next.filter(|s| !s.trim().is_empty()) {
        query.push(("next", n));
    }

    kodik_request(&state.http, &url, &query).await
}

async fn kodik_request(
    http: &reqwest::Client,
    url: &str,
    query: &[(&str, String)],
) -> Result<serde_json::Value, String> {
    let resp = http
        .get(url)
        .query(query)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| "server_unavailable")?;

    let status = resp.status();
    let body: serde_json::Value = resp.json().await.map_err(|_| "provider_error")?;
    if !status.is_success() || !body["results"].is_array() {
        if body["error"]
            .as_str()
            .is_some_and(|e| e.contains("KODIK_API_TOKEN"))
        {
            return Err("provider_not_configured".into());
        }
        return Err("provider_error".into());
    }
    Ok(body)
}

#[tauri::command]
async fn extract_kodik_streams(
    state: State<'_, AppCoreState>,
    embed_url: String,
    session_id: u64,
) -> Result<Vec<StreamSource>, String> {
    let mut stopped = state.stopped.subscribe();
    tokio::select! {
        _ = stopped.wait_for(|id| *id >= session_id) => Err("Cancelled".into()),
        result = providers::kodik::extract_m3u8_sources(&state.http,&embed_url) => result,
    }
}

#[tauri::command]
async fn check_server_health(
    state: State<'_, AppCoreState>,
    server_url: String,
) -> Result<bool, String> {
    let url = format!("{}/health", server_url.trim_end_matches('/'));
    let res = state
        .http
        .get(url)
        .timeout(std::time::Duration::from_secs(3))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok(res.status().is_success())
}

#[cfg(target_os = "macos")]
mod macos_gl {
    use super::*;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSColor, NSView, NSWindow, NSWindowOrderingMode,
    };
    use objc2_foundation::NSRect;
    use std::sync::atomic::{AtomicBool, AtomicI32};
    use std::sync::{Condvar, Mutex, OnceLock};

    #[link(name = "OpenGL", kind = "framework")]
    extern "C" {
        fn CGLLockContext(ctx: *mut c_void) -> i32;
        fn CGLUnlockContext(ctx: *mut c_void) -> i32;
    }

    struct CglLockGuard(*mut c_void);

    impl CglLockGuard {
        unsafe fn lock(cgl_ctx: *mut c_void) -> Self {
            if !cgl_ctx.is_null() {
                CGLLockContext(cgl_ctx);
            }
            Self(cgl_ctx)
        }
    }

    impl Drop for CglLockGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CGLUnlockContext(self.0);
                }
            }
        }
    }

    struct RenderShared {
        player: Arc<PlayerController>,
        gl_ctx: usize,
        cgl_ctx: usize,
        backing_w: AtomicI32,
        backing_h: AtomicI32,
        hidden: AtomicBool,
        redraw: AtomicBool,
        dirty: Mutex<bool>,
        cv: Condvar,
    }

    static RENDER_SHARED: OnceLock<Arc<RenderShared>> = OnceLock::new();

    unsafe extern "C" fn on_mpv_update(ctx: *mut c_void) {
        if ctx.is_null() {
            return;
        }
        let shared = &*(ctx as *const RenderShared);
        if let Ok(mut dirty) = shared.dirty.lock() {
            *dirty = true;
            shared.cv.notify_one();
        }
    }

    pub fn update_size_from_window(window: &WebviewWindow, ptr_store: &AtomicIsize) {
        let Some(shared) = RENDER_SHARED.get().cloned() else {
            return;
        };
        let existing = ptr_store.load(Ordering::SeqCst);
        if existing == 0 {
            return;
        }
        let _ = window.with_webview(move |_| unsafe {
            let view = existing as *mut AnyObject;
            let bounds: NSRect = msg_send![view, bounds];
            let backing: NSRect = msg_send![view, convertRectToBacking: bounds];
            let w = backing.size.width.round() as i32;
            let h = backing.size.height.round() as i32;
            let prev_w = shared.backing_w.swap(w, Ordering::Release);
            let prev_h = shared.backing_h.swap(h, Ordering::Release);
            if prev_w != w || prev_h != h || shared.redraw.load(Ordering::Acquire) {
                shared.redraw.store(true, Ordering::Release);
                let gl_ctx = shared.gl_ctx as *mut AnyObject;
                let cgl_ctx = shared.cgl_ctx as *mut c_void;
                if !gl_ctx.is_null() {
                    let _gl = CglLockGuard::lock(cgl_ctx);
                    let _: () = msg_send![gl_ctx, update];
                }
                if let Ok(mut dirty) = shared.dirty.lock() {
                    *dirty = true;
                    shared.cv.notify_one();
                }
            }
        });
    }

    pub fn ensure_video_view(
        window: &WebviewWindow,
        ptr_store: &AtomicIsize,
        player: &Arc<PlayerController>,
    ) -> Result<(), String> {
        let existing = ptr_store.load(Ordering::SeqCst);
        if existing != 0 {
            if let Some(shared) = RENDER_SHARED.get() {
                shared.hidden.store(false, Ordering::Release);
                shared.redraw.store(true, Ordering::Release);
            }
            let _ = window.with_webview(move |_| unsafe {
                let view = existing as *mut AnyObject;
                let _: () = msg_send![view, setHidden: Bool::NO];
            });
            update_size_from_window(window, ptr_store);
            return Ok(());
        }

        let player_clone = Arc::clone(player);
        let (tx, rx) = std::sync::mpsc::channel::<Result<isize, String>>();

        window
            .with_webview(move |webview| {
                let res = (|| -> Result<isize, String> {
                    let _mtm = MainThreadMarker::new().ok_or("Not on main thread")?;
                    unsafe {
                        let ns_window = &*(webview.ns_window() as *const NSWindow);
                        ns_window.setBackgroundColor(Some(&NSColor::blackColor()));
                        let wk_view = &*(webview.inner() as *const NSView);
                        let content_view = ns_window
                            .contentView()
                            .ok_or("NSWindow has no contentView")?;

                        let bounds = content_view.bounds();

                        let pf_cls = AnyClass::get(c"NSOpenGLPixelFormat")
                            .ok_or("NSOpenGLPixelFormat class not found")?;
                        // NSOpenGLPFAOpenGLProfile(99), NSOpenGLProfileVersion3_2Core(0x3200),
                        // NSOpenGLPFADoubleBuffer(5), NSOpenGLPFAAccelerated(73)
                        let attrs: [u32; 5] = [99, 0x3200, 5, 73, 0];
                        let pf_alloc: *mut AnyObject = msg_send![pf_cls, alloc];
                        let pf: *mut AnyObject =
                            msg_send![pf_alloc, initWithAttributes: attrs.as_ptr()];
                        if pf.is_null() {
                            return Err("Failed to create NSOpenGLPixelFormat".into());
                        }

                        let view_cls =
                            AnyClass::get(c"NSOpenGLView").ok_or("NSOpenGLView class not found")?;
                        let gl_view_alloc: *mut AnyObject = msg_send![view_cls, alloc];
                        let gl_view: *mut AnyObject =
                            msg_send![gl_view_alloc, initWithFrame: bounds, pixelFormat: pf];
                        if gl_view.is_null() {
                            return Err("Failed to create NSOpenGLView".into());
                        }

                        let _: () =
                            msg_send![gl_view, setWantsBestResolutionOpenGLSurface: Bool::YES];
                        let ns_gl_view = &*(gl_view as *const NSView);
                        ns_gl_view.setAutoresizingMask(
                            NSAutoresizingMaskOptions::ViewWidthSizable
                                | NSAutoresizingMaskOptions::ViewHeightSizable,
                        );

                        content_view.addSubview_positioned_relativeTo(
                            ns_gl_view,
                            NSWindowOrderingMode::Below,
                            Some(wk_view),
                        );

                        let gl_ctx: *mut AnyObject = msg_send![gl_view, openGLContext];
                        if gl_ctx.is_null() {
                            return Err("NSOpenGLView has no openGLContext".into());
                        }
                        // Enable VSync on the OpenGL context
                        let swap_interval: i32 = 1;
                        let _: () = msg_send![
                            gl_ctx,
                            setValues: &swap_interval as *const i32,
                            forParameter: 222isize
                        ];
                        // Ensure context is NOT current on the main thread
                        let ctx_cls = AnyClass::get(c"NSOpenGLContext")
                            .ok_or("NSOpenGLContext class not found")?;
                        let _: () = msg_send![ctx_cls, clearCurrentContext];

                        let backing: NSRect = msg_send![gl_view, convertRectToBacking: bounds];
                        let init_w = backing.size.width.round() as i32;
                        let init_h = backing.size.height.round() as i32;

                        player_clone.ensure_created(None)?;

                        let cgl_ctx: *mut c_void = msg_send![gl_ctx, CGLContextObj];
                        let shared = Arc::new(RenderShared {
                            player: Arc::clone(&player_clone),
                            gl_ctx: gl_ctx as usize,
                            cgl_ctx: cgl_ctx as usize,
                            backing_w: AtomicI32::new(init_w),
                            backing_h: AtomicI32::new(init_h),
                            hidden: AtomicBool::new(false),
                            redraw: AtomicBool::new(true),
                            dirty: Mutex::new(false),
                            cv: Condvar::new(),
                        });
                        let _ = RENDER_SHARED.set(Arc::clone(&shared));

                        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), String>>();
                        let thread_shared = Arc::clone(&shared);
                        let cb_ptr = Arc::as_ptr(&shared) as usize;

                        std::thread::Builder::new()
                            .name("movex-gl-render".into())
                            .spawn(move || {
                                let gl_ctx = thread_shared.gl_ctx as *mut AnyObject;
                                let _: () = msg_send![gl_ctx, makeCurrentContext];
                                let init_res = thread_shared
                                    .player
                                    .init_gl_render(on_mpv_update, cb_ptr as *mut c_void);
                                let _ = init_tx.send(init_res);

                                loop {
                                    let mut dirty = thread_shared.dirty.lock().unwrap();
                                    while !*dirty {
                                        dirty = thread_shared.cv.wait(dirty).unwrap();
                                    }
                                    *dirty = false;
                                    drop(dirty);

                                    if thread_shared.hidden.load(Ordering::Acquire) {
                                        continue;
                                    }
                                    let w = thread_shared.backing_w.load(Ordering::Acquire);
                                    let h = thread_shared.backing_h.load(Ordering::Acquire);
                                    if w > 0 && h > 0 {
                                        let _gl = CglLockGuard::lock(
                                            thread_shared.cgl_ctx as *mut c_void,
                                        );
                                        if thread_shared.player.render_gl_frame(
                                            w,
                                            h,
                                            thread_shared.redraw.swap(false, Ordering::AcqRel),
                                        ) {
                                            let _: () = msg_send![gl_ctx, flushBuffer];
                                        }
                                    }
                                }
                            })
                            .map_err(|e| format!("Failed to spawn GL render thread: {e}"))?;

                        init_rx.recv().map_err(|e| e.to_string())??;

                        Ok(gl_view as isize)
                    }
                })();
                let _ = tx.send(res);
            })
            .map_err(|e| e.to_string())?;

        let view_ptr = rx.recv().map_err(|e| e.to_string())??;
        ptr_store.store(view_ptr, Ordering::SeqCst);
        Ok(())
    }

    pub fn hide_video_view(window: &WebviewWindow, ptr_store: &AtomicIsize) {
        if let Some(shared) = RENDER_SHARED.get() {
            shared.hidden.store(true, Ordering::Release);
        }
        let existing = ptr_store.load(Ordering::SeqCst);
        if existing != 0 {
            let _ = window.with_webview(move |_| unsafe {
                let view = existing as *mut AnyObject;
                let _: () = msg_send![view, setHidden: Bool::YES];
            });
        }
    }
}

#[tauri::command]
async fn player_load(
    window: WebviewWindow,
    state: State<'_, AppCoreState>,
    url: String,
    session_id: u64,
    resume: f64,
    paused: bool,
    events: bool,
    torrent: Option<bool>,
) -> Result<(), String> {
    use tauri::Emitter;
    let emit = move |window: WebviewWindow| {
        move |snapshot: PlayerStateDto| {
            if events {
                let _ = window.emit("player-state", snapshot);
            }
        }
    };
    #[cfg(all(windows, feature = "rust-player"))]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        state.player.load(
            hwnd.0 as isize,
            torrent.unwrap_or(false),
            url,
            session_id,
            resume,
            paused,
            emit(window),
        )
    }
    #[cfg(not(all(windows, feature = "rust-player")))]
    {
        let _ = torrent;
        #[cfg(target_os = "macos")]
        macos_gl::ensure_video_view(&window, &state.video_view_ptr, &state.player)?;

        #[cfg(target_os = "windows")]
        {
            let hwnd = window.hwnd().map_err(|e| e.to_string())?;
            state.player.ensure_created(Some(hwnd.0 as isize))?;
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = window;
            state.player.ensure_created(None)?;
        }

        state
            .player
            .load_url(&url, session_id, resume, paused, emit(window))
    }
}

#[tauri::command]
fn player_config() -> serde_json::Value {
    serde_json::json!({
        "rustPlayer": cfg!(all(windows, feature = "rust-player")),
        "events": std::env::var("MOVEX_PLAYER_EVENTS").as_deref() == Ok("1"),
        "trace": std::env::var("MOVEX_PLAYER_TRACE").as_deref() == Ok("1")
    })
}

#[tauri::command]
async fn player_mark(session_id: u64, event: String, ms: f64) {
    if std::env::var("MOVEX_PLAYER_TRACE").as_deref() != Ok("1")
        || !matches!(
            event.as_str(),
            "action"
                | "source_request"
                | "source"
                | "load"
                | "uncovered"
                | "progress"
                | "error"
                | "pause_input"
                | "pause_paint"
                | "seek_input"
                | "close"
        )
    {
        return;
    }
    player::write_trace(serde_json::json!({
        "session_id": session_id, "web_ms": ms, "event": event
    }));
}

#[tauri::command]
async fn player_set_pause(
    state: State<'_, AppCoreState>,
    session_id: u64,
    order: u64,
    paused: bool,
) -> Result<(), String> {
    state.player.set_pause(session_id, order, paused)
}

#[tauri::command]
async fn player_seek(
    state: State<'_, AppCoreState>,
    session_id: u64,
    order: u64,
    position_sec: f64,
    keyframes: Option<bool>,
) -> Result<(), String> {
    state
        .player
        .seek(session_id, order, position_sec, keyframes.unwrap_or(false))
}

#[tauri::command]
async fn player_set_volume(state: State<'_, AppCoreState>, volume: f64) -> Result<(), String> {
    state.player.set_volume(volume)
}

#[tauri::command]
async fn player_set_fill(state: State<'_, AppCoreState>, fill: bool) -> Result<(), String> {
    state.player.set_fill(fill)
}

#[tauri::command]
async fn player_set_speed(state: State<'_, AppCoreState>, speed: f64) -> Result<(), String> {
    state.player.set_speed(speed)
}

#[tauri::command]
async fn player_set_anime4k(
    app: tauri::AppHandle,
    state: State<'_, AppCoreState>,
    preset: String,
) -> Result<(), String> {
    use tauri::Manager;
    let dev_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("shaders")
        .join("anime4k");
    let res_dir = app
        .path()
        .resource_dir()
        .ok()
        .map(|p| p.join("resources").join("shaders").join("anime4k"));

    let shader_dir = if dev_dir.exists() {
        Some(dev_dir)
    } else {
        res_dir.filter(|p| p.exists())
    };

    state.player.set_anime4k(&preset, shader_dir.as_deref())
}

#[tauri::command]
async fn player_stop(
    window: WebviewWindow,
    state: State<'_, AppCoreState>,
    session_id: u64,
) -> Result<(), String> {
    state.stopped.send_modify(|id| *id = (*id).max(session_id));
    if !state.player.stop(session_id)? {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    macos_gl::hide_video_view(&window, &state.video_view_ptr);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
    Ok(())
}

#[tauri::command]
async fn player_get_state(state: State<'_, AppCoreState>) -> Result<PlayerStateDto, String> {
    Ok(state.player.get_state())
}

#[tauri::command]
async fn get_title_torrents(
    state: State<'_, AppCoreState>,
    id: String,
) -> Result<Vec<TorrentReleaseDto>, String> {
    state.provider.get_torrents(&id).await
}

#[tauri::command]
async fn torrent_open(
    state: State<'_, AppCoreState>,
    url: String,
    fallback_magnet: Option<String>,
) -> Result<TorrentSessionDto, String> {
    state
        .torrent
        .open_torrent(&state.http, &url, fallback_magnet.as_deref())
        .await
}

#[tauri::command]
async fn get_torrent_cache_stats(
    state: State<'_, AppCoreState>,
) -> Result<TorrentCacheStats, String> {
    Ok(state.torrent.cache_stats())
}

#[tauri::command]
async fn clear_torrent_cache(state: State<'_, AppCoreState>) -> Result<(), String> {
    state.torrent.clear_cache().await
}

#[tauri::command]
async fn get_image_cache_stats(state: State<'_, AppCoreState>) -> Result<ImageCacheStats, String> {
    Ok(state.image_cache.stats())
}

#[tauri::command]
async fn set_image_cache_limit(
    app: tauri::AppHandle,
    state: State<'_, AppCoreState>,
    limit_bytes: u64,
) -> Result<ImageCacheStats, String> {
    let config = app.path().app_config_dir().map_err(|e| e.to_string())?;
    let cache = Arc::clone(&state.image_cache);
    tokio::task::spawn_blocking(move || cache.set_limit(&config, limit_bytes))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn clear_image_cache(state: State<'_, AppCoreState>) -> Result<(), String> {
    state.image_cache.clear()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    #[cfg(all(windows, feature = "rust-player"))]
    let context = {
        let mut context = context;
        // GDI may clear the alpha byte when scaling. Keep DWM composition
        // opaque and enable transparency only on the WebView2 overlay below.
        if let Some(main) = context
            .config_mut()
            .app
            .windows
            .iter_mut()
            .find(|w| w.label == "main")
        {
            main.transparent = false;
        }
        context
    };
    let http = reqwest::Client::new();
    let cache_dir = dirs_cache_fallback();
    let torrent_dir = cache_dir.parent().unwrap_or(&cache_dir).join("torrents");
    let image_cache = Arc::new(ImageCache::new(cache_dir, http.clone()));
    let protocol_cache = Arc::clone(&image_cache);

    let core_state = AppCoreState {
        stopped: tokio::sync::watch::channel(0).0,
        provider: Arc::new(AniLibriaProvider::new()),
        http,
        player: Arc::new(PlayerController::new()),
        #[cfg(target_os = "macos")]
        video_view_ptr: AtomicIsize::new(0),
        image_cache,
        torrent: Arc::new(TorrentManager::new(torrent_dir)),
    };

    tauri::Builder::default()
        .manage(core_state)
        .register_asynchronous_uri_scheme_protocol("imgcache", move |_ctx, request, responder| {
            let cache = Arc::clone(&protocol_cache);
            let uri = request.uri().to_string();
            tauri::async_runtime::spawn(async move {
                let Some(target_url) = decode_query_url(&uri) else {
                    let resp = Response::builder()
                        .status(400)
                        .body(b"Missing url param".to_vec())
                        .unwrap();
                    responder.respond(resp);
                    return;
                };

                match cache.get_or_fetch(&target_url).await {
                    Ok((bytes, mime)) => {
                        let resp = Response::builder()
                            .status(200)
                            .header("Content-Type", mime)
                            .header("Cache-Control", "public, max-age=86400")
                            .body(bytes)
                            .unwrap();
                        responder.respond(resp);
                    }
                    Err(err) => {
                        let resp = Response::builder()
                            .status(502)
                            .header("Cache-Control", "no-store")
                            .body(err.into_bytes())
                            .unwrap();
                        responder.respond(resp);
                    }
                }
            });
        })
        .invoke_handler(tauri::generate_handler![
            accounts::profile,
            catalog_sync::catalog_status,
            catalog_sync::catalog_sync,
            catalog_sync::catalog_origin,
            catalog_sync::catalog_title,
            catalog_sync::catalog_page,
            catalog_sync::catalog_resolve,
            search_anime,
            discovery_page,
            title_bundle,
            unified_catalog,
            get_stream_sources,
            kodik_search,
            kodik_list,
            extract_kodik_streams,
            check_server_health,
            player_load,
            player_config,
            player_mark,
            player_set_pause,
            player_seek,
            player_set_volume,
            player_set_fill,
            player_set_speed,
            player_set_anime4k,
            player_stop,
            player_get_state,
            get_image_cache_stats,
            set_image_cache_limit,
            clear_image_cache,
            get_title_torrents,
            torrent_open,
            get_torrent_cache_stats,
            clear_torrent_cache,
        ])
        .setup(|app| {
            let cache = Arc::clone(&app.state::<AppCoreState>().image_cache);
            if let Ok(config) = app.path().app_config_dir() {
                cache.load_limit(&config);
            }
            tauri::async_runtime::spawn_blocking(move || cache.enforce_limit());
            // A failed frontend load must not leave an invisible process running.
            if let Some(main) = app.get_webview_window("main") {
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                    if matches!(main.is_visible(), Ok(false)) {
                        let _ = main.show();
                    }
                });
            }
            // The native player paints the host behind the WebView controls.
            #[cfg(target_os = "windows")]
            if let Some(main) = app.get_webview_window("main") {
                let host = main.as_ref().window();
                host.set_background_color(Some(tauri::window::Color(0, 0, 0, 255)))?;
                #[cfg(feature = "rust-player")]
                main.as_ref()
                    .set_background_color(Some(tauri::window::Color(0, 0, 0, 0)))?;
            }
            // Ensure app_cache_dir exists for consistency
            if let Ok(dir) = app.path().app_cache_dir() {
                let _ = std::fs::create_dir_all(dir.join("images"));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) && window.label() == "main" {
                let state = window.state::<AppCoreState>();
                state.stopped.send_replace(u64::MAX);
                let _ = state.player.stop(u64::MAX);
            }
            #[cfg(target_os = "macos")]
            if let tauri::WindowEvent::Resized(_) = event {
                if let Some(wv) = window.app_handle().get_webview_window(window.label()) {
                    let state = window.state::<AppCoreState>();
                    macos_gl::update_size_from_window(&wv, &state.video_view_ptr);
                }
            }
        })
        .run(context)
        .expect("error while running tauri application");
}

fn dirs_cache_fallback() -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return std::path::PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join("app.movex.desktop")
            .join("images");
    }
    #[cfg(target_os = "windows")]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return std::path::PathBuf::from(local)
            .join("app.movex.desktop")
            .join("cache")
            .join("images");
    }
    std::env::temp_dir().join("movex-image-cache")
}
