use super::{session::Phase, PlayerController, PlayerStateDto};
use std::sync::{Arc, Mutex};
use video_player_engine::{ffmpeg, windows, Player, Status};

enum Backend {
    Online(Player, Arc<Mutex<PlayerStateDto>>),
    Legacy(PlayerController),
}

struct Session {
    id: u64,
    pause_order: u64,
    seek_order: u64,
    volume: f64,
    speed: f64,
    cover: bool,
    active: Option<Backend>,
}

pub struct Router(Mutex<Session>);

impl Router {
    pub fn new() -> Self {
        Self(Mutex::new(Session {
            id: 0,
            pause_order: 0,
            seek_order: 0,
            volume: 100.,
            speed: 1.,
            cover: false,
            active: None,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load(
        &self,
        hwnd: isize,
        torrent: bool,
        url: String,
        id: u64,
        resume: f64,
        paused: bool,
        emit: impl Fn(PlayerStateDto) + Send + 'static,
    ) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if id <= s.id {
            return Err("Session expired".into());
        }
        s.active.take();
        s.id = id;
        s.pause_order = 0;
        s.seek_order = 0;
        if torrent {
            let legacy = PlayerController::new();
            legacy.ensure_created(Some(hwnd))?;
            legacy.load_url(&url, id, resume, paused, emit)?;
            s.active = Some(Backend::Legacy(legacy));
            return Ok(());
        }
        let state = Arc::new(Mutex::new(PlayerStateDto {
            session_id: id,
            position_sec: resume,
            paused,
            phase: Phase::Loading,
            target_sec: 0.,
            volume: s.volume,
            speed: s.speed,
            ..Default::default()
        }));
        let latest = state.clone();
        let player = Player::start(
            resume,
            paused,
            move |stop| {
                ffmpeg::silence_library_logs();
                ffmpeg::open(&url, stop)
            },
            windows::speakers,
            windows::Window::new(hwnd),
            move |status| {
                let snapshot = {
                    let mut dto = latest.lock().unwrap();
                    update(&mut dto, status);
                    dto.clone()
                };
                emit(snapshot);
            },
        )?;
        player.volume((s.volume / 100.) as f32);
        player.speed(s.speed);
        player.cover(s.cover);
        s.active = Some(Backend::Online(player, state));
        Ok(())
    }

    pub fn stop(&self, id: u64) -> Result<bool, String> {
        let mut s = self.0.lock().unwrap();
        if id < s.id {
            return Ok(false);
        }
        s.id = id;
        if let Some(Backend::Legacy(p)) = s.active.take() {
            p.stop(id)?;
        }
        Ok(true)
    }
    pub fn get_state(&self) -> PlayerStateDto {
        match &self.0.lock().unwrap().active {
            Some(Backend::Online(_, state)) => state.lock().unwrap().clone(),
            Some(Backend::Legacy(p)) => p.get_state(),
            None => PlayerStateDto::default(),
        }
    }
    pub fn set_pause(&self, id: u64, order: u64, paused: bool) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if id != s.id || order <= s.pause_order {
            return Ok(());
        }
        s.pause_order = order;
        match &s.active {
            Some(Backend::Online(p, _)) => p.pause(paused),
            Some(Backend::Legacy(p)) => return p.set_pause(id, order, paused),
            None => (),
        }
        Ok(())
    }
    pub fn seek(&self, id: u64, order: u64, at: f64, quick: bool) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if id != s.id || order <= s.seek_order {
            return Ok(());
        }
        s.seek_order = order;
        match &s.active {
            Some(Backend::Online(p, _)) => p.seek(at),
            Some(Backend::Legacy(p)) => return p.seek(id, order, at, quick),
            None => (),
        }
        Ok(())
    }
    pub fn set_volume(&self, volume: f64) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.volume = volume.clamp(0., 150.);
        match &s.active {
            Some(Backend::Online(p, _)) => p.volume((s.volume / 100.) as f32),
            Some(Backend::Legacy(p)) => return p.set_volume(volume),
            None => (),
        }
        Ok(())
    }
    pub fn set_speed(&self, speed: f64) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.speed = speed.clamp(0.25, 4.);
        match &s.active {
            Some(Backend::Online(p, _)) => p.speed(s.speed),
            Some(Backend::Legacy(p)) => return p.set_speed(speed),
            None => (),
        }
        Ok(())
    }
    pub fn set_fill(&self, cover: bool) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        s.cover = cover;
        match &s.active {
            Some(Backend::Online(p, _)) => p.cover(cover),
            Some(Backend::Legacy(p)) => return p.set_fill(cover),
            None => (),
        }
        Ok(())
    }
    pub fn set_anime4k(&self, preset: &str, dir: Option<&std::path::Path>) -> Result<(), String> {
        match &self.0.lock().unwrap().active {
            Some(Backend::Legacy(p)) => p.set_anime4k(preset, dir),
            _ => Err("Anime4K unavailable".into()),
        }
    }
}

fn update(dto: &mut PlayerStateDto, status: Status) {
    dto.sequence += 1;
    dto.initialized = status.duration > 0. || status.ready;
    dto.video_ready = status.ready;
    dto.position_sec = status.position;
    dto.duration_sec = status.duration;
    dto.volume = (status.volume as f64 * 100.).round();
    dto.speed = status.speed;
    dto.paused = status.paused;
    dto.cache_duration_sec = status.buffered;
    dto.buffering = status.ready && !status.paused && !status.ended && status.buffered == 0.;
    dto.eof_reached = status.ended;
    dto.phase = if status.error.is_some() {
        Phase::Error
    } else if status.ended {
        Phase::Ended
    } else if !status.ready {
        Phase::Loading
    } else if status.paused {
        Phase::Paused
    } else {
        Phase::Playing
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{anilibria::AniLibriaProvider, kodik, AnimeProvider};
    use video_player_engine::{Source, Timeline};

    fn verify_stream(url: &str) {
        ffmpeg::silence_library_logs();
        let start = std::time::Instant::now();
        let mut reader = ffmpeg::open(url, Default::default()).unwrap();
        for at in [0., 30.] {
            if at > 0. {
                reader.seek(at).unwrap();
            }
            let mut queue = Timeline::at(at);
            let mut frame = None;
            while frame.is_none() || queue.buffered() < 0.05 {
                assert!(reader.pump(&mut queue).unwrap());
                if frame.is_none() {
                    frame = queue.due(true);
                }
                queue.check_limits().unwrap();
            }
            let frame = frame.unwrap();
            eprintln!(
                "{}x{} PTS {:.3} elapsed {:?}",
                frame.width,
                frame.height,
                frame.pts,
                start.elapsed()
            );
            assert!((frame.pts - at).abs() < 0.25);
        }
    }

    #[tokio::test]
    #[ignore = "requires a live AniLibria release with episode 1"]
    async fn live_anilibria() {
        let title = std::env::var("ENGINE_ANILIBRIA_ID").unwrap();
        let sources = AniLibriaProvider::new()
            .get_stream_sources(&title, 1, None)
            .await
            .unwrap();
        verify_stream(&sources.first().unwrap().url);
    }

    #[tokio::test]
    #[ignore = "requires a live Kodik embed"]
    async fn live_kodik() {
        let embed = std::env::var("ENGINE_KODIK_EMBED").unwrap();
        let sources = kodik::extract_m3u8_sources(&reqwest::Client::new(), &embed)
            .await
            .unwrap();
        verify_stream(&sources.first().unwrap().url);
    }

    #[test]
    fn stopped_sessions_cannot_reopen_or_control_successors() {
        let router = Router::new();
        assert!(router.stop(12).unwrap());
        assert!(!router.stop(11).unwrap());
        assert!(router
            .load(0, false, String::new(), 12, 0., false, |_| {})
            .is_err());
        router.seek(11, 99, 10., false).unwrap();
        router.set_pause(11, 99, true).unwrap();
        let s = router.0.lock().unwrap();
        assert_eq!((s.id, s.seek_order, s.pause_order), (12, 0, 0));
    }
}
