// Include only in the instrumented copies of player/mod.rs.
// No additional clocks are involved in the rebuffering measurements.
#[repr(C)]
struct BenchEvent {
    id: i32,
    error: i32,
    userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct BenchProperty {
    name: *const c_char,
    format: i32,
    data: *mut c_void,
}

impl PlayerController {
    pub fn bench_sample(&self, seconds: u32) -> Result<serde_json::Value, String> {
        use std::time::{Duration, Instant};
        use serde_json::json;
        let guard = self.mpv.lock().unwrap();
        let mpv = guard.as_ref().ok_or("missing player")?;
        type Create = unsafe extern "C" fn(*mut c_void,*const c_char)->*mut c_void;
        type Observe = unsafe extern "C" fn(*mut c_void,u64,*const c_char,i32)->i32;
        type Wait = unsafe extern "C" fn(*mut c_void,f64)->*const BenchEvent;
        type Destroy = unsafe extern "C" fn(*mut c_void);
        unsafe {
            let create = *mpv._lib.get::<Create>(b"mpv_create_client\0").map_err(|e|e.to_string())?;
            let observe = *mpv._lib.get::<Observe>(b"mpv_observe_property\0").map_err(|e|e.to_string())?;
            let wait = *mpv._lib.get::<Wait>(b"mpv_wait_event\0").map_err(|e|e.to_string())?;
            let destroy = *mpv._lib.get::<Destroy>(b"mpv_destroy\0").map_err(|e|e.to_string())?;
            let client = create(mpv.handle,ptr::null());
            if client.is_null() {return Err("no client".into())}
            drop(guard);
            if observe(client,1,c"paused-for-cache".as_ptr(),MPV_FORMAT_FLAG) < 0 {
                destroy(client);
                return Err("no observation".into());
            }
            let mut rows = vec![];
            let mut changes = vec![];
            let start = Instant::now();
            let stamp = crate::probe::probe_now();
            for sec in 0..=seconds {
                let deadline = start + Duration::from_secs(sec as u64);
                while Instant::now() < deadline {
                    let event = &*wait(client,deadline.saturating_duration_since(Instant::now()).as_secs_f64());
                    if event.id == 22 && !event.data.is_null() {
                        let p = &*(event.data as *const BenchProperty);
                        if p.format==MPV_FORMAT_FLAG && !p.data.is_null() {
                            changes.push((start.elapsed().as_millis(), *(p.data as *const i32) != 0));
                        }
                    }
                }
                let s = self.bench_properties();
                rows.push((start.elapsed().as_millis(),s));
            }
            destroy(client);
            Ok(json!({"stamp":stamp,"samples":rows,"changes":changes}))
        }
    }
}
