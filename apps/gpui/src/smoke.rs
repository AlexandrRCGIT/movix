//! Opt-in smoke benchmark. No telemetry or scheduled phases in normal runs.
use std::{
    fs::{File, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use video_player_engine::Status;

pub struct SmokeLog {
    file: BufWriter<File>,
    start: Instant,
    frames: u64,
    last_pts: f64,
    last_status: Option<(bool, bool, bool, bool)>,
}
impl SmokeLog {
    pub fn create(path: &Path) -> std::io::Result<Self> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut file = BufWriter::new(file);
        writeln!(file, "event,utc_ms,elapsed_ms,rendered_frames,pts,position,duration,ready,paused,ended,error")?;
        file.flush()?;
        Ok(Self {
            file,
            start: Instant::now(),
            frames: 0,
            last_pts: f64::NAN,
            last_status: None,
        })
    }

    pub fn event(&mut self, event: &'static str, status: Option<&Status>) {
        let utc_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let (position, duration, ready, paused, ended, error) =
            status.map_or((f64::NAN, f64::NAN, false, false, false, false), |s| {
                (
                    s.position,
                    s.duration,
                    s.ready,
                    s.paused,
                    s.ended,
                    s.error.is_some(),
                )
            });
        let _ = writeln!(
            self.file,
            "{},{},{},{},{:.3},{:.3},{:.3},{},{},{},{}",
            event,
            utc_ms,
            self.start.elapsed().as_millis(),
            self.frames,
            self.last_pts,
            position,
            duration,
            ready,
            paused,
            ended,
            error
        );
        let _ = self.file.flush();
    }

    // Render means the view's GPUI render tree accepted a new decoded image.
    // It isn't a claim that the display's physical presentation was measured.
    pub fn frame(&mut self, pts: f64, status: Option<&Status>) -> bool {
        self.frames += 1;
        self.last_pts = pts;
        if self.frames == 1 || self.frames % 60 == 0 {
            self.event(
                if self.frames == 1 {
                    "first_render_tree"
                } else {
                    "render_tree"
                },
                status,
            );
        }
        self.frames == 1
    }

    pub fn status(&mut self, status: &Status) {
        let flags = (
            status.ready,
            status.paused,
            status.ended,
            status.error.is_some(),
        );
        if self.last_status != Some(flags) {
            self.last_status = Some(flags);
            self.event("status_change", Some(status));
        }
    }
}
