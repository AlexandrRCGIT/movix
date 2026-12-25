mod player;
mod providers;

use movex_shared::{Episode, SearchFilter, StreamSource, TitleDetails, TitleSummary};
use player::{PlayerController, PlayerStateDto};
use providers::{anilibria::AniLibriaProvider, AnimeProvider};
#[cfg(target_os = "macos")]
use std::{ffi::c_void, sync::atomic::{AtomicIsize, Ordering}};
use std::sync::Arc;
use tauri::{State, WebviewWindow};

struct AppCoreState {
    provider: Arc<AniLibriaProvider>,
    http: reqwest::Client,
    player: Arc<PlayerController>,
    #[cfg(target_os = "macos")]
    video_view_ptr: AtomicIsize,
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
async fn get_title_details(
    state: State<'_, AppCoreState>,
    id: String,
) -> Result<TitleDetails, String> {
    state.provider.get_title_details(&id).await
}

#[tauri::command]
async fn get_episodes(state: State<'_, AppCoreState>, id: String) -> Result<Vec<Episode>, String> {
    state.provider.get_episodes(&id).await
}

#[tauri::command]
async fn get_stream_sources(
    state: State<'_, AppCoreState>,
    title_id: String,
    episode_number: u32,
) -> Result<Vec<StreamSource>, String> {
    state
        .provider
        .get_stream_sources(&title_id, episode_number)
        .await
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
    use objc2_app_kit::{NSAutoresizingMaskOptions, NSColor, NSView, NSWindow, NSWindowOrderingMode};
    use objc2_foundation::NSRect;

    #[link(name = "System", kind = "dylib")]
    extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(
            queue: *const c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    struct MacGlHost {
        view: *const AnyObject,
        player: Arc<PlayerController>,
    }

    unsafe extern "C" fn on_mpv_update(ctx: *mut c_void) {
        if !ctx.is_null() {
            dispatch_async_f(&_dispatch_main_q, ctx, render_on_main_thread);
        }
    }

    unsafe extern "C" fn render_on_main_thread(ctx: *mut c_void) {
        if ctx.is_null() {
            return;
        }
        let host = &*(ctx as *const MacGlHost);
        let view = host.view as *mut AnyObject;
        let is_hidden: Bool = msg_send![view, isHidden];
        if is_hidden.as_bool() {
            return;
        }
        let gl_ctx: *mut AnyObject = msg_send![view, openGLContext];
        if gl_ctx.is_null() {
            return;
        }
        let _: () = msg_send![gl_ctx, makeCurrentContext];

        let bounds: NSRect = msg_send![view, bounds];
        let backing: NSRect = msg_send![view, convertRectToBacking: bounds];
        let w = backing.size.width.round() as i32;
        let h = backing.size.height.round() as i32;

        if host.player.render_gl_frame(w, h) {
            let _: () = msg_send![gl_ctx, flushBuffer];
        }
    }

    pub fn ensure_video_view(
        window: &WebviewWindow,
        ptr_store: &AtomicIsize,
        player: &Arc<PlayerController>,
    ) -> Result<(), String> {
        let existing = ptr_store.load(Ordering::SeqCst);
        if existing != 0 {
            let _ = window.with_webview(move |_| unsafe {
                let view = existing as *mut AnyObject;
                let _: () = msg_send![view, setHidden: Bool::NO];
            });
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
                        let pf: *mut AnyObject = msg_send![pf_alloc, initWithAttributes: attrs.as_ptr()];
                        if pf.is_null() {
                            return Err("Failed to create NSOpenGLPixelFormat".into());
                        }

                        let view_cls = AnyClass::get(c"NSOpenGLView")
                            .ok_or("NSOpenGLView class not found")?;
                        let gl_view_alloc: *mut AnyObject = msg_send![view_cls, alloc];
                        let gl_view: *mut AnyObject =
                            msg_send![gl_view_alloc, initWithFrame: bounds, pixelFormat: pf];
                        if gl_view.is_null() {
                            return Err("Failed to create NSOpenGLView".into());
                        }

                        let _: () = msg_send![gl_view, setWantsBestResolutionOpenGLSurface: Bool::YES];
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
                        let _: () = msg_send![gl_ctx, makeCurrentContext];
                        // NSOpenGLContextParameterSwapInterval = 222 (enable VSync)
                        let swap_interval: i32 = 1;
                        let _: () = msg_send![gl_ctx, setValues: &swap_interval as *const i32, forParameter: 222isize];

                        player_clone.ensure_created(None)?;
                        let host = Box::into_raw(Box::new(MacGlHost {
                            view: gl_view,
                            player: Arc::clone(&player_clone),
                        }));
                        player_clone.init_gl_render(on_mpv_update, host as *mut c_void)?;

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
) -> Result<(), String> {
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

    state.player.load_url(&url)
}

#[tauri::command]
async fn player_toggle_pause(state: State<'_, AppCoreState>) -> Result<(), String> {
    state.player.toggle_pause()
}

#[tauri::command]
async fn player_set_pause(state: State<'_, AppCoreState>, paused: bool) -> Result<(), String> {
    state.player.set_pause(paused)
}

#[tauri::command]
async fn player_seek(state: State<'_, AppCoreState>, position_sec: f64) -> Result<(), String> {
    state.player.seek(position_sec)
}

#[tauri::command]
async fn player_set_volume(state: State<'_, AppCoreState>, volume: f64) -> Result<(), String> {
    state.player.set_volume(volume)
}

#[tauri::command]
async fn player_set_speed(state: State<'_, AppCoreState>, speed: f64) -> Result<(), String> {
    state.player.set_speed(speed)
}

#[tauri::command]
async fn player_set_anime4k(state: State<'_, AppCoreState>, preset: String) -> Result<(), String> {
    state.player.set_anime4k(&preset)
}

#[tauri::command]
async fn player_stop(window: WebviewWindow, state: State<'_, AppCoreState>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    macos_gl::hide_video_view(&window, &state.video_view_ptr);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
    state.player.stop()
}

#[tauri::command]
async fn player_get_state(state: State<'_, AppCoreState>) -> Result<PlayerStateDto, String> {
    Ok(state.player.get_state())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let core_state = AppCoreState {
        provider: Arc::new(AniLibriaProvider::new()),
        http: reqwest::Client::new(),
        player: Arc::new(PlayerController::new()),
        #[cfg(target_os = "macos")]
        video_view_ptr: AtomicIsize::new(0),
    };

    tauri::Builder::default()
        .manage(core_state)
        .invoke_handler(tauri::generate_handler![
            search_anime,
            get_title_details,
            get_episodes,
            get_stream_sources,
            check_server_health,
            player_load,
            player_toggle_pause,
            player_set_pause,
            player_seek,
            player_set_volume,
            player_set_speed,
            player_set_anime4k,
            player_stop,
            player_get_state,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
