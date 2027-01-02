#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod components;
mod dropdown;
use dropdown::dropdown;
mod diagnostics;
mod navigation;
mod playback;
mod player;
mod screens;
mod theme;
use components::nav_icon;
use navigation::load_brand_logo;
use theme::*;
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
    menu: Option<dropdown::Menu>,
    page: Page,
    account_return: Page,
    screens: screens::Screens,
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
            menu: None,
            page: Page::Catalog,
            account_return: Page::Catalog,
            screens: screens::Screens::new(cx),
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
            self.screens.render(self.page, width, cx).into_any_element()
        };
        div()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(FG))
            .font_family(FONT)
            .flex()
            .flex_col()
            .children(
                (self.page != Page::Player && self.page != Page::Account)
                    .then(|| self.nav(width, cx)),
            )
            .child(body)
            .children(self.screens.filter_layer(cx))
            .children(self.menu_layer(window, cx))
            .children(self.screens.unavailable_layer(window, cx))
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
                            view.screens.refresh("auto", cx);
                            view.screens.profile(Action::View, cx);
                        }
                        view
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
