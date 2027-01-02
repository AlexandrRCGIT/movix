use super::*;
impl AnimeView {
    pub(super) fn smoke_event(&mut self, event: &'static str) {
        if let Some(log) = self.smoke.as_mut() {
            log.event(event, self.status.as_ref());
        }
    }

    pub(super) fn schedule_smoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use std::time::Duration;
        self.smoke_event("phase_play_start");
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            let phase = view.update_in(cx, |this, _, cx| {
                if let (Some(player), Some(status)) = (&this.player, &this.status) {
                    if !status.ended && status.error.is_none() {
                        player.pause(true);
                        this.paused = true;
                        this.smoke_event("phase_pause_request");
                        cx.notify();
                        return true;
                    }
                }
                this.smoke_event("phase_pause_failed");
                false
            });
            if !matches!(phase, Ok(true)) {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
            if view
                .update_in(cx, |this, window, cx| {
                    this.smoke_event("phase_stop_request");
                    this.stop(window, cx);
                    this.smoke_event("phase_stop_start");
                })
                .is_err()
            {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
            let _ = view.update_in(cx, |this, _, cx| {
                this.smoke_event("complete");
                cx.quit();
            });
        })
        .detach();
    }
}
