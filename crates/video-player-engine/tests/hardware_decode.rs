#![cfg(all(windows, feature = "ffmpeg"))]

use ffmpeg::DecodeMode;
use video_player_engine::{ffmpeg, Source, Timeline, Video};

fn capture(reader: &mut ffmpeg::Reader, at: f64) -> Video {
    if at > 0. {
        reader.seek(at).unwrap();
    }
    let mut queue = Timeline::at(at);
    loop {
        assert!(reader.pump(&mut queue).unwrap());
        if let Some(frame) = queue.due(true) {
            return frame;
        }
    }
}

/// Strict hardware mode errors rather than silently accepting a CPU frame.
#[test]
#[ignore = "requires D3D11VA-capable GPU and tools/player/engine-fixture.mjs"]
fn d3d11_matches_software() {
    for ext in ["mp4", "m3u8"] {
        let url = format!("http://127.0.0.1:17861/test.{ext}");
        let mut cpu =
            ffmpeg::open_with_decode_mode(&url, Default::default(), DecodeMode::Software).unwrap();
        let mut gpu =
            ffmpeg::open_with_decode_mode(&url, Default::default(), DecodeMode::Hardware).unwrap();

        for at in [0., 7.25, 2.5] {
            let a = capture(&mut cpu, at);
            let b = capture(&mut gpu, at);
            assert!(
                (a.pts - b.pts).abs() < 0.001,
                "{ext} at {at}: {} vs {}",
                a.pts,
                b.pts
            );
            assert_eq!((a.width, a.height), (b.width, b.height));
            let (x, y) = (a.pixels.as_ref().as_ref(), b.pixels.as_ref().as_ref());
            let mut error = 0u64;
            let mut n = 0u64;
            for i in 0..a.height as usize {
                for j in 0..a.width as usize {
                    for c in 0..3 {
                        error += x[i * a.stride + 4 * j + c].abs_diff(y[i * b.stride + 4 * j + c])
                            as u64;
                        n += 1;
                    }
                }
            }
            // Driver decoding and NV12 vs planar YUV conversion can differ by
            // a few levels. Ignore row padding and the alpha channel.
            let mean_error = error as f64 / n as f64;
            assert!(mean_error < 8., "{ext} at {at}: RGB MAE {mean_error}");
            eprintln!("{ext} at {at}: RGB MAE {mean_error:.3}, PTS {}", a.pts);
        }
        assert_eq!(cpu.scale.hardware_frames(), 0);
        assert!(gpu.scale.hardware_frames() >= 3);
    }
}
