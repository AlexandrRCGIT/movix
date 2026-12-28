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
const BG: Color = color!(0x0e1016);
const SIDE: Color = color!(0x151821);
const PANEL: Color = color!(0x202532);
const ACTIVE: Color = color!(0x303955);
const FG: Color = color!(0xf5f6fc);
const MUTED: Color = color!(0xb5bfd3);
const ACCENT: Color = color!(0xa7c2ff);
const GOLD: Color = color!(0xffd789);
pub fn theme(_: &App) -> Theme {
    Theme::custom(
        "AnimeView",
        iced::theme::Palette {
            background: BG,
            text: FG,
            primary: ACCENT,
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
        .style(move |_, status| style(bg, ink, status))
        .into()
}
fn icon<'a>(path: &str, on: bool) -> Ui<'a> {
    let stroke = if on { "#b4ceff" } else { "#bbc5d8" };
    let bytes = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="{stroke}" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7"><path d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(bytes.into_bytes()))
        .width(20)
        .height(20)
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
    fn nav(&self, page: Page, path: &str) -> Ui<'_> {
        let active = self.page == page;
        crate::focus::button(
            row![icon(path, active), text(self.heading(page)).size(15)]
                .spacing(12)
                .align_y(Center),
        )
        .width(Fill)
        .padding([13, 14])
        .on_press(Msg::Page(page))
        .style(move |_, s| {
            style(
                if active {
                    ACTIVE
                } else if s == button::Status::Hovered {
                    PANEL
                } else {
                    Color::TRANSPARENT
                },
                if active { ACCENT } else { MUTED },
                if s == button::Status::Hovered {
                    button::Status::Active
                } else {
                    s
                },
            )
        })
        .into()
    }
    fn sidebar(&self) -> Ui<'_> {
        use Page::*;
        let user = self.profile["user"]["username"]
            .as_str()
            .unwrap_or(self.tr("Гость", "Guest"));
        container(column![
            row![image(self.logo.clone()).width(36).height(36).border_radius(18),bold("AnimeView",20)].align_y(Center).spacing(9),
            space().height(28),
            self.nav(Catalog,"M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z"),
            self.nav(Favorites,"M6 3h12v18l-6-4-6 4z"),
            self.nav(History,"M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2"),
            space().height(Fill),
            crate::focus::button(row![icon("M2 6h8l2 2h10v12H2zM3 12h18",false),text(self.tr("Открыть файл","Open file")).size(15)].spacing(12).align_y(Center)).width(Fill).padding([13,14]).on_press(Msg::File).style(|_,s|style(PANEL,FG,s)),
            space().height(10),
            self.nav(Settings,"M4 6h4m4 0h8M4 17h10m4 0h2M8 6a2 2 0 1 1 4 0a2 2 0 1 1-4 0M14 17a2 2 0 1 1 4 0a2 2 0 1 1-4 0"),
            self.nav(Account,"M8 7a4 4 0 1 1 8 0a4 4 0 1 1-8 0M4 21a8 7 0 0 1 16 0"),
            container(note(short(user,17))).padding([0,14])
        ].spacing(4)).padding([24,16]).width(214).height(Fill).style(|_|panel(SIDE,0.)).into()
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
        let mut content = column![].spacing(22);
        if let Some(e) = &self.error {
            content = content.push(
                row![
                    text(self.message(e)).size(15).color(GOLD).width(Fill),
                    action(self.tr("Закрыть", "Dismiss"), Msg::Dismiss, false)
                ]
                .align_y(Center),
            );
        }
        if !self.selected.is_null() {
            content = content.push(self.card())
        } else {
            let mut top = row![bold(self.heading(self.page), 30), space().width(Fill)]
                .align_y(Center)
                .spacing(12);
            if matches!(self.page, Page::Catalog | Page::Favorites | Page::History) {
                let prompt = match self.page {
                    Page::History => self.tr("Поиск в истории", "Search history"),
                    Page::Favorites => self.tr("Поиск в избранном", "Search favorites"),
                    _ => self.tr("Поиск по названию", "Search titles"),
                };
                top = top.push(
                    text_input(prompt, self.query())
                        .id("search")
                        .width(300)
                        .style(|theme, status| {
                            let mut field = text_input::default(theme, status);
                            field.border.radius = iced::border::Radius::from(10);
                            field.background = SIDE.into();
                            field
                        })
                        .size(15)
                        .padding(11)
                        .on_input(Msg::Search),
                );
                if !self.query().is_empty() {
                    top = top.push(action(
                        self.tr("Сбросить", "Clear"),
                        Msg::Search(String::new()),
                        false,
                    ))
                }
            }
            content = content.push(top).push(match self.page {
                Page::Catalog => self.catalog(),
                Page::Account => self.account_view(),
                Page::Settings => self.settings(),
                _ => self.library(),
            })
        }
        row![
            self.sidebar(),
            scrollable(container(content).padding(28).width(Fill))
                .id("main")
                .height(Fill)
                .width(Fill)
        ]
        .height(Fill)
        .into()
    }
    fn poster<'a>(&self, t: &Value, w: f32) -> Ui<'a> {
        let h = (w * 1.41).round();
        let body: Ui = match self.images.get(string(&t["poster_url"])) {
            Some(Some(handle)) => image(handle.handle().clone())
                .width(w)
                .height(h)
                .content_fit(ContentFit::Cover)
                .border_radius(10)
                .into(),
            _ => container(
                column![
                    bold(short(self.name(t), 44), if w > 120. { 18 } else { 12 }),
                    note(number(&t["year"]))
                ]
                .spacing(10),
            )
            .padding(12)
            .center_y(h)
            .width(w)
            .clip(true)
            .style(|_| panel(PANEL, 10.))
            .into(),
        };
        body
    }
    fn tile<'a>(&self, t: &Value, w: f32) -> Ui<'a> {
        let saved = self.record(string(&t["id"]))["favorite"] == true;
        let mut meta = row![note(number(&t["year"]))].spacing(8);
        if let Some(score) = list(&t["ratings"])
            .iter()
            .find_map(|r| r["score"].as_f64().filter(|v| *v > 0.))
        {
            meta = meta.push(text(format!("★ {score:.1}")).size(14).color(GOLD))
        }
        let title = short(self.name(t), (w / 4.9) as usize);
        column![
            crate::focus::button(
                column![
                    self.poster(t, w),
                    container(bold(title, 15)).width(w).height(40).clip(true)
                ]
                .spacing(10)
            )
            .padding(0)
            .on_press(Msg::Open(t.clone(), false))
            .style(|_, s| style(Color::TRANSPARENT, FG, s)),
            row![
                meta,
                space().width(Fill),
                crate::focus::button(icon(
                    if saved {
                        "M6 3h12v18l-6-4-6 4zM9 10l2 2 4-5"
                    } else {
                        "M6 3h12v18l-6-4-6 4z"
                    },
                    saved
                ))
                .padding(6)
                .style(move |_, s| style(if saved { ACTIVE } else { Color::TRANSPARENT }, FG, s))
                .on_press(Msg::Bookmark(t.clone()))
            ]
            .align_y(Center)
        ]
        .width(w)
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
        .style(|_, s| style(Color::TRANSPARENT, FG, s))
        .on_press(Msg::Open(t.clone(), false))]
        .spacing(14)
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
            .padding(if hero { 20 } else { 10 })
            .style(move |_| panel(if hero { PANEL } else { SIDE }, 12.))
            .into()
    }
    fn library(&self) -> Ui<'_> {
        let history = self.page == Page::History;
        let q = self.query().trim().to_lowercase();
        let mut rows = Column::new().spacing(10);
        let mut found = false;
        for r in self.records(history) {
            let t = &r["summary"];
            if ![string(&t["title_ru"]), string(&t["title_en"])]
                .iter()
                .any(|s| s.to_lowercase().contains(&q))
            {
                continue;
            }
            rows = rows.push(self.personal(r, history, false));
            found = true;
        }
        if !found {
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
        rows.into()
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
    fn feature(&self) -> Option<Ui<'_>> {
        let loaded: Vec<_> = list(&self.meta["featured"])
            .iter()
            .filter_map(|t| {
                self.images
                    .get(string(&t["backdrop"]))?
                    .as_ref()
                    .map(|h| (t, h))
            })
            .collect();
        if loaded.is_empty() {
            return None;
        }
        let at = self.slide % loaded.len();
        let (t, h) = loaded[at];
        let height = if self.width < 1100. { 198. } else { 238. };
        let title = short(self.name(t), if self.width < 1100. { 34 } else { 50 });
        let genres = list(&t["genres"])
            .iter()
            .take(2)
            .map(string)
            .collect::<Vec<_>>()
            .join("   /   ");
        let mut footer = row![
            action(
                self.tr("Подробнее  ›", "Details  ›"),
                Msg::Open(t.clone(), false),
                true
            ),
            space().width(Fill)
        ]
        .align_y(Center)
        .spacing(6);
        if loaded.len() > 1 {
            footer = footer
                .push(action(
                    "‹",
                    Msg::Slide((at + loaded.len() - 1) % loaded.len()),
                    false,
                ))
                .push(action("›", Msg::Slide((at + 1) % loaded.len()), false))
        }
        let copy = column![
            text(self.tr("Недавно обновлено", "Recently updated"))
                .size(14)
                .color(ACCENT),
            container(bold(title, if self.width < 1100. { 23 } else { 28 }))
                .width(((self.width - 280.) * 0.53).min(640.))
                .height(if self.width < 1100. { 60 } else { 74 })
                .clip(true),
            note(format!("{}    {}", number(&t["year"]), genres)),
            space().height(Fill),
            footer
        ]
        .spacing(6);
        let shade = iced::gradient::Linear::new(std::f32::consts::FRAC_PI_2)
            .add_stop(0., color!(0x192338))
            .add_stop(0.32, color!(0x192338, 0.97))
            .add_stop(0.56, color!(0x192338, 0.72))
            .add_stop(0.85, color!(0x192338, 0.04));
        Some(
            iced::widget::stack![
                image(h.handle().clone())
                    .content_fit(ContentFit::Cover)
                    .border_radius(14)
                    .width(Fill)
                    .height(height),
                container(copy)
                    .width(Fill)
                    .height(height)
                    .padding(if self.width < 1100. { 16 } else { 24 })
                    .style(move |_| container::Style {
                        background: Some(shade.into()),
                        border: iced::border::rounded(14),
                        ..Default::default()
                    })
            ]
            .height(height)
            .width(Fill)
            .into(),
        )
    }
    fn catalog(&self) -> Ui<'_> {
        let mut body = column![].spacing(20);
        if self.syncing || self.status.error.is_some() || self.status.revision.is_none() {
            body = body.push(self.sync_note())
        }
        if self.offset == 0 && self.queries[0].is_empty() && !self.expanded {
            if let Some(r) = self
                .records(true)
                .into_iter()
                .find(|r| !r["progress"].is_null() && r["progress"]["watched"] != true)
            {
                body = body.push(self.personal(r, true, true))
            } else if self.filters.choices == [0; 6] && self.filters.genres.is_empty() {
                if let Some(feature) = self.feature() {
                    body = body.push(feature)
                }
            }
        }
        if self.status.revision.is_none() {
            return body.into();
        }
        let total = self.meta["total"].as_u64().unwrap_or(0);
        let mut tools = row![].spacing(6).align_y(Center);
        for (i, s) in [
            self.tr("Все", "All"),
            self.tr("Выходят", "Airing"),
            self.tr("Завершены", "Completed"),
        ]
        .iter()
        .enumerate()
        {
            tools = tools.push(action(*s, Msg::Filter(0, i), self.filters.choices[0] == i))
        }
        if total > 0 {
            tools = tools.push(note(format!("  {total}")))
        }
        tools = tools
            .push(space().width(Fill))
            .push(action(
                self.tr("Фильтры", "Filters"),
                Msg::Filters,
                self.expanded,
            ))
            .push(action(
                if self.list_mode {
                    self.tr("Сетка", "Grid")
                } else {
                    self.tr("Список", "List")
                },
                Msg::Layout,
                false,
            ));
        body = body.push(tools);
        if self.expanded {
            body = body.push(self.filter_view())
        }
        if self.loading {
            body = body.push(note(self.tr("Поиск…", "Searching…")))
        } else if total == 0 {
            body = body
                .push(note(self.tr("Ничего не найдено", "No titles found")))
                .push(action(
                    self.tr("Сбросить условия", "Reset filters"),
                    Msg::Reset,
                    false,
                ))
        }
        let width = self.width - 282.;
        let columns = (width / 184.).floor().max(3.) as usize;
        let w = ((width + 16.) / columns as f32 - 16.).floor();
        for group in self.titles.chunks(if self.list_mode { 1 } else { columns }) {
            let mut line = Row::new().spacing(16);
            for t in group {
                if self.list_mode {
                    line = line.push(
                        crate::focus::button(
                            row![
                                self.poster(t, 72.),
                                column![
                                    bold(self.name(t), 17),
                                    note(format!(
                                        "{}   {}",
                                        number(&t["year"]),
                                        string(&t["status"])
                                    )),
                                    note(short(string(&t["synopsis"]), 100))
                                ]
                                .spacing(6)
                            ]
                            .align_y(Center)
                            .spacing(18),
                        )
                        .on_press(Msg::Open(t.clone(), false))
                        .padding(12)
                        .width(Fill)
                        .style(|_, s| style(SIDE, FG, s)),
                    );
                } else {
                    line = line.push(self.tile(t, w))
                }
            }
            body = body.push(line)
        }
        let end = self.offset + self.titles.len();
        if self.offset > 0 || total > end as u64 {
            body = body.push(
                row![
                    action(
                        self.tr("‹  Назад", "‹  Previous"),
                        (!self.loading && self.offset > 0)
                            .then_some(Msg::Offset(self.offset.saturating_sub(PAGE_SIZE))),
                        false
                    ),
                    note(format!("{}–{} / {total}", self.offset + 1, end)),
                    action(
                        self.tr("Дальше  ›", "Next  ›"),
                        (!self.loading && total > end as u64).then_some(Msg::Offset(end)),
                        false
                    )
                ]
                .spacing(18)
                .align_y(Center),
            )
        }
        body.into()
    }
    fn filter_view(&self) -> Ui<'_> {
        let groups = [
            (
                "Источник",
                "Source",
                "Все|AniLibria|Kodik|Оба",
                "All|AniLibria|Kodik|Both",
            ),
            (
                "Год",
                "Year",
                "Все|С 2020|2010–2019|До 2010",
                "All|Since 2020|2010–2019|Before 2010",
            ),
            (
                "Длина",
                "Length",
                "Все|Фильм|2–13|14–26|27+",
                "All|Movie|2–13|14–26|27+",
            ),
            ("Рейтинг", "Rating", "Все|6+|7+|8+|9+", "All|6+|7+|8+|9+"),
            (
                "Сортировка",
                "Sort",
                "Обновления|Новые|Старые|А–Я|Серии||Рейтинг ↓|Рейтинг ↑",
                "Updated|Newest|Oldest|A–Z|Episodes||Top rated|Lowest rated",
            ),
        ];
        let mut content = column![].spacing(10);
        for (i, (ru, en, a, b)) in groups.into_iter().enumerate() {
            let mut opts = row![].spacing(6);
            for (j, s) in self
                .tr(a, b)
                .split('|')
                .enumerate()
                .filter(|(_, s)| !s.is_empty())
            {
                opts = opts.push(action(
                    s,
                    Msg::Filter(i + 1, j),
                    self.filters.choices[i + 1] == j,
                ))
            }
            content =
                content.push(row![note(self.tr(ru, en)).width(115), opts.wrap()].align_y(Center))
        }
        let mut genres = row![].spacing(6);
        let search = self.genre_search.trim().to_lowercase();
        let mut genre_names = list(&self.meta["genres"])
            .iter()
            .filter(|g| string(&g[0]).to_lowercase().contains(&search))
            .collect::<Vec<_>>();
        genre_names.sort_by_key(|g| !self.filters.genres.iter().any(|n| g[0] == *n));
        for g in genre_names
            .into_iter()
            .take(12.max(self.filters.genres.len()))
        {
            let name = string(&g[0]).to_string();
            genres = genres.push(action(
                format!("{}  {}", name, number(&g[1])),
                Msg::Genre(name.clone()),
                self.filters.genres.contains(&name),
            ))
        }
        content
            .push(
                row![
                    note(self.tr(
                        "Жанры · совпадение по всем выбранным",
                        "Genres · match all selected"
                    )),
                    space().width(Fill),
                    text_input(self.tr("Поиск жанра", "Find genre"), &self.genre_search)
                        .on_input(Msg::GenreSearch)
                        .size(14)
                        .padding(10)
                        .width(230)
                ]
                .align_y(Center),
            )
            .push(genres.wrap())
            .push(
                row![
                    action(self.tr("Сбросить", "Reset"), Msg::Reset, false),
                    action(self.tr("Готово", "Done"), Msg::Filters, true)
                ]
                .spacing(8),
            )
            .into()
    }
    fn card(&self) -> Ui<'_> {
        let t = &self.selected;
        let record = self.record(string(&t["id"]));
        let saved = record["favorite"] == true;
        let mut body =
            column![action(self.tr("‹  Назад", "‹  Back"), Msg::Back, false)].spacing(18);
        let info = [
            number(&t["year"]),
            string(&t["format"]).into(),
            list(&t["genres"])
                .iter()
                .map(string)
                .collect::<Vec<_>>()
                .join(", "),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   ");
        let mut about = column![bold(self.name(t), 28), note(info)]
            .spacing(14)
            .width(Fill);
        let description = string(&self.detail["synopsis"]);
        if !description.is_empty() {
            about = about.push(
                text(short(
                    description,
                    if self.width < 1100. { 200 } else { 360 },
                ))
                .size(15),
            )
        }
        let mut controls = row![action(
            if saved {
                self.tr("В избранном", "Saved")
            } else {
                self.tr("В избранное", "Save")
            },
            Msg::Bookmark(t.clone()),
            saved
        )]
        .spacing(6);
        let statuses: Vec<_> = [
            ("", "Без статуса", "No status"),
            ("planned", "В планах", "Planned"),
            ("watching", "Смотрю", "Watching"),
            ("completed", "Просмотрено", "Completed"),
            ("on_hold", "Отложено", "On hold"),
            ("dropped", "Брошено", "Dropped"),
        ]
        .into_iter()
        .map(|(id, ru, en)| Choice(id, self.tr(ru, en).to_owned()))
        .collect();
        let current = statuses
            .iter()
            .find(|c| c.0 == string(&record["status"]))
            .cloned();
        controls = controls.push(
            iced::widget::pick_list(statuses, current, |c| Msg::StatusChange(c.0))
                .padding(10)
                .text_size(14),
        );
        about = about.push(controls.wrap());
        body = body.push(row![self.poster(t, 174.), about].spacing(24));
        if self.detail.is_null() {
            if self.error.is_none() {
                body = body.push(note(self.tr("Загрузка…", "Loading…")))
            }
            return body.into();
        }
        let choices: Vec<_> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, track)| {
                let s = &track.episodes[0].season;
                let name = short(&track.title, 34);
                Choice(i, format!("{name}  ·  {} {s}", self.tr("Сезон", "Season")))
            })
            .collect();
        let current = choices.get(self.track).cloned();
        let selector = iced::widget::pick_list(choices, current, |c| Msg::Track(c.0))
            .padding(10)
            .text_size(14);
        if let Some(track) = self.tracks.get(self.track) {
            let all = &track.episodes;
            let matches: Vec<_> = all
                .iter()
                .enumerate()
                .filter(|(_, e)| e.matches(&self.find))
                .collect();
            let first = matches.first().map(|(i, _)| *i);
            let start = if self.find.trim().is_empty() {
                all.iter()
                    .position(|e| {
                        e.resume(record) > 0. && number(&record["progress"]["episode"]) == e.label
                    })
                    .or(first)
            } else {
                first
            };
            let play = start.map(|i| Msg::Video(Control::Play(i)));
            let caption = if let Some(i) = start {
                let verb = if all[i].resume(record) > 0. {
                    self.tr("Продолжить", "Resume")
                } else {
                    self.tr("Смотреть", "Play")
                };
                format!(
                    "{verb}  ·  {} {}",
                    self.tr("Серия", "Episode"),
                    all[i].label
                )
            } else {
                self.tr("Нет совпадений", "No matches").into()
            };
            body = body
                .push(
                    row![
                        bold(self.tr("Серии", "Episodes"), 22),
                        space().width(Fill),
                        note(self.tr("Источник и озвучка", "Source and voice")),
                        selector
                    ]
                    .align_y(Center)
                    .spacing(10),
                )
                .push(
                    row![
                        action(caption, play.clone(), true),
                        space().width(Fill),
                        note(format!("{} / {}", matches.len(), all.len())),
                        text_input(
                            self.tr("Номер или название серии", "Episode number or title"),
                            &self.find
                        )
                        .id("search")
                        .padding(10)
                        .size(14)
                        .width(240)
                        .on_input(Msg::Find)
                        .on_submit_maybe(play)
                    ]
                    .align_y(Center)
                    .spacing(10),
                );
            let mut episodes = row![].spacing(8);
            for (i, e) in matches {
                let label = if e.name.is_empty() {
                    format!("{} {}", self.tr("Серия", "Episode"), e.label)
                } else {
                    format!("{}   {}", e.label, short(&e.name, 35))
                };
                episodes = episodes.push(action(
                    label,
                    Msg::Video(Control::Play(i)),
                    e.resume(record) > 0.,
                ))
            }
            body = body.push(episodes.wrap());
        } else {
            body = body.push(note(self.tr(
                "Нет доступных серий для прямого воспроизведения.",
                "No episodes available for direct playback.",
            )))
        }
        let mut torrents = row![].spacing(6);
        let mut available = false;
        for s in list(&self.detail["sources"])
            .iter()
            .filter(|s| s["available"] == true && s["provider"] == "anilibria")
        {
            for item in list(&s["torrents"]) {
                if let Some(id) = item["id"].as_u64() {
                    available = true;
                    torrents = torrents.push(action(
                        short(string(&item["label"]), 50),
                        (!self.torrent_loading).then_some(Msg::Torrent(id)),
                        false,
                    ));
                }
            }
        }
        if available {
            body = body
                .push(bold(self.tr("Торренты", "Torrents"), 18))
                .push(torrents.wrap())
        }
        if self.torrent_loading {
            body = body.push(note(self.tr("Поиск пиров…", "Looking for peers…")))
        }
        if let Some(files) = &self.files {
            for (i, f) in files.files.iter().enumerate() {
                body = body.push(action(&f.name, Msg::TorrentFile(i), false))
            }
        }
        body.into()
    }
    fn account_view(&self) -> Ui<'_> {
        let mut form = column![note(&self.server)].spacing(16).max_width(640);
        let user = &self.profile["user"];
        if user.is_null() || self.profile["error"] == "unauthorized" {
            let submit = (!self.busy).then_some(Msg::Authenticate);
            form=form.push(bold(if self.register{self.tr("Регистрация","Register")}else{self.tr("Вход в профиль","Sign in")},22))
            .push(text_input(self.tr("Логин","Username"),&self.username).on_input(Msg::User).padding(12))
            .push(text_input(self.tr("Пароль","Password"),&self.password).on_input(Msg::Password).secure(true).padding(12).on_submit_maybe(submit.clone()))
            .push(note(self.tr("Логин от 3 символов, пароль от 6.","At least 3 characters for username and 6 for password.")))
            .push(row![action(if self.register{self.tr("Создать аккаунт","Create account")}else{self.tr("Войти","Sign in")},submit,true),action(if self.register{self.tr("Ко входу","Back to sign in")}else{self.tr("Регистрация","Register")},(!self.busy).then_some(Msg::Register),false)].spacing(10))
            .push(note(self.tr("Гостевая история остаётся на устройстве. После входа вы сможете добавить её в профиль.","Guest history stays on this device. After signing in you can merge it into your profile.")));
        }
        if !user.is_null() {
            form = form
                .push(bold(string(&user["username"]), 24))
                .push(note(format!(
                    "{}  {}",
                    self.tr("Ожидают синхронизации", "Pending changes"),
                    number(&self.profile["pending"])
                )))
                .push(
                    row![
                        action(
                            self.tr("Синхронизировать", "Sync"),
                            (!self.busy).then_some(Msg::SyncAccount),
                            true
                        ),
                        action(
                            self.tr("Выйти", "Sign out"),
                            (!self.busy).then_some(Msg::Logout),
                            false
                        )
                    ]
                    .spacing(8),
                );
            if self.profile["merge_available"] == true {
                form = form
                    .push(note(self.tr(
                        "Добавить историю и избранное гостя в профиль?",
                        "Merge guest history and favorites?",
                    )))
                    .push(
                        row![
                            action(self.tr("Объединить", "Merge"), Msg::Merge(true), true),
                            action(
                                self.tr("Оставить отдельно", "Keep separate"),
                                Msg::Merge(false),
                                false
                            )
                        ]
                        .spacing(8),
                    )
            }
            for (i, c) in list(&self.profile["conflicts"]).iter().enumerate() {
                let id = string(&c["title_id"]);
                form = form
                    .push(note(format!(
                        "{} · {}",
                        self.name(&self.record(id)["summary"]),
                        string(&c["field"])
                    )))
                    .push(
                        column![
                            action(
                                format!(
                                    "{} · {}",
                                    self.tr("Устройство", "Device"),
                                    short(&c["local"].to_string(), 68)
                                ),
                                (!self.busy).then_some(Msg::Resolve(i, true)),
                                false
                            ),
                            action(
                                format!(
                                    "{} · {}",
                                    self.tr("Сервер", "Server"),
                                    short(&c["remote"].to_string(), 68)
                                ),
                                (!self.busy).then_some(Msg::Resolve(i, false)),
                                false
                            )
                        ]
                        .spacing(6),
                    )
            }
        }
        if self.busy {
            form = form.push(note(self.tr("Подождите…", "Please wait…")))
        }
        form.push(self.data_note()).into()
    }
    fn data_note(&self) -> Ui<'_> {
        column![bold(self.tr("Ваши данные","Your data"),18),note(self.tr("При входе логин и пароль отправляются выбранному серверу. История, статусы и закладки профиля синхронизируются с ним. Сеанс хранится в системной связке ключей. Изображения и видео загружаются с серверов контента. Очистка кэша сохраняет историю.","Sign-in sends your username and password to the selected server. Watch history, statuses and bookmarks sync with it. Session credentials use the system keychain. Content servers supply artwork and video. Clearing cache keeps your history."))].spacing(8).into()
    }
    fn settings(&self) -> Ui<'_> {
        let cache = self.cache.stats();
        let torrents = self.torrent.cache_stats();
        column![
            row![
                bold(self.tr("Язык интерфейса", "Interface language"), 18),
                space().width(Fill),
                action(self.tr("English", "Русский"), Msg::Language, false)
            ]
            .align_y(Center),
            bold(self.tr("Локальный каталог", "Local catalog"), 18),
            note(&self.server),
            self.sync_note(),
            note(format!(
                "{}   ·   {:.1} MB",
                self.status
                    .revision
                    .map(|v| format!("v{v}"))
                    .unwrap_or_default(),
                self.status.size_bytes as f64 / 1048576.
            )),
            row![
                action(
                    self.tr("Обновить", "Refresh"),
                    (!self.syncing).then_some(Msg::Sync("refresh")),
                    false
                ),
                action(
                    self.tr("Загрузить заново", "Download again"),
                    (!self.syncing).then_some(Msg::Sync("restore")),
                    false
                )
            ]
            .spacing(8),
            bold(self.tr("Кэш", "Cache"), 18),
            row![
                note(format!(
                    "{}   ·   {:.1} MB",
                    self.tr("Изображения", "Images"),
                    cache.size_bytes as f64 / 1048576.
                ))
                .width(Fill),
                action(
                    self.tr("Очистить", "Clear"),
                    (!self.clearing && cache.file_count > 0).then_some(Msg::Cache(false)),
                    false
                )
            ]
            .align_y(Center),
            row![
                note(format!(
                    "{}   ·   {:.1} MB",
                    self.tr("Торренты", "Torrents"),
                    torrents.size_bytes as f64 / 1048576.
                ))
                .width(Fill),
                action(
                    self.tr("Очистить", "Clear"),
                    (!self.clearing && torrents.file_count > 0).then_some(Msg::Cache(true)),
                    false
                )
            ]
            .align_y(Center),
            self.data_note(),
            note(concat!(
                "AnimeView   ·   ",
                env!("CARGO_PKG_VERSION"),
                "    /    Rust + Iced + libmpv"
            ))
        ]
        .spacing(16)
        .max_width(800)
        .into()
    }
    fn player(&self) -> Ui<'_> {
        use Control::*;
        let v = &self.video;
        let s = &v.state;
        let mut header = row![
            action(self.tr("‹  Назад", "‹  Back"), Msg::Back, false),
            bold(short(&v.name, 70), 16).width(Fill),
            action(
                if v.full {
                    self.tr("В окне", "Window")
                } else {
                    self.tr("На весь экран", "Full screen")
                },
                Msg::Video(Fullscreen),
                false
            )
        ]
        .spacing(18)
        .align_y(Center);
        if let Some(active) = v.episode {
            if let Some(track) = self.tracks.get(self.track) {
                let choices: Vec<_> = track
                    .episodes
                    .iter()
                    .enumerate()
                    .map(|(i, e)| Choice(i, format!("{} {}", self.tr("Серия", "Episode"), e.label)))
                    .collect();
                let selected = choices.get(active).cloned();
                header = header.push(
                    iced::widget::pick_list(choices, selected, |c| Msg::Video(Play(c.0)))
                        .text_size(14)
                        .padding(10),
                );
            }
        }
        let screen: Ui = if v.failed {
            column![
                bold(
                    self.tr("Не удалось загрузить видео", "Video unavailable"),
                    22
                ),
                note(self.tr(
                    "Проверьте источник и установку libmpv.",
                    "Check the source and libmpv installation."
                )),
                action(self.tr("Повторить", "Retry"), Msg::Video(Retry), true)
            ]
            .align_x(Center)
            .spacing(16)
            .into()
        } else if let Some(frame) = &v.frame {
            image(frame.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Contain)
                .into()
        } else {
            note(self.tr("Загрузка видео…", "Loading video…")).into()
        };
        let mut body = column![
            header,
            container(screen)
                .center(Fill)
                .style(|_| panel(Color::BLACK, 0.))
        ]
        .spacing(10);
        if !v.failed && s.buffering {
            body = body.push(note(self.tr("Буферизация…", "Buffering…")))
        }
        if v.ready() {
            body = body.push(
                row![
                    note(clock(s.position_sec)),
                    slider(0.0..=s.duration_sec, s.position_sec, |t| Msg::Video(Seek(
                        t
                    )))
                    .step(0.5),
                    note(clock(s.duration_sec))
                ]
                .spacing(12)
                .align_y(Center),
            );
            let mut bar = row![].spacing(8).align_y(Center);
            if v.episode.is_some_and(|i| i > 0) {
                bar = bar.push(action(
                    self.tr("Пред.", "Prev"),
                    Msg::Video(Step(-1)),
                    false,
                ))
            }
            bar = bar
                .push(action("−10", Msg::Video(Skip(-10.)), false))
                .push(action(
                    if s.paused || s.eof_reached {
                        self.tr("Играть", "Play")
                    } else {
                        self.tr("Пауза", "Pause")
                    },
                    Msg::Video(Pause),
                    true,
                ))
                .push(action("+10", Msg::Video(Skip(10.)), false));
            if v.episode.is_some_and(|i| self.episode(i + 1).is_some()) {
                bar = bar.push(action(self.tr("След.", "Next"), Msg::Video(Step(1)), false))
            }
            bar = bar
                .push(space().width(Fill))
                .push(note(self.tr("Звук", "Volume")))
                .push(
                    slider(0.0..=100., s.volume.clamp(0., 100.), |vol| {
                        Msg::Video(Volume(vol))
                    })
                    .width(100),
                );
            if v.streams.len() > 1 {
                bar = bar.push(action(
                    &v.streams[v.quality].0,
                    Msg::Video(Quality((v.quality + 1) % v.streams.len())),
                    false,
                ))
            }
            bar = bar.push(action(
                format!("{}×", s.speed),
                Msg::Video(Speed(if s.speed >= 2. { 0.75 } else { s.speed + 0.25 })),
                false,
            ));
            body = body.push(bar)
        }
        container(body).padding(14).width(Fill).height(Fill).into()
    }
}
