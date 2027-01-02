#![cfg(all(windows, feature = "windows-output", feature = "ffmpeg"))]
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use video_player_engine::{ffmpeg, windows, Player, Status};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

#[test]
#[ignore = "requires engine-fixture.mjs, Windows desktop and audio device"]
fn native_controls() {
    let class = "STATIC\0".encode_utf16().collect::<Vec<_>>();
    // A real, hidden HWND. Keep it alive until the output thread has joined.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            640,
            360,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    let sample = || {
        if std::env::var_os("ENGINE_SAMPLE_IDLE").is_some() {
            thread::sleep(Duration::from_secs(2));
        }
    };
    sample();
    for _ in 0..3 {
        let (tx, rx) = mpsc::channel::<Status>();
        let start = Instant::now();
        let player = Player::start(
            0.,
            true,
            |stop| ffmpeg::open("http://127.0.0.1:17861/test.m3u8", stop),
            windows::speakers,
            windows::Window::new(hwnd as isize),
            move |state| tx.send(state).unwrap(),
        )
        .unwrap();
        player.volume(0.);
        let wait = |check: fn(&Status) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let s = rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .unwrap();
                assert!(s.error.is_none(), "{s:?}");
                if check(&s) {
                    return s;
                }
            }
        };
        wait(|s| s.paused && s.ready);
        eprintln!("First frame {:?}", start.elapsed());
        player.pause(false);
        wait(|s| s.position > 0.3);
        player.pause(true);
        let at = wait(|s| s.paused).position;
        let pause_end = Instant::now() + Duration::from_millis(300);
        while let Ok(s) = rx.recv_timeout(pause_end.saturating_duration_since(Instant::now())) {
            assert!(s.error.is_none(), "{s:?}");
            assert!(s.paused);
            assert_eq!(s.position, at);
            if Instant::now() >= pause_end {
                break;
            }
        }
        player.seek(8.);
        wait(|s| s.ready && s.paused && s.position == 8.);
        player.seek(1.);
        wait(|s| s.ready && s.position == 1.);
        player.speed(2.);
        player.pause(false);
        wait(|s| s.position > 1.5 && s.speed == 2.);
        player.seek(11.5);
        wait(|s| s.ended);
        drop(player);
        sample();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());
    }
    unsafe {
        DestroyWindow(hwnd);
    }
}
