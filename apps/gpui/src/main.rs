#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod catalog;
mod smoke;

use gpui::{
    div, img, linear_color_stop, linear_gradient, px, relative, rgb, rgba, size, App, AppContext,
    Bounds, Context, Div, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement,
    QuitMode, Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Task, TaskExt,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_platform::application;
use movex_desktop_core::accounts::Action;
use std::sync::{Arc, Mutex};
use video_player_engine::{ffmpeg, mailbox::FrameMailbox, windows, Player, Status};

const BG: u32 = 0x101013;
const PANEL: u32 = 0x28282d;
const ACTIVE: u32 = 0x3d3d42;
const FG: u32 = 0xf6f6f8;
const MUTED: u32 = 0xa7a7b0;
const BLUE: u32 = 0x70b7ff;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Catalog,
    Favorites,
    History,
    Account,
    Settings,
    Player,
}
impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Catalog => "Каталог",
            Self::Favorites => "Избранное",
            Self::History => "История",
            Self::Account => "Профиль",
            Self::Settings => "Настройки",
            Self::Player => "Плеер",
        }
    }
}

struct AnimeView {
    page: Page,
    account_return: Page,
    catalog: catalog::Catalog,
    logo: Option<Arc<RenderImage>>,
    catalog_ready: bool,
    smoke: Option<smoke::SmokeLog>,
    pending_pts: Option<f64>,
    source: Option<String>,
    player: Option<Player>,
    listener: Option<Task<()>>,
    visibility_subscription: Option<gpui::Subscription>,
    chrome_visible: bool,
    chrome_motion: std::time::Instant,
    chrome_timer: Option<Task<()>>,
    frame: Option<Arc<RenderImage>>,
    // The paint loop owns its current atlas resource. Retire replaced images during the
    // next render rather than letting an image producer grow the GPU cache unchecked.
    retired: Option<Arc<RenderImage>>,
    status: Option<Status>,
    paused: bool,
    volume: f32,
    speed: f64,
    cover: bool,
    last_checkpoint: f64,
    error: Option<&'static str>,
}

impl AnimeView {
    fn new(source: Option<String>, smoke: Option<smoke::SmokeLog>, cx: &mut Context<Self>) -> Self {
        let volume = if smoke.is_some() { 0.0 } else { 1.0 };
        Self {
            page: Page::Catalog,
            account_return: Page::Catalog,
            catalog: catalog::Catalog::new(cx),
            logo: load_brand_logo(),
            catalog_ready: false,
            smoke,
            pending_pts: None,
            source,
            player: None,
            listener: None,
            visibility_subscription: None,
            chrome_visible: true,
            chrome_motion: std::time::Instant::now(),
            chrome_timer: None,
            frame: None,
            retired: None,
            status: None,
            paused: false,
            volume,
            speed: 1.0,
            cover: false,
            last_checkpoint: 0.0,
            error: None,
        }
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(status) = self.status.as_ref() {
            self.catalog
                .save_progress(status.position, status.duration, cx);
        } else {
            self.catalog.clear_playing();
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

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Account && self.page != Page::Account {
            self.account_return = if self.page == Page::Player {
                Page::Catalog
            } else {
                self.page
            };
        }
        if self.page == Page::Player && page != Page::Player {
            self.stop(window, cx);
        }
        if page != Page::Player && !self.catalog_ready {
            self.catalog_ready = true;
            self.catalog.refresh("auto", cx);
            self.catalog.profile(Action::View, cx);
        }
        if self.page != page
            && page != Page::Account
            && self.page != Page::Account
            && !(self.page == Page::Player && page == Page::Catalog)
        {
            self.catalog.reset_detail();
        }
        self.page = page;
        self.catalog.show_page(page, cx);
        if page == Page::Account {
            self.catalog.focus_account(window, cx);
        }
        cx.notify();
    }
    fn close_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(self.account_return, window, cx);
    }

    fn open_url(&mut self, source: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_url_at(source, 0.0, window, cx);
    }

    fn open_url_at(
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
        self.catalog.show_page(Page::Player, cx);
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
                                this.catalog.checkpoint_progress(status.position, status.duration, cx);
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

    fn smoke_event(&mut self, event: &'static str) {
        if let Some(log) = self.smoke.as_mut() {
            log.event(event, self.status.as_ref());
        }
    }

    fn schedule_smoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn nav(&self, width: f32, cx: &Context<Self>) -> Div {
        use gpui::FontWeight;
        let mut brand = div()
            .id("brand")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                this.catalog.reset_detail();
                this.navigate(Page::Catalog, window, cx);
            }));
        if let Some(logo) = &self.logo {
            brand = brand.child(img(logo.clone()).w(px(32.0)).h(px(32.0)).rounded_full());
        }
        let brand = brand.child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(16.0))
                .child("AnimeView"),
        );
        let mut tabs = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded_full()
            .bg(rgb(0x1e1e22));
        for (page, id, tab_width, path) in [
            (
                Page::Catalog,
                "nav-catalog",
                104.0,
                "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
            ),
            (
                Page::Favorites,
                "nav-favorites",
                134.0,
                "M6 3h12v18l-6-4-6 4z",
            ),
            (
                Page::History,
                "nav-history",
                108.0,
                "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2",
            ),
        ] {
            let on = self.page == page && !self.catalog.detail_active();
            let ink = if on { FG } else { MUTED };
            tabs = tabs.child(
                div()
                    .id(id)
                    .w(px(tab_width))
                    .h(px(34.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .rounded_full()
                    .bg(if on {
                        rgba(0x3d3d42ff)
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(|style| style.bg(rgb(ACTIVE)))
                    .text_color(rgb(ink))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(nav_icon(path, 14.0, ink))
                    .child(page.name())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.catalog.reset_detail();
                        this.navigate(page, window, cx);
                    })),
            );
        }

        let right = div().flex().flex_shrink_0().items_center().gap(px(8.0))
            .child(div().w(px((width*0.2).clamp(185.0,320.0))).h(px(36.0))
                .child(self.catalog.search(cx)))
            .child(div().id("nav-account").w(px(32.0)).h(px(32.0)).flex()
                .items_center().justify_center().bg(rgb(0x24384f)).rounded_full()
                .hover(|style| style.bg(rgb(ACTIVE))).cursor_pointer()
                .child(nav_icon("M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0M6 19a6 5 0 0 1 12 0",19.0,0xb9dbff))
                .on_click(cx.listener(|this,_,window,cx| this.navigate(Page::Account,window,cx))))
            .child(div().id("nav-settings").w(px(32.0)).h(px(32.0)).flex()
                .items_center().justify_center().rounded_full().border_1()
                .border_color(rgb(if self.page == Page::Settings {0x727276} else {0x303034}))
                .bg(rgb(if self.page == Page::Settings {ACTIVE} else {0x1e1e22}))
                .hover(|style| style.bg(rgb(ACTIVE))).cursor_pointer()
                .child(nav_icon("M9 4l1-2h4l1 2 2 1 3-.1 2 4-2 2v2l2 2-2 4-3-.1-2 1-1 2h-4l-1-2-2-1-3 .1-2-4 2-2v-2L2 9l2-4 3 .1z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",16.0,if self.page == Page::Settings {FG} else {MUTED}))
                .on_click(cx.listener(|this,_,window,cx| this.navigate(Page::Settings,window,cx))))
            // Localization has not yet been ported; display the active locale without a fake toggle.
            .child(div().w(px(38.0)).h(px(32.0)).flex().items_center().justify_center()
                .rounded_full().border_1().border_color(rgb(0x303034)).bg(rgb(0x1e1e22))
                .text_color(rgb(MUTED)).font_weight(FontWeight::BOLD).text_size(px(11.0)).child("RU"));
        div()
            .h(px(66.0))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(24.0))
            .bg(rgb(0x121216))
            .child(brand)
            .child(tabs)
            .child(right)
    }
    // One inactivity timer at a time; mouse moves refresh the deadline without spawning
    // a task for every event. No polling renderer or idle perpetual animation.
    fn wake_chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn player_button(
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

    fn player_icon(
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
    fn player_view(&self, cx: &Context<Self>) -> impl IntoElement {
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
            .child(self.player_button(
                "speed",
                format!("{}×  ▾", self.speed),
                false,
                |this, _, cx| {
                    this.speed = if this.speed >= 2.0 {
                        0.5
                    } else {
                        this.speed + 0.25
                    };
                    if let Some(player) = &this.player {
                        player.speed(this.speed);
                    }
                    cx.notify();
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
            .catalog
            .player_title()
            .unwrap_or_else(|| "AnimeView · Плеер".into());
        let top = div()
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
            .gap_3()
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
                    .text_size(px(12.0))
                    .child(clock(position))
                    .child(clock(duration)),
            )
            .child(seek)
            .child(controls);
        let chrome = self.chrome_visible
            || self.paused
            || self.player.is_none()
            || self.frame.is_none()
            || state.is_some_and(|s| s.ended || s.error.is_some());
        div()
            .id("player-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgb(0x000000))
            .overflow_hidden()
            .on_mouse_move(cx.listener(|this, _, window, cx| this.wake_chrome(window, cx)))
            .child(video)
            .children(chrome.then_some(top))
            .children(chrome.then_some(bottom))
    }
}

fn nav_icon(path: &str, size: f32, color: u32) -> gpui::Svg {
    let source = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7"><path d="{path}"/></svg>"##
    );
    gpui::svg()
        .data(source.as_bytes())
        .w(px(size))
        .h(px(size))
        .text_color(rgb(color))
}
fn load_brand_logo() -> Option<Arc<RenderImage>> {
    let mut buffer =
        image::load_from_memory(include_bytes!("../../desktop/src-tauri/icons/128x128.png"))
            .ok()?
            .to_rgba8();
    for p in buffer.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(buffer)
    ])))
}
fn clock(seconds: f64) -> String {
    let t = seconds.max(0.0) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
impl Render for AnimeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let first = if let (Some(log), Some(pts)) = (self.smoke.as_mut(), self.pending_pts.take()) {
            log.frame(pts, self.status.as_ref())
        } else {
            false
        };
        if first {
            self.schedule_smoke(window, cx);
        }
        if let Some(old) = self.retired.take() {
            let _ = window.drop_image(old);
        }
        let width = f32::from(window.viewport_size().width);
        let body = if self.page == Page::Player {
            self.player_view(cx).into_any_element()
        } else {
            self.catalog.render(self.page, width, cx).into_any_element()
        };
        div()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .font_family("Segoe UI")
            .flex()
            .flex_col()
            .children(
                (self.page != Page::Player && self.page != Page::Account)
                    .then(|| self.nav(width, cx)),
            )
            .child(body)
    }
}

fn main() {
    // Explicit, authorized input: e.g. the existing local synthetic fixture.
    let mut args = std::env::args().skip(1);
    let source = args.next();
    let smoke = match args.next() {
        None => None,
        Some(flag) if flag == "--smoke-log" => {
            if !source
                .as_ref()
                .is_some_and(|url| url.starts_with("http://127.0.0.1:"))
            {
                eprintln!("Smoke mode requires explicit loopback HTTP fixture URL");
                return;
            }
            let Some(path) = args.next() else {
                eprintln!("--smoke-log needs path");
                return;
            };
            if args.next().is_some() {
                eprintln!("Unexpected smoke argument");
                return;
            }
            match smoke::SmokeLog::create(std::path::Path::new(&path)) {
                Ok(log) => Some(log),
                Err(err) => {
                    eprintln!("Cannot create smoke log: {err}");
                    return;
                }
            }
        }
        Some(_) => {
            eprintln!("Unexpected argument; expected --smoke-log");
            return;
        }
    };
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(960.0), px(640.0))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("AnimeView · GPUI".into()),
                        appears_transparent: false,
                        ..Default::default()
                    }),
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        let mut view = AnimeView::new(source.clone(), smoke, cx);
                        if let Some(source) = source {
                            view.open_url(source, window, cx);
                        } else {
                            view.catalog_ready = true;
                            view.catalog.refresh("auto", cx);
                            view.catalog.profile(Action::View, cx);
                        }
                        view
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
