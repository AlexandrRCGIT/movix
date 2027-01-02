#![cfg(feature = "ffmpeg")]
use video_player_engine::{ffmpeg, Source, Timeline};

#[test]
#[ignore = "start tools/player/engine-fixture.mjs first"]
fn decode_and_seek() {
    for ext in ["mp4", "m3u8"] {
        let url = format!("http://127.0.0.1:17861/test.{ext}");
        let mut source = ffmpeg::open(&url, Default::default()).unwrap();
        assert!((source.duration() - 12.).abs() < 0.1);
        for at in [0., 7.25, 2.5] {
            if at > 0. {
                source.seek(at).unwrap();
            }
            let mut queue = Timeline::at(at);
            let mut video = None;
            while video.is_none() || queue.buffered() < 0.1 {
                assert!(source.pump(&mut queue).unwrap());
                if video.is_none() {
                    video = queue.due(true);
                }
            }
            let frame = video.unwrap();
            assert!((frame.pts - at).abs() < 0.1, "{ext} at {at}: {}", frame.pts);
            assert_eq!((frame.width, frame.height), (480, 270));
            assert!(frame.pixels.as_ref().as_ref().len() >= 480 * 270 * 4);
            let mut audio = [0.; 4096];
            queue.render(&mut audio, 48000, false, 1., 1.);
            assert!(audio.iter().any(|s| s.abs() > 0.001));
            assert!((queue.position - at).abs() < 0.1);
        }
    }
}
