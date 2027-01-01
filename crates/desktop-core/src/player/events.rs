use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}
const START_FILE: i32 = 6;
const END_FILE: i32 = 7;
const FILE_LOADED: i32 = 8;
const PLAYBACK_RESTART: i32 = 21;
const PROPERTY_CHANGE: i32 = 22;
type Wait = unsafe extern "C" fn(*mut c_void, f64) -> *const Event;
type ClientFn = unsafe extern "C" fn(*mut c_void);

// The extra client has its own queue. Only the worker waits on it.
// Worker::drop joins before destroying the client or unloading the library.
pub(super) struct Worker {
    client: usize,
    wake: ClientFn,
    destroy: ClientFn,
    exit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.exit.store(true, Ordering::Release);
        unsafe { (self.wake)(self.client as *mut _) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe { (self.destroy)(self.client as *mut _) };
    }
}

impl Worker {
    pub fn start(
        raw: &MpvRaw,
        shared: Arc<Mutex<Option<MpvRaw>>>,
        emit: impl Fn(PlayerStateDto) + Send + 'static,
    ) -> Result<Self, String> {
        unsafe {
            let lib = &raw._lib;
            let create = *lib
                .get::<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>(
                    b"mpv_create_client\0",
                )
                .map_err(|e| e.to_string())?;
            let observe = *lib
                .get::<unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int) -> c_int>(
                    b"mpv_observe_property\0",
                )
                .map_err(|e| e.to_string())?;
            let wait = *lib
                .get::<Wait>(b"mpv_wait_event\0")
                .map_err(|e| e.to_string())?;
            let wake = *lib
                .get::<ClientFn>(b"mpv_wakeup\0")
                .map_err(|e| e.to_string())?;
            let destroy = *lib
                .get::<ClientFn>(b"mpv_destroy\0")
                .map_err(|e| e.to_string())?;
            let client = create(raw.handle, ptr::null()) as usize;
            if client == 0 {
                return Err("mpv_create_client failed".into());
            }
            let session_id = raw.session.state.session_id;
            let exit = Arc::new(AtomicBool::new(false));
            let mut worker = Self {
                client,
                wake,
                destroy,
                exit: exit.clone(),
                thread: None,
            };
            for (i, key) in [
                "time-pos",
                "demuxer-cache-duration",
                "pause",
                "paused-for-cache",
                "eof-reached",
                "vo-configured",
                "duration",
                "speed",
                "volume",
                "seeking",
                "width",
                "height",
            ]
            .iter()
            .enumerate()
            {
                let name = CString::new(*key).unwrap();
                // MPV_FORMAT_NONE only signals invalidation.
                if observe(client as *mut _, i as u64, name.as_ptr(), 0) < 0 {
                    return Err(format!("Cannot observe {key}"));
                }
            }
            worker.thread = Some(
                std::thread::Builder::new()
                    .name("movex-mpv".into())
                    .spawn(move || {
                        let mut started = false;
                        let mut pending = false;
                        let mut ticking = true;
                        let mut last = Instant::now();
                        while !exit.load(Ordering::Acquire) {
                            let timeout = if ticking || pending {
                                0.25f64 - last.elapsed().as_secs_f64().min(0.25)
                            } else {
                                -1.0
                            };
                            let event = &*wait(client as *mut _, timeout);
                            if exit.load(Ordering::Acquire) || event.id == 1 {
                                break;
                            }
                            if event.id == START_FILE {
                                started = true;
                            }
                            if event.id == PROPERTY_CHANGE && event.userdata < 2 {
                                pending = true;
                                if last.elapsed() < Duration::from_millis(250) {
                                    continue;
                                }
                            }
                            if !started
                                && event.id != 0
                                && last.elapsed() < Duration::from_millis(250)
                            {
                                continue;
                            }
                            let Ok(mut guard) = shared.lock() else { break };
                            let Some(raw) = guard.as_mut() else { break };
                            if !raw.session.accepts_event(session_id) {
                                break;
                            }
                            let now = Instant::now();
                            let failed = event.id == END_FILE
                                && !event.data.is_null()
                                && *(event.data as *const c_int) == 4;
                            if started && failed {
                                raw.fail();
                            }
                            if event.id == FILE_LOADED && started {
                                raw.file_loaded(now);
                            }
                            if event.id == PLAYBACK_RESTART && started && raw.session.loaded {
                                raw.trace("restart");
                                if !raw.get_flag("seeking").unwrap_or(false) {
                                    raw.session.playback_ready = true;
                                    if raw.session.state.phase == Phase::Restoring {
                                        raw.session.reset_progress(now);
                                        raw.session.transition(Phase::Waiting);
                                    }
                                }
                            }
                            if raw.session.loaded
                                && raw.session.state.phase != Phase::Error
                                && raw.session.state.phase != Phase::Restoring
                            {
                                raw.refresh(now);
                            }
                            if raw.session.timed_out(now) {
                                raw.fail();
                            }
                            ticking = raw.session.needs_tick();
                            if event.id == PROPERTY_CHANGE && matches!(event.userdata, 7 | 8) {
                                pending = true;
                            }
                            if raw.session.dirty || last.elapsed() >= Duration::from_millis(250) {
                                pending = false;
                                last = now;
                                let s = &mut raw.session;
                                if s.diagnostic
                                    && (s.dirty || s.last_log.elapsed() >= Duration::from_secs(1))
                                {
                                    s.last_log = now;
                                    raw.trace("state");
                                }
                                raw.session.dirty = false;
                                raw.session.state.sequence += 1;
                                let snapshot = raw.session.state.clone();
                                drop(guard);
                                emit(snapshot);
                            }
                        }
                    })
                    .map_err(|e| e.to_string())?,
            );
            Ok(worker)
        }
    }
}

// mpv_node's union is eight bytes on the supported 64-bit targets.
// Only read the expected typed entries, never serialize the whole map.
#[repr(C)]
union Value {
    list: *const NodeList,
    integer: i64,
    flag: c_int,
}
#[repr(C)]
struct Node {
    value: Value,
    format: c_int,
}
#[repr(C)]
struct NodeList {
    count: c_int,
    values: *const Node,
    keys: *const *const c_char,
}

impl MpvRaw {
    fn cache_info(&self) -> Option<(bool, Option<i64>)> {
        unsafe {
            let free = self
                ._lib
                .get::<unsafe extern "C" fn(*mut Node)>(b"mpv_free_node_contents\0")
                .ok()?;
            let mut node = Node {
                value: Value { integer: 0 },
                format: 0,
            };
            if (self.mpv_get_property)(
                self.handle,
                c"demuxer-cache-state".as_ptr(),
                6,
                ptr::addr_of_mut!(node).cast(),
            ) < 0
            {
                return None;
            }
            let mut eof = false;
            let mut bytes = None;
            if node.format == 8 && !node.value.list.is_null() {
                let map = &*node.value.list;
                for i in 0..map.count.max(0) as usize {
                    let key = CStr::from_ptr(*map.keys.add(i)).to_bytes();
                    let entry = &*map.values.add(i);
                    match (key, entry.format) {
                        (b"eof", MPV_FORMAT_FLAG) => eof = entry.value.flag != 0,
                        (b"fw-bytes", 4) => bytes = Some(entry.value.integer),
                        _ => {}
                    }
                }
            }
            free(&mut node);
            Some((eof, bytes))
        }
    }

    fn file_loaded(&mut self, now: Instant) {
        if self.session.state.phase == Phase::Error {
            return;
        }
        self.session.loaded = true;
        self.session.reset_progress(now);
        self.trace("loaded");
        if self.session.resume > 0.0 {
            self.session.transition(Phase::Restoring);
            self.trace("restore");
            if self.seek_to(self.session.resume, false).is_err() {
                self.fail();
            }
        } else {
            self.session.transition(Phase::Waiting);
        }
    }

    fn fail(&mut self) {
        self.session.transition(Phase::Error);
        self.session.state.buffering = false;
        self.trace("error");
        let _ = self.command(&["stop"]);
    }

    fn refresh(&mut self, now: Instant) {
        let width = self.get_double("width").unwrap_or(0.) as u32;
        let height = self.get_double("height").unwrap_or(0.) as u32;
        let source_size = (width > 0 && height > 0).then_some((width, height));
        let ready = self.session.playback_ready
            && self.get_flag("vo-configured") == Some(true)
            && width > 0;
        let pos = self
            .get_double("time-pos")
            .unwrap_or(self.session.state.position_sec);
        let duration = self.get_double("duration").unwrap_or(0.);
        let cache = self.get_double("demuxer-cache-duration");
        let stalled =
            !self.session.state.paused && self.get_flag("paused-for-cache").unwrap_or(false);
        let eof = self.get_flag("eof-reached").unwrap_or(false);
        let full = !self.session.released && self.cache_info().is_some_and(|(eof, _)| eof);
        let speed = self.get_double("speed").unwrap_or(1.);
        let volume = self.get_double("volume").unwrap_or(100.);
        let s = &mut self.session;
        s.dirty |= ready != s.state.video_ready || stalled != s.state.buffering;
        s.dirty |= source_size != s.state.source_size;
        s.state.source_size = source_size;
        s.state.video_ready = ready;
        s.state.position_sec = pos;
        s.state.duration_sec = duration;
        s.state.speed = speed;
        s.state.volume = volume;
        let released = s.released;
        let was_stalled = s.state.buffering;
        s.update(now, cache, full, stalled, eof);
        if !released && self.session.released && !self.session.state.paused && !eof {
            self.set_flag("pause", false);
        }
        if released && stalled && !was_stalled && enabled("MOVEX_PLAYER_ADAPTIVE") {
            self.set_double("cache-pause-wait", self.session.state.target_sec.max(1.));
        }
    }

    pub(super) fn seek_to(&self, position: f64, quick: bool) -> Result<(), String> {
        self.command(&[
            "seek",
            &position.to_string(),
            if quick {
                "absolute+keyframes"
            } else {
                "absolute+exact"
            },
        ])
    }

    pub(super) fn trace(&self, event: &str) {
        let s = &self.session;
        if !s.diagnostic {
            return;
        }
        write_trace(
            serde_json::json!({"event":event,"ms":s.started.elapsed().as_millis(),"state":s.state,
                "hwdec":self.string("hwdec-current"),"codec":self.string("video-format"),
                "hwdec_interop":self.string("hwdec-interop"),
                "output_format":self.string("video-out-params/pixelformat"),
                "hw_format":self.string("video-out-params/hw-pixelformat"),
                "width":self.get_double("width"),"height":self.get_double("height"),
                "cache_bytes":self.cache_info().and_then(|(_,bytes)|bytes),
                "decoder_drops":self.get_double("decoder-frame-drop-count"),"output_drops":self.get_double("frame-drop-count"),
                "actual_pause":self.get_flag("pause")}),
        );
    }
}
