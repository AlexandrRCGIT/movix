use super::*;
use crate::focus::button as press;
use iced::widget::{column, stack};
use iced::{border, gradient::Linear, padding, Pixels};
use std::f32::consts::{FRAC_PI_2, PI};

const CONTROL: Color = color!(0x252529);
const SHEET: Color = color!(0x1b1b20);
const NEXT: &str = "M9 18l6-6-6-6";
const BACK: &str = "M15 18l-6-6 6-6";
const BOOKMARK: &str = "M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z";

// One-based indices. A gap represents at least two omitted pages.
fn page_numbers(current: usize, pages: usize) -> Vec<Option<usize>> {
    if pages <= 7 {
        return (1..=pages).map(Some).collect();
    }
    if current <= 4 {
        vec![
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            None,
            Some(pages),
        ]
    } else if current >= pages - 3 {
        vec![
            Some(1),
            None,
            Some(pages - 4),
            Some(pages - 3),
            Some(pages - 2),
            Some(pages - 1),
            Some(pages),
        ]
    } else {
        vec![
            Some(1),
            None,
            Some(current - 1),
            Some(current),
            Some(current + 1),
            None,
            Some(pages),
        ]
    }
}

fn info(t: &Value) -> String {
    std::iter::once(number(&t["year"]))
        .chain(
            list(&t["genres"])
                .iter()
                .take(2)
                .map(|g| string(g).to_owned()),
        )
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ")
}

// Reserve room for an ellipsis at the end of the second visible line.
fn synopsis(source: &str, width: f32) -> String {
    use iced::advanced::text::{Paragraph, Renderer, Text};
    let mut content = source.split_whitespace().collect::<Vec<_>>().join(" ");
    let paragraph = <iced::Renderer as Renderer>::Paragraph::with_text(Text {
        content: &content,
        bounds: iced::Size::new(width, 62.),
        size: Pixels(14.),
        line_height: Pixels(20.3).into(),
        font: FACE,
        align_x: Default::default(),
        align_y: iced::alignment::Vertical::Top,
        shaping: Default::default(),
        wrapping: Default::default(),
    });
    if paragraph.min_height() > 41. {
        if let Some(hit) = paragraph.hit_test(iced::Point::new(width - 20., 30.)) {
            if let Some(prefix) = content.get(..hit.cursor()) {
                content.truncate(prefix.trim_end().len());
                content.push('…');
            }
        }
    }
    content
}

fn surface(bg: Color, ink: Color, radius: f32, status: button::Status) -> button::Style {
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed if bg == ACCENT => color!(0xe1e9fa),
        button::Status::Hovered | button::Status::Pressed => color!(0x39393f),
        _ => bg,
    };
    button::Style {
        background: Some(fill.into()),
        text_color: ink,
        border: border::rounded(radius),
        ..Default::default()
    }
}

fn round_button<'a>(content: Ui<'a>, diameter: f32, bg: Color, msg: Msg) -> Ui<'a> {
    press(container(content).center(diameter))
        .padding(0)
        .on_press(msg)
        .style(move |_, s| surface(bg, FG, diameter / 2., s))
        .into()
}

fn facet_button<'a>(label: &str, count: String, on: bool, msg: Msg) -> Ui<'a> {
    let (bg, ink) = if on {
        (color!(0x1b3654), color!(0xacd7ff))
    } else {
        (color!(0xffffff, 0.043), color!(0xd5d5da))
    };
    let mut label = row![text(label.to_owned()).size(13)]
        .spacing(7)
        .align_y(Center);
    if !count.is_empty() {
        label = label.push(text(count).size(12).color(ink.scale_alpha(0.72)));
    }
    press(label)
        .padding([8, 14])
        .on_press(msg)
        .style(move |_, s| surface(bg, ink, 99., s))
        .into()
}

impl App {
    pub(super) fn poster<'a>(&self, t: &Value, w: f32) -> Ui<'a> {
        let h = (w / 0.705).round();
        let radius = if w < 100. { 9. } else { 15. };
        let url = string(&t["poster_url"]);
        if let Some(art) = self.artwork_view(&[url, string(&t["backdrop"])], w, h, radius) {
            art
        } else {
            container(glyph(
                "M3 4h18v16H3z M3 16l5-5 5 5 3-3 5 5 M16 9a1 1 0 1 1-2 0 1 1 0 1 1 2 0",
                color!(0x676773),
                26.,
            ))
            .center_x(w)
            .center_y(h)
            .style(move |_| panel(color!(0x25252b), radius))
            .into()
        }
    }

    pub(super) fn bookmark_icon(&self, id: &str, saved: bool) -> Ui<'static> {
        let size = if saved {
            self.motion.bookmark_size(id)
        } else {
            17.
        };
        let icon: Ui = if saved {
            let bytes = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#8fcaff" stroke="#8fcaff" stroke-width="2" d="{BOOKMARK}"/></svg>"##
            );
            svg(svg::Handle::from_memory(bytes.into_bytes()))
                .width(size)
                .height(size)
                .into()
        } else {
            glyph(BOOKMARK, FG, size)
        };
        container(icon).center(24).into()
    }

    fn save_title<'a>(&self, t: &Value, hero: bool) -> Ui<'a> {
        let saved = self.record(string(&t["id"]))["favorite"] == true;
        let bg = if hero {
            color!(0xffffff, 0.137)
        } else if saved {
            color!(0x0b203b, 0.95)
        } else {
            color!(0x101015, 0.6)
        };
        let icon = self.bookmark_icon(string(&t["id"]), saved);
        round_button(
            icon,
            if hero { 40. } else { 32. },
            bg,
            Msg::Bookmark(t.clone()),
        )
    }

    fn amount(&self, t: &Value) -> String {
        if t["format"] == "MOVIE" {
            self.tr("Фильм", "Film").into()
        } else if t["episodes_count"].as_u64().unwrap_or_default() > 0 {
            format!(
                "{} {}",
                number(&t["episodes_count"]),
                self.tr("сер.", "ep.")
            )
        } else {
            number(&t["season"])
        }
    }

    fn artwork_badges<'a>(&self, t: &Value, w: f32) -> Ui<'a> {
        let small = self.list_mode;
        let mut art = stack![self.poster(t, w)];
        let score = list(&t["ratings"]).iter().find_map(|r| {
            let score = &r["score"];
            score
                .as_f64()
                .or_else(|| string(score).parse().ok())
                .filter(|v| *v > 0. && *v <= 10.)
        });
        if let Some(score) = score {
            let badge = container(
                row![
                    text("★").size(14).color(color!(0xffcd56)),
                    bold(score.to_string(), if small { 12 } else { 14 }).color(FG)
                ]
                .spacing(4)
                .align_y(Center),
            )
            .padding(if small { [3, 5] } else { [5, 8] })
            .style(|_| panel(color!(0x101015, 0.9), 8.));
            art = art.push(container(badge).padding(if small { 4 } else { 9 }));
        }
        let amount = self.amount(t);
        if !small && !amount.is_empty() {
            let label = container(bold(amount, 11).color(FG))
                .padding([4, 7])
                .style(|_| panel(color!(0x101015, 0.68), 7.));
            art = art.push(container(label).align_bottom(Fill).padding(9));
        }
        art.into()
    }

    pub(super) fn tile<'a>(&self, t: &Value, w: f32) -> Ui<'a> {
        let list = self.list_mode;
        let caption_width = if list { w - 148. } else { w };
        let title = bold(short(self.name(t), (caption_width / 8.35) as usize), 15)
            .wrapping(text::Wrapping::None)
            .line_height(Pixels(22.));
        let metadata = |s: String| {
            note(short(&s, (caption_width / 6.3) as usize))
                .size(12)
                .wrapping(text::Wrapping::None)
                .line_height(Pixels(18.))
        };
        let mut caption = column![title, metadata(info(t))]
            .spacing(3)
            .width(caption_width)
            .clip(true);
        let art = self.artwork_badges(t, if list { 68. } else { w });
        let mut save = container(self.save_title(t, false))
            .padding(9)
            .align_right(Fill);
        let link: Ui = if list {
            let provider = if t["provider"] == "kodik" {
                "Kodik"
            } else if !t["kodik_id"].is_null() {
                "AniLibria + Kodik"
            } else {
                "AniLibria"
            };
            let amount = self.amount(t);
            let extra = [provider, string(&t["status"]), &amount]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            caption = caption.push(metadata(extra));
            save = save.center_y(Fill);
            row![art, caption]
                .spacing(16)
                .align_y(Center)
                .padding(8)
                .into()
        } else {
            column![art, caption].spacing(10).into()
        };
        let open = press(link)
            .padding(0)
            .width(w)
            .on_press(Msg::Open(t.clone(), false))
            .style(move |_, s| {
                let hover = s == button::Status::Hovered;
                let bg = if hover && list {
                    color!(0xffffff, 0.04)
                } else {
                    Color::TRANSPARENT
                };
                surface(
                    bg,
                    if hover { color!(0xbcdcff) } else { FG },
                    14.,
                    button::Status::Active,
                )
            });
        stack![open, save].width(w).into()
    }

    fn slides<'a>(&self, at: usize, len: usize) -> Ui<'a> {
        let arrow = |path: &str, i| {
            round_button(
                glyph(path, FG, 24.),
                40.,
                color!(0xffffff, 0.137),
                Msg::Slide(i),
            )
        };
        let mut dots = row![].spacing(3).align_y(Center);
        for i in 0..len {
            let (size, fill) = if i == at {
                (9, FG)
            } else {
                (7, color!(0xffffff, 0.33))
            };
            let dot = container(space())
                .width(size)
                .height(size)
                .style(move |_| panel(fill, 9.));
            dots = dots.push(
                press(container(dot).center_x(13).center_y(32))
                    .padding(0)
                    .on_press(Msg::Slide(i))
                    .style(|_, _| button::Style::default()),
            );
        }
        container(
            row![
                arrow(BACK, (at + len - 1) % len),
                dots,
                arrow(NEXT, (at + 1) % len)
            ]
            .spacing(11)
            .align_y(Center),
        )
        .padding(padding::right(28).bottom(30))
        .align_right(Fill)
        .align_bottom(Fill)
        .into()
    }

    fn feature(&self, width: f32) -> Option<Ui<'_>> {
        let featured = list(&self.meta["featured"]);
        if featured.is_empty() {
            return None;
        }
        let at = self.slide % featured.len();
        let (from, blend) = self.motion.slide_progress().unwrap_or((at, 1.));
        let previous = featured.get(from).unwrap_or(&featured[at]);
        let current = &featured[at];
        let t = if blend < 0.5 { previous } else { current };
        let alpha = (2. * blend - 1.).abs();
        let height = (self.width * 0.26).clamp(280., 385.);
        let pad = (self.width * 0.03).clamp(28., 52.);
        let size = (self.width * 0.033).clamp(30., 58.);
        let line = size * 1.04;
        let max_lines = ((height - 2. * pad - 142.) / line).floor().clamp(2., 3.);
        let copy_width = (width * 0.60).min(680.) - 2. * pad;
        let label = format!(
            "{}  ·  {}",
            self.tr("Недавно обновлено", "Recently updated"),
            info(t)
        );
        let synopsis = synopsis(string(&t["synopsis"]), copy_width.min(480.));
        let details = press(
            row![
                bold(self.tr("Подробнее", "Details"), 14),
                glyph(NEXT, BG, 16.)
            ]
            .spacing(7)
            .align_y(Center)
            .height(40),
        )
        .padding([0, 20])
        .on_press(Msg::Open(t.clone(), false))
        .style(|_, s| surface(ACCENT, BG, 99., s));
        let copy = column![
            bold(label, 13)
                .color(color!(0xe4e6ed).scale_alpha(alpha))
                .line_height(Pixels(20.)),
            container(
                bold(self.name(t), size.round() as u32)
                    .color(FG.scale_alpha(alpha))
                    .line_height(Pixels(line))
            )
            .max_height(line * max_lines)
            .clip(true),
            container(
                text(synopsis)
                    .size(14)
                    .color(color!(0xdddfe3).scale_alpha(alpha))
                    .line_height(Pixels(20.3))
            )
            .max_width(480)
            .max_height(41)
            .clip(true),
            container(row![details, self.save_title(t, true)].spacing(8)).padding(padding::top(10))
        ]
        .spacing(10)
        .width(copy_width);

        let bottom = Linear::new(PI)
            .add_stop(0.35, color!(0x05060a, 0.))
            .add_stop(1., color!(0x05060a, 0.855));
        let left = Linear::new(FRAC_PI_2)
            .add_stop(0.08, color!(0x141820))
            .add_stop(0.22, color!(0x141820, 0.969))
            .add_stop(0.49, color!(0x141820, 0.502))
            .add_stop(0.84, color!(0x141820, 0.));
        let mut hero = stack![container(space())
            .width(Fill)
            .height(height)
            .style(|_| panel(color!(0x161b22), 24.))];
        let art = |title: &Value, opacity: f32| {
            self.artwork_layer(
                &[string(&title["backdrop"]), string(&title["poster_url"])],
                0.78 * width,
                height,
                24.,
                opacity,
            )
            .map(|layer| container(layer).align_right(Fill))
        };
        let next = art(current, blend);
        if blend < 1. {
            // If the next image is missing, fade into the header background.
            let strength = if next.is_some() { 1. } else { 1. - blend };
            if let Some(old) = art(previous, strength) {
                hero = hero.push(old);
            }
        }
        if let Some(new) = next {
            hero = hero.push(new);
        }
        for shade in [bottom, left] {
            hero = hero.push(container(space()).width(Fill).height(Fill).style(move |_| {
                container::Style::default()
                    .background(shade)
                    .border(border::rounded(24))
            }));
        }
        hero = hero.push(container(copy).padding(pad).align_bottom(Fill));
        if featured.len() > 1 {
            hero = hero.push(self.slides(at, featured.len()));
        }
        Some(hero.into())
    }

    fn sort_menu<'a>(&self) -> Ui<'a> {
        let options: Vec<_> = [
            self.tr("По обновлению", "Latest"),
            self.tr("Сначала новые", "Newest"),
            self.tr("Сначала старые", "Oldest"),
            self.tr("По названию", "Title"),
            self.tr("Больше серий", "Most episodes"),
            self.tr("По моим вкусам", "For you"),
            self.tr("Рейтинг ↓", "Highest rated"),
            self.tr("Рейтинг ↑", "Lowest rated"),
        ]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| {
            *i != 5 || self.filters.choices[5] == 5 || !list(&self.profile["records"]).is_empty()
        })
        .map(|(i, s)| Choice(i, s.to_owned()))
        .collect();
        let selected = options
            .iter()
            .find(|c| c.0 == self.filters.choices[5])
            .cloned();
        self.select(Menu::Sort, options, selected, |v| Msg::Filter(5, v.0))
    }

    fn discover_head<'a>(&self, total: u64, active: usize) -> Ui<'a> {
        let heading = if self.queries[0].is_empty() {
            self.tr("Каталог", "Catalog")
        } else {
            self.tr("Поиск", "Search")
        };
        let count = if self.loading && self.meta.is_null() {
            "…".into()
        } else {
            total.to_string()
        };
        let mut label = self.tr("Фильтры", "Filters").to_owned();
        if active > 0 {
            label.push_str(&format!("  {active}"));
        }
        let ink = if self.expanded { BLUE } else { FG };
        let sliders =
            "M3 5h4m4 0h10M3 12h10m4 0h4M3 19h2m4 0h12M7 3h4v4H7zM13 10h4v4h-4zM5 17h4v4H5z";
        let filter = press(
            row![glyph(sliders, ink, 15.), text(label).size(13)]
                .spacing(7)
                .align_y(Center)
                .height(35),
        )
        .padding([0, 13])
        .on_press(Msg::Filters)
        .style(move |_, s| surface(CONTROL, ink, 12., s));
        let layout = |path: &str, list: bool| {
            let on = self.list_mode == list;
            press(
                container(glyph(path, if on { FG } else { MUTED }, 16.))
                    .center_x(37)
                    .center_y(29),
            )
            .padding(0)
            .on_press_maybe((!on).then_some(Msg::Layout))
            .style(|_, s| surface(Color::TRANSPARENT, FG, 9., s))
        };
        let t = self.motion.layout.value(self.list_mode);
        let edge = t.clamp(0., 1.);
        let indicator = container(
            container(space())
                .width(37. - 30. * (t - edge).abs())
                .height(29)
                .style(|_| panel(Color::WHITE.scale_alpha(0.137), 9.)),
        )
        .padding(padding::left(37. * edge + 30. * (t - edge).max(0.)))
        .width(74);
        let layouts = container(stack![
            indicator,
            row![
                layout(
                    "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
                    false
                ),
                layout("M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01", true)
            ]
        ])
        .padding(3)
        .style(|_| panel(CONTROL, 12.));
        row![
            bold(heading, 30).line_height(Pixels(36.)),
            container(note(count).size(16)).padding(padding::top(10)),
            space().width(Fill),
            filter,
            self.sort_menu(),
            layouts
        ]
        .spacing(10)
        .align_y(Center)
        .into()
    }

    fn labels(&self, index: usize) -> &'static str {
        match index {
            0 => self.tr("Все|Выходят|Завершены", "All|Airing|Completed"),
            1 => self.tr(
                "Уникальные тайтлы|AniLibria|Kodik|В обоих источниках",
                "Unique titles|AniLibria|Kodik|On both services",
            ),
            2 => self.tr(
                "Любой год|С 2020|2010–2019|До 2010",
                "All years|From 2020|2010–2019|Before 2010",
            ),
            3 => self.tr(
                "Любая длина|Фильмы|2–13 серий|14–26 серий|27+ серий",
                "Any length|Films|2–13 episodes|14–26 episodes|27+ episodes",
            ),
            _ => self.tr(
                "Любой рейтинг|★ 6+|★ 7+|★ 8+|★ 9+",
                "Any rating|★ 6+|★ 7+|★ 8+|★ 9+",
            ),
        }
    }

    fn facets<'a>(&self, i: usize) -> Row<'a, Msg> {
        let key = ["status", "source", "era", "length", "rating"][i];
        let counts = &self.meta["counts"][key];
        let mut choices = Row::new().spacing(7).align_y(Center);
        for (j, label) in self.labels(i).split('|').enumerate() {
            choices = choices.push(facet_button(
                label,
                number(&counts[j]),
                self.filters.choices[i] == j,
                Msg::Filter(i, j),
            ));
        }
        choices
    }

    fn quick_filters<'a>(&self, active: usize) -> Ui<'a> {
        let mut choices = self.facets(0);
        if !self.expanded {
            if active == 0 {
                for g in list(&self.meta["genres"]).iter().take(4) {
                    let name = string(&g[0]);
                    choices = choices.push(facet_button(
                        name,
                        number(&g[1]),
                        false,
                        Msg::Genre(name.into()),
                    ));
                }
            }
            for i in 1..=4 {
                let j = self.filters.choices[i];
                if j != 0 {
                    if let Some(label) = self.labels(i).split('|').nth(j) {
                        choices =
                            choices.push(facet_button(label, "×".into(), true, Msg::Filter(i, 0)));
                    }
                }
            }
            for g in &self.filters.genres {
                choices = choices.push(facet_button(g, "×".into(), true, Msg::Genre(g.clone())));
            }
        }
        if active > 0 {
            choices = choices.push(
                press(text(self.tr("Сбросить", "Reset")).size(13))
                    .padding([8, 14])
                    .style(|_, s| surface(Color::TRANSPARENT, BLUE, 99., s))
                    .on_press(Msg::Reset),
            );
        }
        choices.wrap().into()
    }

    fn filter_view(&self, total: u64) -> Ui<'_> {
        let mut genres = Row::new().spacing(7);
        let normalize = |s: &str| s.to_lowercase().replace('ё', "е");
        let needle = normalize(self.genre_search.trim());
        let mut any = false;
        for g in list(&self.meta["genres"]) {
            let name = string(&g[0]);
            if normalize(name).contains(&needle) {
                any = true;
                let selected = self.filters.genres.iter().any(|v| v == name);
                genres = genres.push(facet_button(
                    name,
                    number(&g[1]),
                    selected,
                    Msg::Genre(name.into()),
                ));
            }
        }
        let matches: Ui = if any {
            container(
                scrollable(container(genres.wrap()).padding(padding::right(14))).id("genre-list"),
            )
            // Reserve room for the header, facets, action and outer margins.
            .max_height((self.height - 66. - 394. - 32.).clamp(110., 260.))
            .into()
        } else {
            note(self.tr("Жанры не найдены", "No genres found")).into()
        };
        let show = press(bold(
            format!("{}  ·  {total}", self.tr("Показать", "Show")),
            14,
        ))
        .padding([11, 20])
        .on_press(Msg::Filters)
        .style(|_, s| surface(ACCENT, BG, 99., s));
        let source_note = self.tr(
            "Если тайтл есть на обеих площадках, он входит в оба счётчика. В каталоге он учитывается один раз.",
            "Each title counts once in the total. Shared titles count toward both services.",
        );
        let genre_heading = row![
            bold(self.tr("Жанры", "Genres"), 16),
            note(self.tr("Совпадение по всем выбранным", "Match all selected")).size(13)
        ]
        .spacing(10)
        .align_y(Center);
        let search = text_input(self.tr("Найти жанр", "Search genres"), &self.genre_search)
            .on_input(Msg::GenreSearch)
            .size(14)
            .width(340)
            .padding([9, 14])
            .style(|theme, s| text_input::Style {
                background: PANEL.into(),
                border: border::rounded(12),
                ..text_input::default(theme, s)
            });
        let sheet = column![
            self.facets(1).wrap(),
            note(source_note).size(13),
            self.facets(4).wrap(),
            self.facets(2).wrap(),
            self.facets(3).wrap(),
            container(genre_heading).padding(padding::top(10)),
            search,
            matches,
            container(show).padding(padding::top(6))
        ]
        .spacing(10);
        container(sheet)
            .id("filter-panel")
            .width(Fill)
            .padding(20)
            .style(|_| panel(SHEET, 20.))
            .into()
    }

    fn pagination(&self, total: usize) -> Ui<'static> {
        let pages = total.div_ceil(PAGE_SIZE).max(1);
        let current = self.offset / PAGE_SIZE + 1;
        let go = |page: usize| {
            (!self.loading && (1..=pages).contains(&page) && page != current)
                .then(|| Msg::Offset((page - 1) * PAGE_SIZE))
        };
        let arrow = |path: &str, label: &str, page: usize| -> Ui<'static> {
            let msg = go(page);
            let ink = if msg.is_some() { FG } else { color!(0x777780) };
            let link = press(container(glyph(path, ink, 23.)).center(44))
                .padding(0)
                .on_press_maybe(msg)
                .style(move |_, s| {
                    surface(
                        if s == button::Status::Disabled {
                            SIDE
                        } else {
                            PANEL
                        },
                        ink,
                        22.,
                        s,
                    )
                });
            iced::widget::tooltip(
                link,
                text(label.to_owned()).size(13),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6)
            .padding(8)
            .style(|_| panel(PANEL, 8.))
            .into()
        };
        let mut nav = row![arrow(
            "M20 12H4 M11 5l-7 7 7 7",
            self.tr("Предыдущая страница", "Previous page"),
            current - 1
        )]
        .spacing(6)
        .align_y(Center);
        for page in page_numbers(current, pages) {
            if let Some(number) = page {
                let selected = number == current;
                nav = nav.push(
                    press(container(text(number.to_string()).size(15)).center(42))
                        .padding(0)
                        .on_press_maybe(go(number))
                        .style(move |_, s| {
                            if selected {
                                surface(ACCENT, BG, 21., s)
                            } else {
                                surface(
                                    Color::TRANSPARENT,
                                    if s == button::Status::Disabled {
                                        MUTED
                                    } else {
                                        FG
                                    },
                                    21.,
                                    s,
                                )
                            }
                        }),
                );
            } else {
                nav = nav.push(container(note("…")).center_x(42));
            }
        }
        nav = nav.push(arrow(
            "M4 12H20 M13 5l7 7-7 7",
            self.tr("Следующая страница", "Next page"),
            current + 1,
        ));
        let end = (self.offset + self.titles.len()).min(total);
        let summary = format!(
            "{}–{} {} {total}",
            (self.offset + 1).min(end),
            end,
            self.tr("из", "of")
        );
        container(
            column![nav, note(summary).size(13)]
                .spacing(12)
                .align_x(Center),
        )
        .center_x(Fill)
        .into()
    }

    pub(super) fn catalog(&self) -> Ui<'_> {
        let width = (self.width * 0.94).min(1550.);
        let active = self.filters.choices[..5]
            .iter()
            .filter(|v| **v != 0)
            .count()
            + self.filters.genres.len();
        let total = self.meta["total"].as_u64().unwrap_or_default();
        let mut body = column![space().height(8)].width(Fill).max_width(1550);
        let reveal = self.motion.filters.value();
        if self.offset == 0 && self.queries[0].is_empty() && active == 0 && reveal < 1. {
            let mut promo = column![].width(Fill);
            if let Some(hero) = self.feature(width) {
                promo = promo.push(hero);
            }
            if let Some(r) = self
                .records(true)
                .into_iter()
                .find(|r| !r["progress"].is_null() && r["progress"]["watched"] != true)
            {
                promo = promo
                    .push(space().height(16))
                    .push(self.personal(r, true, true));
            }
            body = body.push(
                container(motion::fold(promo, 1. - reveal, !self.expanded)).id("catalog-promo"),
            );
        }
        body = body
            .push(space().height(28))
            .push(self.discover_head(total, active))
            .push(space().height(14))
            .push(self.quick_filters(active));
        if self.filters.choices[5] == 5 {
            body = body.push(space().height(12)).push(note(self.tr(
                "Сначала похожие по жанрам на избранное и историю просмотра",
                "Based on genres in your favorites and watch history",
            )));
        }
        if self.motion.filters.visible() {
            body = body.push(motion::fold(
                column![space().height(14), self.filter_view(total)],
                reveal,
                self.expanded,
            ));
        }
        if self.syncing || self.status.error.is_some() || self.status.revision.is_none() {
            body = body.push(space().height(22)).push(self.sync_note());
        }
        if !self.loading && self.status.revision.is_some() && self.titles.is_empty() {
            let mut empty = column![note(if active > 0 || !self.queries[0].is_empty() {
                self.tr("По этим условиям ничего нет", "No matches")
            } else {
                self.tr("В каталоге пока нет тайтлов.", "The catalog is empty.")
            })]
            .spacing(12)
            .align_x(Center);
            if !self.queries[0].is_empty() {
                empty = empty.push(action(
                    self.tr("Сбросить поиск", "Clear search"),
                    Msg::Search(String::new()),
                    false,
                ));
            }
            body = body.push(container(empty).center_x(Fill).padding(52));
        }
        let (cols, gap, vertical) = if self.list_mode {
            (2, 24., 6)
        } else {
            (((width + 18.) / 184.).floor().max(1.) as usize, 18., 26)
        };
        let w = ((width + gap) / cols as f32 - gap).floor();
        let mut grid = Column::new().spacing(vertical);
        if self.loading && self.titles.is_empty() {
            let block = |width: f32, height: f32, radius: f32| {
                motion::loading::shimmer(width, height, radius, false)
            };
            for _ in 0..if self.list_mode { 3 } else { 1 } {
                let mut line = Row::new().spacing(gap);
                for _ in 0..cols {
                    let caption =
                        column![block(w * 0.58, 14., 4.), block(w * 0.38, 11., 4.)].spacing(10);
                    let placeholder: Ui = if self.list_mode {
                        row![block(68., 96., 9.), caption]
                            .spacing(16)
                            .align_y(Center)
                            .padding(8)
                            .width(w)
                            .into()
                    } else {
                        column![block(w, (w / 0.705).round(), 15.), caption]
                            .spacing(14)
                            .into()
                    };
                    line = line.push(placeholder);
                }
                grid = grid.push(line);
            }
        }
        for group in self.titles.chunks(cols) {
            let mut line = Row::new().spacing(gap);
            for t in group {
                line = line.push(self.tile(t, w));
            }
            grid = grid.push(line);
        }
        body = body.push(space().height(22)).push(grid);
        if total > PAGE_SIZE as u64 || self.offset > 0 {
            body = body
                .push(space().height(32))
                .push(self.pagination(total as usize));
        }
        container(body)
            .center_x(Fill)
            .padding(padding::bottom(64))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_keeps_endpoints_neighbors_and_a_stable_width() {
        for pages in 1..=392 {
            for current in 1..=pages {
                let items = page_numbers(current, pages);
                assert_eq!(items.len(), pages.min(7));
                assert_eq!(items[0], Some(1));
                assert_eq!(items.last(), Some(&Some(pages)));
                for number in current.saturating_sub(1).max(1)..=(current + 1).min(pages) {
                    assert!(items.contains(&Some(number)));
                }
                let numbers: Vec<_> = items.into_iter().flatten().collect();
                assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
            }
        }
    }
}
