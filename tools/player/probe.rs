// Compiled into benchmark copies only. Never expose probe commands in the app.
use crate::AppCoreState;
use std::sync::atomic::{AtomicI64, Ordering};
use tauri::{State, WebviewWindow};

#[link(name = "probe")]
extern "C" {
    pub(crate) fn probe_now() -> i64;
    fn probe_start(hwnd: isize) -> i32;
    fn probe_stop();
    fn probe_begin(target: i32, button: i32) -> i64;
    fn probe_read(key: i32) -> i64;
}

static LOAD: AtomicI64 = AtomicI64::new(0);

pub fn mark_load() {
    LOAD.store(unsafe { probe_now() }, Ordering::Relaxed);
}

#[tauri::command]
pub fn bench(window: WebviewWindow, state: State<'_, AppCoreState>, op: String, frame: Option<i32>, button: Option<i32>) -> Result<serde_json::Value, String> {
    use serde_json::json;
    Ok(unsafe {
        match op.as_str() {
            "init" => {
                let mode = std::env::var("MOVEX_BENCH").unwrap_or_default();
                if matches!(mode.as_str(), "launch" | "controls") {
                    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
                    if probe_start(hwnd.0 as isize) < 0 {return Err("probe_start".into());}
                }
                json!([mode, std::env::var("MOVEX_FORMAT").unwrap_or_else(|_| "mp4".into())])
            }
            "begin" => json!(probe_begin(frame.unwrap_or(-1),button.unwrap_or(-1))),
            "now" => json!(probe_now()),
            "preset" => json!(std::env::var("MOVEX_BENCH_PRESET").unwrap_or_else(|_| "off".into())),
            "read" => json!([probe_read(0),probe_read(1),probe_read(2),probe_read(3),probe_read(4),LOAD.load(Ordering::Relaxed)]),
            "properties" => state.player.bench_properties(),
            "worker" => json!(state.player.bench_worker()),
            "finish" => {probe_stop();json!(true)}
            _ => return Err("invalid bench operation".into()),
        }
    })
}
#[tauri::command]
pub async fn bench_monitor(state: State<'_, AppCoreState>, seconds: u32) -> Result<(), String> {
    let player = state.player.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let data = player.bench_sample(seconds.min(660))?;
        let path = std::env::var("MOVEX_SAMPLE_PATH").map_err(|e|e.to_string())?;
        std::fs::write(path, data.to_string()).map_err(|e|e.to_string())
    }).await.map_err(|e|e.to_string())?
}
