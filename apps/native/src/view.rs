pub(crate) mod select;
use select::Menu;
mod catalog;
mod detail;
mod playback;
mod profile;
use super::*;
use iced::{
    color, font,
    widget::{
        button, column, container, image, progress_bar, row, scrollable, slider, space, svg, text,
        text_input, Column, Row,
    },
    Alignment::Center,
    Color, ContentFit, Element, Fill, Font, Theme,
};
type Ui<'a> = Element<'a, Msg>;
pub const FACE: Font = Font::with_name(if cfg!(target_os = "macos") {
    "Helvetica Neue"
} else {
    "Segoe UI"
});
const BG: Color = color!(0x101013);
const SIDE: Color = color!(0x19191d);
const PANEL: Color = color!(0x28282d);
const ACTIVE: Color = color!(0x3d3d42);
const FG: Color = color!(0xf6f6f8);
const MUTED: Color = color!(0xa7a7b0);
const ACCENT: Color = color!(0xffffff);
const BLUE: Color = color!(0x70b7ff);
const GOLD: Color = color!(0xffca61);
pub fn theme(_: &App) -> Theme {
    Theme::custom(
        "AnimeView",
        iced::theme::Palette {
            background: BG,
            text: FG,
            primary: BLUE,
            ..iced::theme::Palette::DARK
        },
    )
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice<T>(T, String);
impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
fn panel(bg: Color, r: f32) -> container::Style {
    container::Style {
        background: Some(bg.into()),
        border: iced::border::rounded(r),
        ..Default::default()
    }
}
fn bold<'a>(s: impl Into<String>, size: u32) -> text::Text<'a> {
    text(s.into())
        .font(Font {
            weight: font::Weight::Bold,
            ..FACE
        })
        .size(size)
        .wrapping(text::Wrapping::WordOrGlyph)
}
fn note<'a>(s: impl Into<String>) -> text::Text<'a> {
    text(s.into()).size(14).color(MUTED)
}
fn style(bg: Color, ink: Color, status: button::Status) -> button::Style {
    let (b, c) = match status {
        button::Status::Hovered if bg == ACCENT => (FG, BG),
        button::Status::Hovered => (ACTIVE, FG),
        button::Status::Pressed => (ACCENT, BG),
        button::Status::Disabled => (PANEL, MUTED),
        _ => (bg, ink),
    };
    button::Style {
        background: Some(b.into()),
        text_color: c,
        border: iced::border::rounded(8),
        ..Default::default()
    }
}
fn action<'a>(s: impl Into<String>, msg: impl Into<Option<Msg>>, primary: bool) -> Ui<'a> {
    let (bg, ink) = if primary { (ACCENT, BG) } else { (PANEL, FG) };
    crate::focus::button(text(s.into()).size(14))
        .on_press_maybe(msg.into())
        .padding([10, 14])
        .style(move |_, status| pill(bg, ink, status))
        .into()
}
fn icon<'a>(path: &str, on: bool) -> Ui<'a> {
    glyph(path, if on { BLUE } else { MUTED }, 20.)
}
fn pill(bg: Color, ink: Color, status: button::Status) -> button::Style {
    let mut v = style(bg, ink, status);
    v.border.radius = iced::border::Radius::from(99);
    v
}
fn chrome(on: bool, s: button::Status) -> button::Style {
    let mut v = pill(if on { ACTIVE } else { color!(0x1e1e22) }, MUTED, s);
    v.border = v.border.width(1).color(if on {
        color!(0x727276)
    } else {
        color!(0x303034)
    });
    v
}
fn glyph<'a>(path: &str, c: Color, size: f32) -> Ui<'a> {
    let [r, g, b, _] = c.into_rgba8();
    let stroke = format!("#{r:02x}{g:02x}{b:02x}");
    let bytes = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="{stroke}" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7"><path d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(bytes.into_bytes()))
        .width(size)
        .height(size)
        .into()
}
impl App {
    fn heading(&self, p: Page) -> &'static str {
        match p {
            Page::Catalog => self.tr("Каталог", "Catalog"),
            Page::Favorites => self.tr("Избранное", "Favorites"),
            Page::History => self.tr("История", "History"),
            Page::Account => self.tr("Профиль", "Profile"),
            Page::Settings => self.tr("Настройки", "Settings"),
        }
    }
    fn tab_bounds(&self, page: Page) -> (f32, f32) {
        let widths = if self.en {
            [102., 114., 98.]
        } else {
            [104., 134., 108.]
        };
        let index = page as usize;
        (
            widths[..index].iter().sum::<f32>() + 4. * index as f32,
            widths[index],
        )
    }
    fn nav(&self, page: Page, path: &str) -> Ui<'_> {
        let active = self.page == page && self.selected.is_null();
        let ink = if active { FG } else { MUTED };
        crate::focus::button(
            container(
                row![
                    glyph(path, ink, 14.),
                    text(self.heading(page))
                        .font(Font {
                            weight: font::Weight::Semibold,
                            ..FACE
                        })
                        .size(13)
                ]
                .spacing(6)
                .align_y(Center),
            )
            .center_x(self.tab_bounds(page).1)
            .center_y(34),
        )
        .padding(0)
        .on_press(Msg::Page(page))
        .style(move |_, s| pill(Color::TRANSPARENT, ink, s))
        .into()
    }
    fn header(&self) -> Ui<'_> {
        use Page::*;
        let brand = crate::focus::button(
            row![
                image(self.logo.clone())
                    .width(32)
                    .height(32)
                    .border_radius(16),
                bold("AnimeView", 16)
            ]
            .align_y(Center)
            .spacing(8),
        )
        .padding(0)
        .on_press(Msg::Page(Catalog))
        .style(|_, _| button::Style {
            text_color: FG,
            ..Default::default()
        });
        let labels = row![
            self.nav(
                Catalog,
                "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z"
            ),
            self.nav(Favorites, "M6 3h12v18l-6-4-6 4z"),
            self.nav(History, "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2"),
        ]
        .align_y(Center)
        .spacing(4);
        let mut tabs = iced::widget::Stack::new().push(labels);
        if matches!(self.page, Catalog | Favorites | History) && self.selected.is_null() {
            let (mut x, mut w) = self.tab_bounds(self.page);
            if let Some((from, start)) = self.tab_motion {
                let (old_x, old_w) = self.tab_bounds(from);
                let t = (start.elapsed().as_secs_f32() / 0.26).min(1.);
                let left = (1. - t).powi(3);
                x += (old_x - x) * left;
                w += (old_w - w) * left;
                // Stretch briefly, then settle inside the target tab.
                let stretch = 8. * (t * std::f32::consts::TAU).sin() * (1. - t);
                let (last, last_width) = self.tab_bounds(History);
                w += stretch;
                x = (x - stretch * 0.5).clamp(0., last + last_width - w);
            }
            tabs = tabs.push_under(row![
                space().width(x),
                container(space())
                    .width(w)
                    .height(34)
                    .style(|_| panel(ACTIVE, 99.))
            ]);
        }
        let tabs = container(tabs)
            .padding(4)
            .style(|_| panel(color!(0x1e1e22), 99.));
        let prompt = match self.page {
            History => self.tr("Поиск в истории", "Search history"),
            Favorites => self.tr("В избранном", "Search favorites"),
            _ => self.tr("Поиск по названию…", "Search titles…"),
        };
        let mut search = row![
            glyph("M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0m-2 6 6 6", MUTED, 14.),
            text_input(prompt, self.query())
                .id("search")
                .padding([6, 0])
                .size(13)
                .width(Fill)
                .on_input(Msg::Search)
                .style(|theme, s| {
                    let mut field = text_input::default(theme, s);
                    field.background = Color::TRANSPARENT.into();
                    field.border = iced::Border::default();
                    if matches!(s, text_input::Status::Focused { .. }) {
                        field.border = iced::border::rounded(6).width(1).color(MUTED)
                    }
                    field.placeholder = MUTED;
                    field.value = FG;
                    field
                })
        ]
        .align_y(Center)
        .spacing(8);
        if !self.query().is_empty() {
            search = search.push(
                crate::focus::button(glyph("M6 6l12 12M6 18 18 6", MUTED, 14.))
                    .padding(2)
                    .on_press(Msg::Search(String::new()))
                    .style(|_, s| pill(Color::TRANSPARENT, FG, s)),
            )
        } else if self.width > 1150. {
            search = search.push(
                container(
                    text(if cfg!(target_os = "macos") {
                        "⌘K"
                    } else {
                        "Ctrl K"
                    })
                    .size(10)
                    .color(MUTED),
                )
                .padding([3, 5])
                .style(|_| panel(PANEL, 4.)),
            )
        }
        let search = container(search)
            .width((self.width * 0.2).clamp(185., 320.))
            .padding([0, 12])
            .center_y(36)
            .style(|_| panel(color!(0x1e1e22), 99.));
        let profile=crate::focus::button(container(glyph("M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0M6 19a6 5 0 0 1 12 0",color!(0xb9dbff),19.)).center(32)).padding(0).on_press(Msg::Page(Account)).style(|_,s|pill(color!(0x24384f),FG,s));
        let on = self.page == Settings;
        let settings=crate::focus::button(container(glyph("M9 4l1-2h4l1 2 2 1 3-.1 2 4-2 2v2l2 2-2 4-3-.1-2 1-1 2h-4l-1-2-2-1-3 .1-2-4 2-2v-2L2 9l2-4 3 .1z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",if on{FG}else{MUTED},16.)).center(32)).padding(0).on_press(Msg::Page(Settings)).style(move|_,s|chrome(on,s));
        let locale = crate::focus::button(
            container(bold(self.tr("RU", "EN"), 11))
                .center_x(38)
                .center_y(32),
        )
        .padding(0)
        .on_press(Msg::Language)
        .style(|_, s| chrome(false, s));
        let right = row![search, profile, settings, locale]
            .align_y(Center)
            .spacing(8);
        let header = container(
            row![brand, space().width(Fill), tabs, space().width(Fill), right].align_y(Center),
        )
        .padding([0, 24])
        .center_y(66)
        .width(Fill)
        .style(|_| panel(color!(0x121216), 0.));
        let mut layers = iced::widget::stack![header];
        if let Some(start) = self.motion.detail_started {
            layers = layers.push(
                container(motion::loading::bar(start, self.motion.detail_done))
                    .align_bottom(Fill)
                    .width(Fill),
            );
        }
        layers.into()
    }
    // Keep the existing fallback visible until the higher-priority image has faded in.
    fn artwork_view(
        &self,
        urls: &[&str],
        width: impl Into<iced::Length>,
        height: impl Into<iced::Length>,
        radius: f32,
    ) -> Option<Ui<'static>> {
        self.artwork_layer(urls, width, height, radius, 1.)
    }
    fn artwork_layer(
        &self,
        urls: &[&str],
        width: impl Into<iced::Length>,
        height: impl Into<iced::Length>,
        radius: f32,
        strength: f32,
    ) -> Option<Ui<'static>> {
        let (width, height) = (width.into(), height.into());
        let mut available = urls.iter().filter_map(|url| match self.images.get(*url)? {
            Artwork::Ready(art, start) => Some((art, start)),
            _ => None,
        });
        let pending = urls
            .iter()
            .filter_map(|url| self.images.get(*url))
            .find(|art| !matches!(art, Artwork::Failed))
            .is_some_and(|art| matches!(art, Artwork::Loading));
        let Some((art, start)) = available.next() else {
            return pending.then(|| motion::loading::shimmer(width, height, radius, false));
        };
        let layer = |a: &Allocation| {
            image(a.handle().clone())
                .width(width)
                .height(height)
                .content_fit(ContentFit::Cover)
                .border_radius(radius)
        };
        let opacity = motion::opacity(*start);
        if pending {
            return Some(
                iced::widget::stack![
                    layer(art).opacity(opacity * strength),
                    motion::loading::shimmer(width, height, radius, true)
                ]
                .into(),
            );
        }
        if opacity >= 1. || strength < 1. {
            return Some(layer(art).opacity(opacity * strength).into());
        }
        let base: Ui = match available.next() {
            Some((other, time)) => layer(other).opacity(motion::opacity(*time)).into(),
            None => container(space())
                .width(width)
                .height(height)
                .style(move |_| panel(color!(0x25252b), radius))
                .into(),
        };
        Some(iced::widget::stack![base, layer(art).opacity(opacity)].into())
    }
    fn name<'a>(&self, t: &'a Value) -> &'a str {
        if self.en && !string(&t["title_en"]).is_empty() {
            string(&t["title_en"])
        } else {
            string(&t["title_ru"])
        }
    }
    fn message(&self, e: &str) -> &'static str {
        match e {
            "preferences" => self.tr(
                "Не удалось сохранить настройки плеера.",
                "Could not save player settings.",
            ),
            "network" => self.tr(
                "Сервер недоступен. Проверьте подключение.",
                "Server unavailable. Check your connection.",
            ),
            "invalid" => self.tr(
                "Логин от 3 символов, пароль от 6.",
                "Use 3 or more characters for username and 6 for password.",
            ),
            "credentials" => self.tr(
                "Проверьте логин и пароль.",
                "Check your username and password.",
            ),
            "taken" => self.tr("Этот логин занят.", "Username already taken."),
            "vault" => self.tr(
                "Нет доступа к системному хранилищу паролей.",
                "Cannot access the system credential store.",
            ),
            "storage" => self.tr(
                "Не удалось прочитать или сохранить данные на диске.",
                "Could not read or write local data.",
            ),
            "missing" => self.tr(
                "Тайтл не найден. Обновите каталог в настройках.",
                "Title unavailable. Refresh catalog in Settings.",
            ),
            "unauthorized" => self.tr(
                "Сессия истекла. Войдите заново.",
                "Session expired. Sign in again.",
            ),
            "source" => self.tr(
                "Источник недоступен. Выберите другой вариант.",
                "Source unavailable. Try another option.",
            ),
            _ => self.tr(
                "Не удалось выполнить действие. Повторите попытку.",
                "Unable to complete the action. Please retry.",
            ),
        }
    }
    pub fn view(&self) -> Ui<'_> {
        if self.video.open {
            return self.player();
        }
        let mut content = column![].spacing(16);
        if let Some(e) = &self.error {
            content = content.push(
                container(
                    row![
                        text(self.message(e)).size(14).color(GOLD).width(Fill),
                        action(self.tr("Закрыть", "Dismiss"), Msg::Dismiss, false)
                    ]
                    .align_y(Center),
                )
                .padding([8, 18]),
            );
        }
        if self.page == Page::Account {
            let bg: Ui = match &self.background {
                Some(h) => image(h.clone())
                    .content_fit(ContentFit::Cover)
                    .width(Fill)
                    .height(Fill)
                    .into(),
                None => space().width(Fill).height(Fill).into(),
            };
            let modal = container(motion::smooth(
                scrollable(
                    content
                        .push(self.account_view())
                        .align_x(Center)
                        .max_width(392),
                )
                .width(404),
            ))
            .center(Fill)
            .padding(16);
            return iced::widget::stack![
                bg,
                container(modal).style(|_| panel(Color::from_rgba8(0, 0, 4, 0.55), 0.))
            ]
            .into();
        }
        let detail = !self.selected.is_null();
        content = content.push(if detail {
            self.card()
        } else {
            match self.page {
                Page::Catalog => self.catalog(),
                Page::Settings => self.settings(),
                _ => self.library(),
            }
        });
        let margin = if detail {
            0.
        } else if self.page == Page::Settings {
            self.width * 0.04
        } else {
            self.width * 0.03
        };
        column![
            self.header(),
            motion::smooth_page(
                scrollable(
                    container(content)
                        .padding(iced::Padding {
                            top: 0.,
                            bottom: 44.,
                            left: margin,
                            right: margin
                        })
                        .width(Fill)
                )
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(5).scroller_width(5)
                ))
                .style(|theme, s| {
                    let mut v = scrollable::default(theme, s);
                    v.vertical_rail.background = None;
                    v.vertical_rail.scroller.background = Color::WHITE.scale_alpha(0.18).into();
                    v.vertical_rail.scroller.border = iced::border::rounded(4);
                    v
                })
                .id("main")
                .height(Fill)
                .width(Fill),
                self.expanded && self.page == Page::Catalog && !detail
            )
        ]
        .height(Fill)
        .into()
    }
    fn records(&self, history: bool) -> Vec<&Value> {
        let mut records: Vec<_> = list(&self.profile["records"])
            .iter()
            .filter(|r| {
                if history {
                    !r["progress"].is_null() || r["watched"] == true
                } else {
                    r["favorite"] == true
                }
            })
            .collect();
        if history {
            records.sort_by_key(|r| {
                std::cmp::Reverse(r["progress"]["updated_at"].as_u64().unwrap_or(0))
            })
        }
        records
    }
    fn personal<'a>(&self, r: &Value, history: bool, hero: bool) -> Ui<'a> {
        let mut t = self
            .titles
            .iter()
            .find(|t| t["id"] == r["title_id"])
            .or_else(|| self.saved.get(string(&r["title_id"])))
            .unwrap_or(&r["summary"])
            .clone();
        t["id"] = r["title_id"].clone();
        let p = &r["progress"];
        let pos = p["position_sec"].as_f64().unwrap_or_default();
        let dur = p["duration_sec"].as_f64().unwrap_or_default();
        let mut info =
            column![bold(short(self.name(&t), 66), if hero { 22 } else { 17 })].spacing(8);
        if !p.is_null() {
            info = info.push(note(format!(
                "{} {}   ·   {} / {}",
                self.tr("Серия", "Episode"),
                number(&p["episode"]),
                clock(pos),
                clock(dur)
            )));
            if dur > 0. {
                info = info.push(progress_bar(0.0..=1.0, (pos / dur) as f32).girth(4))
            }
        }
        if p.is_null() {
            info = info.push(note(format!(
                "{}    {}",
                number(&t["year"]),
                list(&t["genres"])
                    .iter()
                    .take(2)
                    .map(string)
                    .collect::<Vec<_>>()
                    .join(" · ")
            )))
        }
        let mut line = row![crate::focus::button(
            row![self.poster(&t, 62.), info].spacing(16).align_y(Center)
        )
        .padding(8)
        .width(Fill)
        .style(|_, status| button::Style {
            text_color: match status {
                button::Status::Hovered => color!(0xa7d3ff),
                button::Status::Pressed => BLUE,
                _ => FG,
            },
            ..button::Style::default()
        })
        .on_press(Msg::Open(t.clone(), false))]
        .spacing(if hero { 16 } else { 14 })
        .align_y(Center);
        if !p.is_null() {
            line = line.push(action(
                if p["watched"] == true {
                    self.tr("Сначала", "Replay")
                } else {
                    self.tr("Продолжить", "Resume")
                },
                Msg::Open(t.clone(), true),
                true,
            ))
        }
        if !hero {
            line = line.push(action(
                self.tr("Убрать", "Remove"),
                if history {
                    Msg::Remove(string(&r["title_id"]).into())
                } else {
                    Msg::Bookmark(t)
                },
                false,
            ))
        }
        container(line)
            .padding(if hero {
                iced::Padding::from(12).right(20)
            } else {
                iced::Padding::from(10)
            })
            .style(move |_| panel(if hero { PANEL } else { SIDE }, 12.))
            .into()
    }
    fn library(&self) -> Ui<'_> {
        let history = self.page == Page::History;
        let q = self.query().trim().to_lowercase();
        let matches: Vec<_> = self
            .records(history)
            .into_iter()
            .filter(|r| {
                let t = &r["summary"];
                [string(&t["title_ru"]), string(&t["title_en"])]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
            })
            .collect();
        let mut rows =
            Column::new()
                .spacing(18)
                .width(Fill)
                .max_width(if history { 960 } else { 1550 });
        rows = rows.push(
            row![
                bold(self.heading(self.page), 30),
                note(matches.len().to_string())
            ]
            .align_y(Center)
            .spacing(10),
        );
        if history {
            for r in &matches {
                rows = rows.push(self.personal(r, true, false));
            }
        } else {
            let width = (self.width * 0.94).min(1550.);
            let (cols, gap) = if self.list_mode {
                (2, 24.)
            } else {
                (((width + 18.) / 184.).floor() as usize, 18.)
            };
            let w = ((width + gap) / cols as f32 - gap).floor();
            for chunk in matches.chunks(cols.max(1)) {
                let mut line = Row::new().spacing(gap);
                for r in chunk {
                    let id = string(&r["title_id"]);
                    let mut t = self
                        .saved
                        .get(id)
                        .or_else(|| self.titles.iter().find(|t| t["id"] == id))
                        .unwrap_or(&r["summary"])
                        .clone();
                    t["id"] = json!(id);
                    line = line.push(self.tile(&t, w));
                }
                rows = rows.push(line)
            }
        }
        if matches.is_empty() {
            let msg = if !q.is_empty() {
                self.tr("Совпадений нет", "No matches")
            } else if history {
                self.tr(
                    "Начните смотреть серию, чтобы продолжить с этого места.",
                    "Start an episode to resume it here.",
                )
            } else {
                self.tr(
                    "Нажмите на закладку в каталоге, чтобы сохранить тайтл.",
                    "Use the bookmark in the catalog to save a title.",
                )
            };
            rows = rows.push(note(msg)).push(action(
                self.tr("Открыть каталог", "Open catalog"),
                Msg::Page(Page::Catalog),
                true,
            ))
        }
        container(rows).center_x(Fill).padding([36, 0]).into()
    }
    fn sync_note(&self) -> Ui<'_> {
        let s = &self.status;
        let label = if self.syncing {
            match s.phase {
                "downloading" => self.tr("Загрузка каталога", "Downloading catalog"),
                "importing" => self.tr("Подготовка поиска", "Preparing search"),
                _ => self.tr("Проверка обновлений", "Checking for updates"),
            }
        } else if s.error.is_some() || s.revision.is_none() {
            if s.revision.is_some() {
                self.tr(
                    "Открыта сохранённая копия каталога",
                    "Using the saved catalog",
                )
            } else {
                self.tr("Не удалось загрузить каталог", "Could not load catalog")
            }
        } else {
            self.tr("Каталог обновлён", "Catalog up to date")
        };
        let mut line = column![note(label)].spacing(10);
        if self.syncing {
            if let Some(p) = s.progress {
                line = line
                    .push(progress_bar(0.0..=100., p as f32).girth(5))
                    .push(note(format!("{p}%")))
            }
        } else if s.error.is_some() || s.revision.is_none() {
            line = line.push(action(
                self.tr("Повторить", "Retry"),
                Msg::Sync("refresh"),
                false,
            ))
        }
        line.into()
    }
}
