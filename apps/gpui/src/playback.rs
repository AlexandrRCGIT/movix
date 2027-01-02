use super::*;
impl AnimeView {
    pub(super) fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(status) = self.status.as_ref() {
            self.screens
                .save_progress(status.position, status.duration, cx);
        } else {
            self.screens.clear_playing();
        }
        self.last_checkpoint = 0.0;
        self.pending_pts = None;
        self.chrome_timer.take();
        self.chrome_visible = true;
        self.visibility_subscription.take();
        self.listener.take();
        self.player.take();
        if let Some(old) = self.frame.take() {
            let _ = window.drop_image(old);
        }
        if let Some(old) = self.retired.take() {
            let _ = window.drop_image(old);
        }
        self.status = None;
        self.paused = false;
        self.error = None;
        cx.notify();
    }

    pub(super) fn open_url(&mut self, source: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_url_at(source, 0.0, window, cx);
    }

    pub(super) fn open_url_at(
        &mut self,
        source: String,
        resume: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop(window, cx);
        let resume = if resume.is_finite() {
            resume.max(0.0)
        } else {
            0.0
        };
        self.last_checkpoint = resume;
        self.page = Page::Player;
        self.screens.show_page(Page::Player, cx);
        self.source = Some(source.clone());
        if !(source.starts_with("https://") || source.starts_with("http://")) {
            self.error = Some("Поддерживаются только HTTP(S)-источники");
            cx.notify();
            return;
        }

        // A one-slot wake channel and latest-frame-only mailbox keep producer backpressure
        // independent from the display refresh rate. No idle polling in the GPUI view.
        let (tx, rx) = async_channel::bounded::<()>(1);
        let frame_tx = tx.clone();
        let frames = FrameMailbox::with_notifier(move || {
            let _ = frame_tx.try_send(());
        });
        frames.set_visible(window.is_visible());
        let latest_status: Arc<Mutex<Option<Status>>> = Arc::new(Mutex::new(None));
        let status_slot = latest_status.clone();
        let player = Player::start(
            resume,
            false,
            move |cancel| {
                ffmpeg::silence_library_logs();
                ffmpeg::open(&source, cancel)
            },
            windows::speakers,
            frames.sink(),
            move |state| {
                *status_slot.lock().expect("status mailbox poisoned") = Some(state);
                let _ = tx.try_send(());
            },
        );
        let player = match player {
            Ok(player) => player,
            Err(_) => {
                self.error = Some("Не удалось запустить видеодвижок");
                cx.notify();
                return;
            }
        };
        player.volume(self.volume);
        player.speed(self.speed);
        self.player = Some(player);
        let visibility_frames = frames.clone();
        let weak = cx.weak_entity();
        self.visibility_subscription =
            Some(window.observe_window_visibility(move |_, window, cx| {
                let visible = window.is_visible();
                visibility_frames.set_visible(visible);
                let _ = weak.update(cx, |this, cx| {
                    if visible {
                        if let Some(player) = &this.player {
                            player.redraw();
                        }
                        this.wake_chrome(window, cx);
                        cx.notify();
                    } else {
                        this.pending_pts = None;
                        if let Some(old) = this.frame.take() {
                            let _ = window.drop_image(old);
                        }
                        if let Some(old) = this.retired.take() {
                            let _ = window.drop_image(old);
                        }
                        this.chrome_timer.take();
                    }
                });
            }));
        self.wake_chrome(window, cx);
        self.listener = Some(cx.spawn_in(window, async move |view, cx| {
            while rx.recv().await.is_ok() {
                let frame = frames.take_latest();
                let status = latest_status.lock().expect("status mailbox poisoned").take();
                if view
                    .update_in(cx, |this, window, cx| {
                        if let Some(frame) = frame.filter(|_| window.is_visible()) {
                            if this.smoke.is_some() { this.pending_pts = Some(frame.pts); }
                            // RenderImage expects BGRA; RgbaImage here is just its byte container.
                            if let Some(buffer) =
                                image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
                            {
                                let image = Arc::new(RenderImage::new(
                                    smallvec::smallvec![image::Frame::new(buffer)],
                                ));
                                if let Some(old) = this.frame.replace(image) {
                                    // If the display hasn't rendered yet, this old image was
                                    // never drawn. Keep the last actually retired GPU resource
                                    // until render and dispose of the extra object now.
                                    if this.retired.is_none() {
                                        this.retired = Some(old);
                                    } else {
                                        let _ = window.drop_image(old);
                                    }
                                }
                            }
                        }
                        if let Some(status) = status {
                            if status.error.is_some() {
                                this.error = Some("Ошибка воспроизведения. Проверьте источник и устройство вывода.");
                            }
                            if status.ready && status.duration > 0.0 && (status.ended || (!status.paused && (status.position - this.last_checkpoint).abs() >= 30.0)) {
                                this.screens.checkpoint_progress(status.position, status.duration, cx);
                                this.last_checkpoint = status.position;
                            }
                            if let Some(log) = this.smoke.as_mut() { log.status(&status); }
                            this.status = Some(status);
                        }
                        if window.is_visible() { cx.notify(); }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify();
    }

    // One inactivity timer at a time; mouse moves refresh the deadline without spawning
    // a task for every event. No polling renderer or idle perpetual animation.
    pub(super) fn wake_chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use std::time::{Duration, Instant};
        self.chrome_motion = Instant::now();
        if !self.chrome_visible {
            self.chrome_visible = true;
            cx.notify();
        }
        if self.chrome_timer.is_some() || self.player.is_none() {
            return;
        }
        self.chrome_timer = Some(cx.spawn_in(window, async move |view, cx| {
            let timeout = Duration::from_secs(3);
            let mut delay = timeout;
            loop {
                cx.background_executor().timer(delay).await;
                let next = view.update_in(cx, |this, _, cx| {
                    let elapsed = this.chrome_motion.elapsed();
                    if elapsed < timeout {
                        Some(timeout - elapsed)
                    } else {
                        this.chrome_visible = false;
                        this.chrome_timer.take();
                        cx.notify();
                        None
                    }
                });
                match next {
                    Ok(Some(wait)) => delay = wait,
                    _ => break,
                }
            }
        }));
    }
}
