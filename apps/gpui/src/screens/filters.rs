use super::*;

#[derive(Clone, Default, PartialEq)]
pub(super) struct Filters {
    pub status: usize,
    pub source: usize,
    pub era: usize,
    pub length: usize,
    pub rating: usize,
    pub genres: Vec<String>,
}

type Field = fn(&mut Filters) -> &mut usize;
const FACETS: [(&str, &[&str], Field); 5] = [
    (
        "Статус",
        &["Все", "Выходят", "Завершены"],
        |f| &mut f.status,
    ),
    (
        "Источник",
        &["Все", "AniLibria", "Kodik", "Оба"],
        |f| &mut f.source,
    ),
    (
        "Год",
        &["Любой", "С 2020", "2010–2019", "До 2010"],
        |f| &mut f.era,
    ),
    (
        "Длина",
        &["Любая", "Фильмы", "2–13 серий", "14–26 серий", "27+ серий"],
        |f| &mut f.length,
    ),
    (
        "Рейтинг",
        &["Любой", "6+", "7+", "8+", "9+"],
        |f| &mut f.rating,
    ),
];
enum Selected {
    Field(Field),
    Genre(String),
}
impl Selected {
    fn remove(&self, filters: &mut Filters) {
        match self {
            Self::Field(field) => *field(filters) = 0,
            Self::Genre(name) => filters.genres.retain(|g| g != name),
        }
    }
}
impl Filters {
    fn selected(&self, include_status: bool) -> Vec<(String, Selected)> {
        let mut values = self.clone();
        let mut items = Vec::new();
        for (name, labels, field) in FACETS.into_iter().skip(usize::from(!include_status)) {
            let index = *field(&mut values);
            if index > 0 {
                items.push((
                    format!("{name} · {}", labels[index]),
                    Selected::Field(field),
                ));
            }
        }
        items.extend(
            self.genres
                .iter()
                .map(|g| (g.clone(), Selected::Genre(g.clone()))),
        );
        items
    }
    pub(super) fn selected_chips(&self, draft: bool, cx: &Context<AnimeView>) -> Vec<AnyElement> {
        self.selected(draft)
            .into_iter()
            .enumerate()
            .map(|(i, (label, item))| {
                chip(
                    format!("selected-{draft}-{i}"),
                    label,
                    "✕".into(),
                    true,
                    cx,
                    move |a, _, cx| {
                        if draft {
                            if let Some(d) = a.screens.draft.as_mut() {
                                item.remove(&mut d.filters);
                                cx.notify()
                            }
                        } else {
                            item.remove(&mut a.screens.browse.filters);
                            a.screens.browse.offset = 0;
                            a.screens.fetch(cx)
                        }
                    },
                )
            })
            .collect()
    }

    pub(super) fn count(&self) -> usize {
        [self.status, self.source, self.era, self.length, self.rating]
            .into_iter()
            .filter(|v| *v != 0)
            .count()
            + self.genres.len()
    }
    pub(super) fn toggle(&mut self, genre: &str) {
        if self.genres.iter().any(|g| g == genre) {
            self.genres.retain(|g| g != genre);
        } else {
            self.genres.push(genre.into());
        }
    }
}
pub(super) struct Draft {
    filters: Filters,
    query: String,
    focus: FocusHandle,
    scroll: gpui::ScrollHandle,
}

impl Screens {
    pub(super) fn edit_filters(&mut self, w: &mut Window, cx: &mut Context<AnimeView>) {
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.draft = Some(Draft {
            filters: self.browse.filters.clone(),
            query: String::new(),
            focus,
            scroll: gpui::ScrollHandle::new(),
        });
        cx.notify();
    }
    fn close_filters(&mut self, apply: bool, w: &mut Window, cx: &mut Context<AnimeView>) {
        let Some(draft) = self.draft.take() else {
            return;
        };
        w.blur(cx);
        if apply && self.browse.filters != draft.filters {
            self.browse.filters = draft.filters;
            self.browse.offset = 0;
            self.catalog_scroll.set_offset(Default::default());
            self.fetch(cx);
        }
        cx.notify();
    }
    pub fn filter_layer(&self, cx: &Context<AnimeView>) -> Option<impl IntoElement> {
        let draft = self.draft.as_ref()?;
        let filters = &draft.filters;
        let mut fields = div().flex().flex_col().gap(px(10.)).flex_shrink_0();
        let mut values = filters.clone();
        for (name, labels, field) in FACETS {
            let selected = *field(&mut values);
            fields = fields.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(100.))
                            .text_size(px(BODY))
                            .text_color(rgb(MUTED))
                            .child(name),
                    )
                    .children(labels.iter().enumerate().map(|(i, l)| {
                        chip(
                            format!("draft-{name}-{i}"),
                            l.to_string(),
                            String::new(),
                            selected == i,
                            cx,
                            move |a, _, cx| {
                                let Some(d) = a.screens.draft.as_mut() else {
                                    return;
                                };
                                *field(&mut d.filters) = i;
                                cx.notify()
                            },
                        )
                    })),
            );
        }
        let query = draft.query.trim().to_lowercase();
        let mut genres = div().flex_shrink_0().flex().flex_wrap().gap_2().pb_2();
        let mut seen = HashSet::new();
        for name in self.browse.filters.genres.iter().map(String::as_str).chain(
            list(&self.browse.page_data.facets["genres"])
                .iter()
                .filter_map(|g| g[0].as_str()),
        ) {
            if name.is_empty() || !name.to_lowercase().contains(&query) || !seen.insert(name) {
                continue;
            }
            let genre = name.to_owned();
            let selected = filters.genres.contains(&genre);
            genres = genres.child(chip(
                format!("draft-genre-{genre}"),
                genre.clone(),
                String::new(),
                selected,
                cx,
                move |a, _, cx| {
                    if let Some(d) = a.screens.draft.as_mut() {
                        d.filters.toggle(&genre);
                        cx.notify()
                    }
                },
            ));
        }
        if seen.is_empty() {
            genres = genres.child(note(
                if self.browse.syncing && list(&self.browse.page_data.facets["genres"]).is_empty() {
                    "Загрузка жанров…"
                } else {
                    "Жанры не найдены"
                },
            ))
        }
        let count = filters.count();
        let panel = div()
            .occlude()
            .flex()
            .flex_col()
            .w(px(742.))
            .h(gpui::relative(0.9))
            .max_h(px(742.))
            .rounded(px(22.))
            .border_1()
            .border_color(rgb(0x323237))
            .shadow_lg()
            .bg(rgb(0x1e1e23))
            .p_6()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(header("Фильтры"))
                    .child(
                        div()
                            .id("close-filters")
                            .cursor_pointer()
                            .rounded_full()
                            .p_2()
                            .hover(|s| s.bg(rgb(ACTIVE)))
                            .child(crate::nav_icon("M6 6l12 12M6 18L18 6", 18., FG))
                            .on_click(
                                cx.listener(|a, _, w, cx| a.screens.close_filters(false, w, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("selected-filters")
                    .h(px(72.))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(filters.selected_chips(true, cx))
                            .children((count == 0).then(|| note("Фильтры не выбраны").pt_1())),
                    ),
            )
            .child(fields)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Жанры"))
                    .child(note("Совпадение по всем выбранным"))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("genre-search")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .w(px(230.))
                            .h(px(34.))
                            .rounded(px(10.))
                            .bg(rgb(PANEL))
                            .child(icon(Icon::Search, 15., MUTED))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(LABEL))
                                    .text_color(rgb(if draft.query.is_empty() {
                                        MUTED
                                    } else {
                                        FG
                                    }))
                                    .child(if draft.query.is_empty() {
                                        "Найти жанр".to_string()
                                    } else {
                                        draft.query.clone()
                                    }),
                            )
                            .on_click(cx.listener(|a, _, w, cx| {
                                if let Some(d) = &a.screens.draft {
                                    d.focus.focus(w, cx)
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .id("filter-genres")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&draft.scroll)
                    .child(genres),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(pill_button(
                        "clear-draft",
                        "Сбросить",
                        false,
                        count > 0 || !query.is_empty(),
                        cx,
                        |a, _, cx| {
                            if let Some(d) = a.screens.draft.as_mut() {
                                d.filters = Filters::default();
                                d.query.clear();
                                d.scroll.set_offset(Default::default());
                                cx.notify()
                            }
                        },
                    ))
                    .child(div().flex_1())
                    .child(pill_button(
                        "cancel-draft",
                        "Отмена",
                        false,
                        true,
                        cx,
                        |a, w, cx| a.screens.close_filters(false, w, cx),
                    ))
                    .child(pill_button(
                        "apply-draft",
                        if count > 0 {
                            format!("Применить  ·  {count}")
                        } else {
                            "Применить".into()
                        },
                        true,
                        true,
                        cx,
                        |a, w, cx| a.screens.close_filters(true, w, cx),
                    )),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&draft.focus)
                .child(
                    div()
                        .id("filter-shade")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .bg(rgba(0x000000a6))
                        .on_click(cx.listener(|a, _, w, cx| a.screens.close_filters(false, w, cx))),
                )
                .child(panel)
                .on_key_down(cx.listener(|a, e: &KeyDownEvent, w, cx| {
                    let Some(d) = a.screens.draft.as_mut() else {
                        return;
                    };
                    match e.keystroke.key.as_str() {
                        "escape" => return a.screens.close_filters(false, w, cx),
                        "enter" => return a.screens.close_filters(true, w, cx),
                        "backspace" => {
                            d.query.pop();
                        }
                        _ => {
                            if let Some(ch) =
                                e.keystroke.key_char.as_ref().filter(|c| {
                                    !c.chars().any(char::is_control) && d.query.len() < 128
                                })
                            {
                                d.query.push_str(ch)
                            } else {
                                return;
                            }
                        }
                    }
                    d.scroll.set_offset(Default::default());
                    cx.notify();
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remove_selected_individually() {
        let mut f = Filters {
            status: 1,
            source: 2,
            rating: 3,
            genres: vec!["Драма".into()],
            ..Default::default()
        };
        assert_eq!(f.selected(false).len(), 3);
        let items = f.selected(true);
        assert_eq!(items.len(), 4);
        for (i, (_, item)) in items.into_iter().enumerate() {
            item.remove(&mut f);
            assert_eq!(f.count(), 3 - i);
        }
    }
    #[test]
    fn changes_stay_in_draft_until_applied() {
        let mut current = Filters::default();
        current.toggle("Комедия");
        let mut draft = current.clone();
        draft.rating = 3;
        draft.toggle("Драма");
        assert_eq!(draft.count(), 3);
        draft.toggle("Комедия");
        assert_eq!(draft.count(), 2);
        assert_eq!(current.genres, ["Комедия"]);
        assert_eq!(current.count(), 1);
    }
}
