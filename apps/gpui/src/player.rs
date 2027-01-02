use super::*;
impl AnimeView {
    pub(super) fn player_button(
        &self,
        id: &'static str,
        text: impl Into<gpui::SharedString>,
        primary: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px_3()
            .py_2()
            .rounded_full()
            .bg(if primary {
                rgba(0xf6f6f8ff)
            } else {
                rgba(0x1c1c1eaa)
            })
            .text_color(rgb(if primary { BG } else { FG }))
            .text_sm()
            .hover(move |style| {
                style.bg(if primary {
                    rgba(0xdadadeff)
                } else {
                    rgba(0x343438f2)
                })
            })
            .cursor_pointer()
            .child(text.into())
            .on_click(cx.listener(move |this, _, window, cx| {
                action(this, window, cx);
                this.wake_chrome(window, cx);
            }))
    }

    pub(super) fn player_icon(
        &self,
        id: &'static str,
        path: &str,
        primary: bool,
        top: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let dim = if primary { 40.0 } else { 32.0 };
        div()
            .id(id)
            .w(px(dim))
            .h(px(dim))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if primary {
                rgba(0xf6f6f8ff)
            } else if top {
                rgba(0x1c1c1ef0)
            } else {
                rgba(0x00000000)
            })
            .hover(move |style| {
                style.bg(if primary {
                    rgba(0xdadadeff)
                } else {
                    rgba(0x343438f2)
                })
            })
            .cursor_pointer()
            .child(nav_icon(
                path,
                if primary { 20.0 } else { 18.0 },
                if primary { BG } else { 0xccccd2 },
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                action(this, window, cx);
                this.wake_chrome(window, cx);
            }))
    }
    pub(super) fn player_view(&self, cx: &Context<Self>) -> impl IntoElement {
        let state = self.status.as_ref();
        let position = state.map_or(0.0, |s| s.position);
        let duration = state.map_or(0.0, |s| s.duration);
        let ratio = if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut video = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .id("video-surface")
            .overflow_hidden()
            .bg(rgb(0x000000))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                if event.click_count() > 1 {
                    window.toggle_fullscreen();
                } else if this
                    .status
                    .as_ref()
                    .is_some_and(|s| s.ready && !s.ended && s.error.is_none())
                {
                    this.paused = !this.paused;
                    if let Some(player) = &this.player {
                        player.pause(this.paused);
                    }
                    cx.notify();
                }
                this.wake_chrome(window, cx);
            }));
        if let Some(frame) = &self.frame {
            video = video.child(img(frame.clone()).size_full().object_fit(if self.cover {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            }));
        } else {
            video = video.child(div().text_color(rgb(MUTED)).child(self.error.unwrap_or(
                if self.player.is_some() {
                    "Загрузка…"
                } else {
                    "Выберите тайтл или передайте HTTP(S)-поток через аргумент запуска"
                },
            )));
        }

        let chrome = self.menu.is_some()
            || self.chrome_visible
            || self.paused
            || self.player.is_none()
            || self.frame.is_none()
            || state.is_some_and(|s| s.ended || s.error.is_some());
        let stage = div()
            .id("player-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(0x000000))
            .overflow_hidden()
            .on_mouse_move(cx.listener(|this, _, window, cx| this.wake_chrome(window, cx)))
            .child(video);
        if !chrome {
            return stage;
        }
        let play = if self.player.is_none() || state.is_some_and(|s| s.ended || s.error.is_some()) {
            self.player_icon(
                "open",
                "M6 4l14 8-14 8z",
                true,
                false,
                |this, window, cx| {
                    if let Some(url) = this.source.clone() {
                        this.open_url(url, window, cx);
                    }
                },
                cx,
            )
            .into_any_element()
        } else {
            self.player_icon(
                "pause",
                if self.paused {
                    "M6 4l14 8-14 8z"
                } else {
                    "M6 4h4v16H6z M14 4h4v16h-4z"
                },
                true,
                false,
                |this, _, cx| {
                    this.paused = !this.paused;
                    if let Some(player) = &this.player {
                        player.pause(this.paused);
                    }
                    cx.notify();
                },
                cx,
            )
            .into_any_element()
        };
        let mut volume = div()
            .w(px(80.0))
            .h(px(22.0))
            .relative()
            .flex()
            .items_center();
        let volume_ratio = self.volume.clamp(0.0, 1.0);
        volume = volume
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgb(0x48484a))
                    .child(
                        div()
                            .w(relative(volume_ratio))
                            .h_full()
                            .bg(rgb(FG))
                            .rounded_full(),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(75.0 * volume_ratio))
                    .size(px(10.0))
                    .rounded_full()
                    .bg(rgb(FG)),
            );
        let mut volume_hits = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .flex();
        // Clickable strip: segments overlay one continuous visual slider.
        for n in 0..=10usize {
            let set = n as f32 / 10.0;
            volume_hits = volume_hits.child(
                div()
                    .id(("volume-step", n))
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.volume = set;
                        if let Some(player) = &this.player {
                            player.volume(set);
                        }
                        cx.notify();
                    })),
            );
        }
        let volume = volume.child(volume_hits);
        let controls = div()
            .flex()
            .w_full()
            .items_center()
            .gap(px(6.0))
            .child(self.player_icon(
                "back10",
                "M3 4v5h5 M3 9a9 9 0 1 1 0 7",
                false,
                false,
                |this, _, _| {
                    if let Some(player) = &this.player {
                        player.seek(
                            (this.status.as_ref().map_or(0.0, |s| s.position) - 10.0).max(0.0),
                        );
                    }
                },
                cx,
            ))
            .child(play)
            .child(self.player_icon(
                "fwd10",
                "M21 4v5h-5 M21 9a9 9 0 1 0 0 7",
                false,
                false,
                |this, _, _| {
                    if let Some(player) = &this.player {
                        player.seek(this.status.as_ref().map_or(0.0, |s| s.position) + 10.0);
                    }
                },
                cx,
            ))
            .child(self.player_icon(
                "volume",
                if self.volume > 0.0 {
                    "M3 9h4l5-4v14l-5-4H3z M16 8a6 6 0 0 1 0 8 M19 5a10 10 0 0 1 0 14"
                } else {
                    "M3 9h4l5-4v14l-5-4H3z M16 9l5 6m0-6-5 6"
                },
                false,
                false,
                |this, _, cx| {
                    this.volume = if this.volume == 0.0 { 1.0 } else { 0.0 };
                    if let Some(player) = &this.player {
                        player.volume(this.volume);
                    }
                    cx.notify();
                },
                cx,
            ))
            .child(volume)
            .child(div().flex_1())
            .child(self.player_button(
                "stop",
                "Стоп",
                false,
                |this, window, cx| this.stop(window, cx),
                cx,
            ))
            .child(dropdown(
                "speed",
                format!("{}×", self.speed),
                (2..=8).map(|i| format!("{}×", i as f64 / 4.)).collect(),
                (self.speed * 4.) as usize - 2,
                |a, i, _, _| {
                    a.speed = (i + 2) as f64 / 4.;
                    if let Some(player) = &a.player {
                        player.speed(a.speed)
                    }
                },
                cx,
            ));
        let seek = div()
            .id("seek")
            .w_full()
            .h(px(20.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, _| {
                    if let (Some(player), Some(status)) = (&this.player, &this.status) {
                        let width = f32::from(window.viewport_size().width) - 48.0;
                        if width > 0.0 && status.duration > 0.0 {
                            let ratio =
                                ((f32::from(event.position.x) - 24.0) / width).clamp(0.0, 1.0);
                            player.seek(status.duration * f64::from(ratio));
                        }
                    }
                }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgba(0xffffff44))
                    .child(
                        div()
                            .w(relative(ratio as f32))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(BLUE)),
                    ),
            );
        let title = self
            .screens
            .player_title()
            .unwrap_or_else(|| "AnimeView · Плеер".into());
        let top = div()
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .px(px(24.0))
            .h(px(64.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(GROUP_GAP))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x000000d9), 0.0),
                linear_color_stop(rgba(0x00000000), 1.0),
            ))
            .child(self.player_button(
                "player-back",
                "←  Назад",
                false,
                |this, window, cx| {
                    if window.is_fullscreen() {
                        window.toggle_fullscreen();
                    }
                    this.navigate(Page::Catalog, window, cx);
                },
                cx,
            ))
            .child(div().w(px(1.0)).h(px(16.0)).bg(rgb(PANEL)))
            .child(
                div()
                    .flex_1()
                    .text_size(px(15.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(FG))
                    .child(title),
            )
            .child(self.player_icon(
                "player-fit",
                if self.cover {
                    "M3 8V5q0-2 2-2h3M16 3h3q2 0 2 2v3M21 16v3q0 2-2 2h-3M8 21H5q-2 0-2-2v-3"
                } else {
                    "M6 2v14q0 2 2 2h14M2 6h14q2 0 2 2v14"
                },
                false,
                true,
                |this, _, cx| {
                    this.cover = !this.cover;
                    cx.notify();
                },
                cx,
            ))
            .child(self.player_icon(
                "player-full-top",
                "M14 3h7v7M21 3l-7 7M3 14v7h7M3 21l7-7",
                false,
                true,
                |_, window, _| window.toggle_fullscreen(),
                cx,
            ));
        let bottom = div()
            .occlude()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .px(px(24.0))
            .pt(px(24.0))
            .pb(px(16.0))
            .flex()
            .flex_col()
            .gap_2()
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x00000000), 0.0),
                linear_color_stop(rgba(0x000000ee), 1.0),
            ))
            .child(
                div()
                    .flex()
                    .w_full()
                    .justify_between()
                    .text_color(rgb(0xccccd2))
                    .font_family("Consolas")
                    .text_size(px(CAPTION))
                    .child(clock(position))
                    .child(clock(duration)),
            )
            .child(seek)
            .child(controls);
        stage.child(top).child(bottom)
    }
}
fn clock(seconds: f64) -> String {
    let t = seconds.max(0.0) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
