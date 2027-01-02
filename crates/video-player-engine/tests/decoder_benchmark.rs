#![cfg(all(windows, feature = "ffmpeg"))]

// Decoder/readback diagnostic only: no sound device, presentation or UI.
// Run the ignored tests separately in fresh release test processes:
// cargo test -j 2 --release -p video-player-engine --features ffmpeg --test decoder_benchmark decode_1080p_software -- --ignored --nocapture
// cargo test -j 2 --release -p video-player-engine --features ffmpeg --test decoder_benchmark decode_1080p_d3d11va -- --ignored --nocapture
use std::{ffi::c_void, mem::size_of, time::Instant};
use video_player_engine::{ffmpeg, Convert, Decoder, Demux, Packet};

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}
impl FileTime {
    fn ticks(&self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(
        process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
}
#[link(name = "psapi")]
unsafe extern "system" {
    fn GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCountersEx,
        size: u32,
    ) -> i32;
}

#[derive(Clone, Copy, Default)]
struct Snapshot {
    cpu_ticks: Option<u64>,
    working: Option<usize>,
    private: Option<usize>,
}

fn snapshot() -> Snapshot {
    let (mut creation, mut exit, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    let mut m = ProcessMemoryCountersEx {
        cb: size_of::<ProcessMemoryCountersEx>() as u32,
        ..Default::default()
    };
    unsafe {
        // A pseudo-handle for our own process; no acquisition or CloseHandle.
        let process = GetCurrentProcess();
        let cpu = GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user);
        let mem =
            GetProcessMemoryInfo(process, &mut m, size_of::<ProcessMemoryCountersEx>() as u32);
        Snapshot {
            cpu_ticks: (cpu != 0).then(|| kernel.ticks() + user.ticks()),
            working: (mem != 0).then_some(m.working_set_size),
            private: (mem != 0).then_some(m.private_usage),
        }
    }
}

fn cpu_seconds(a: Snapshot, b: Snapshot) -> Option<f64> {
    Some(b.cpu_ticks?.checked_sub(a.cpu_ticks?)? as f64 / 10_000_000.)
}
fn mib(v: Option<usize>) -> Option<f64> {
    v.map(|v| v as f64 / 1048576.)
}

fn benchmark(mode: ffmpeg::DecodeMode) {
    // Exactly 600 frames, same encoded 1080p30 fixture, i.e. 20 seconds of media.
    // The test is deliberately tied to localhost; it cannot fetch a real episode.
    const FRAMES: usize = 600;
    let ext = match std::env::var("MOVEX_BENCH_FIXTURE_EXT").as_deref() {
        Ok("m3u8") => "m3u8",
        _ => "mp4",
    };
    let url = format!("http://127.0.0.1:17862/qa-1080p.{ext}");
    let baseline = snapshot();
    let overall = Instant::now();
    let mut reader = ffmpeg::open_with_decode_mode(&url, Default::default(), mode).unwrap();
    let opened = snapshot();
    let open_wall = overall.elapsed().as_secs_f64();

    let decode_start = Instant::now();
    let mut first_pts = None;
    let mut last_pts = None;
    let mut sampled_working = opened.working;
    let mut sampled_private = opened.private;
    let mut checksum = 0u64;
    let mut frame_count = 0;
    'decode: loop {
        // Drop the audio packets. This isolates video demux+decode+CPU BGRA
        // conversion, including D3D11 surface readback in the hardware case.
        let packet = match reader.demux.read().unwrap() {
            Some(Packet::Audio(_)) => continue,
            Some(Packet::Video(packet)) => packet,
            None => panic!("Fixture ended after {frame_count}/{FRAMES} video frames"),
        };
        for decoded in reader.video.decode(Some(&packet)).unwrap() {
            let frame = reader.scale.convert(decoded).unwrap();
            assert_eq!((frame.width, frame.height), (1920, 1080));
            assert!(frame.pts.is_finite());
            if let Some(last) = last_pts {
                assert!(frame.pts > last, "Non-increasing PTS at {frame_count}");
            }
            first_pts.get_or_insert(frame.pts);
            last_pts = Some(frame.pts);
            let pixels = frame.pixels.as_ref().as_ref();
            assert!(frame.stride >= frame.width as usize * 4);
            // Sample evenly spaced pixels from each frame to check observable data.
            for (x, y) in [(0usize, 0usize), (960, 540), (1919, 1079), (555, 777)] {
                let p = &pixels[y * frame.stride + x * 4..][..3];
                for byte in p {
                    checksum = checksum.rotate_left(5).wrapping_add(u64::from(*byte));
                }
            }
            frame_count += 1;
            if frame_count % 30 == 0 {
                // Sample while frame buffers are resident, not only after drop.
                let s = snapshot();
                sampled_working = sampled_working.max(s.working);
                sampled_private = sampled_private.max(s.private);
            }
            if frame_count == FRAMES {
                break 'decode;
            }
        }
    }
    let decoded_wall = decode_start.elapsed().as_secs_f64();
    let completed = snapshot();
    let hardware = reader.scale.hardware_frames();
    let first = first_pts.unwrap();
    let last = last_pts.unwrap();
    assert!((last - first - (FRAMES - 1) as f64 / 30.).abs() < 0.1);
    assert_ne!(checksum, 0, "Degenerate pixel sample checksum");
    match mode {
        ffmpeg::DecodeMode::Software => assert_eq!(hardware, 0),
        ffmpeg::DecodeMode::Hardware => assert_eq!(hardware, FRAMES),
        _ => unreachable!(),
    }
    drop(reader);
    let released = snapshot();
    let cpu_decode = cpu_seconds(opened, completed);
    let cpu_at_1x_core_pct = cpu_decode.map(|s| s / (FRAMES as f64 / 30.) * 100.);
    eprintln!(
        "BENCH mode={mode:?} fixture={ext} frames={frame_count} hw_frames={hardware} first_pts={first:.6} last_pts={last:.6} checksum={checksum:016x}"
    );
    eprintln!(
        "TIMING open_wall_s={open_wall:.4} decode_wall_s={decoded_wall:.4} open_cpu_s={:?} decode_cpu_s={cpu_decode:?} decode_cpu_pct_one_core_at_1x={cpu_at_1x_core_pct:?}",
        cpu_seconds(baseline, opened),
    );
    eprintln!(
        "MEMORY_MIB baseline_working={:?} opened_working={:?} sampled_peak_working={:?} end_working={:?} after_drop_working={:?} baseline_private={:?} opened_private={:?} sampled_peak_private={:?} end_private={:?} after_drop_private={:?}",
        mib(baseline.working), mib(opened.working), mib(sampled_working),
        mib(completed.working), mib(released.working),
        mib(baseline.private), mib(opened.private), mib(sampled_private),
        mib(completed.private), mib(released.private),
    );
}

#[test]
#[ignore = "requires local 1080p30 QA fixture on port 17862"]
fn decode_1080p_software() {
    benchmark(ffmpeg::DecodeMode::Software);
}

#[test]
#[ignore = "requires local 1080p30 QA fixture and actual D3D11VA hardware"]
fn decode_1080p_d3d11va() {
    benchmark(ffmpeg::DecodeMode::Hardware);
}
