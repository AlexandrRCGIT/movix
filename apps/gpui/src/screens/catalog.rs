use super::*;
impl Screens {
    pub(super) fn catalog_view(&self, viewport: f32, width: f32, cx: &Context<AnimeView>) -> Div {
        let featured = self.browse.page_data.featured.as_slice();
        let active = self.browse.filters.count();
        let mut body = div().flex().flex_col().gap(px(GROUP_GAP)).pt_2();
        if self.browse.offset == 0 && self.browse.query.trim().is_empty() && active == 0 {
            if let Some(t) = featured.get(self.browse.feature) {
                body = body.child(self.hero(t, width, viewport, cx));
            }
        }
        let total = self.browse.page_data.facets["total"].as_u64().unwrap_or(0) as usize;
        let sorts = [
            "По обновлению",
            "Сначала новые",
            "Сначала старые",
            "По названию",
            "Больше серий",
            "По моим вкусам",
            "Рейтинг ↓",
            "Рейтинг ↑",
        ];
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(GROUP_GAP))
                .pt_4()
                .child(
                    div()
                        .text_size(px(PAGE_TITLE))
                        .font_weight(FontWeight::BOLD)
                        .child(if self.browse.query.trim().is_empty() {
                            "Каталог"
                        } else {
                            "Поиск"
                        }),
                )
                .child(
                    div()
                        .text_size(px(SUBTITLE))
                        .text_color(rgb(MUTED))
                        .pt_2()
                        .child(
                            if self.browse.loading && self.browse.page_data.facets.is_null() {
                                "…".into()
                            } else {
                                total.to_string()
                            },
                        ),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("filters")
                        .h(px(CONTROL_HEIGHT))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .rounded(px(CONTROL_RADIUS))
                        .bg(rgb(if active > 0 { SELECTED } else { TOOLBAR }))
                        .text_size(px(LABEL))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(ACTIVE)))
                        .child(icon(
                            Icon::Filters,
                            16.,
                            if active > 0 { HIGHLIGHT } else { FG },
                        ))
                        .child(if active > 0 {
                            format!("Фильтры  {active}")
                        } else {
                            "Фильтры".into()
                        })
                        .on_click(cx.listener(|a, _, w, cx| a.screens.edit_filters(w, cx))),
                )
                .child(dropdown(
                    "sort",
                    sorts[self.browse.sort].into(),
                    sorts.iter().map(|s| s.to_string()).collect(),
                    self.browse.sort,
                    |a, i, _, cx| {
                        if a.screens.browse.sort != i {
                            a.screens.browse.sort = i;
                            a.screens.browse.offset = 0;
                            a.screens.fetch(cx)
                        }
                    },
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .rounded(px(CONTROL_RADIUS))
                        .bg(rgb(TOOLBAR))
                        .p_1()
                        .children([false, true].into_iter().map(|list| {
                            div()
                                .id(if list { "list-layout" } else { "grid-layout" })
                                .w(px(35.))
                                .h(px(28.))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(if list == self.browse.list_mode {
                                    0x414145
                                } else {
                                    TOOLBAR
                                }))
                                .text_color(rgb(if list == self.browse.list_mode {
                                    FG
                                } else {
                                    MUTED
                                }))
                                .text_size(px(18.))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(ACTIVE)))
                                .child(icon(
                                    if list { Icon::List } else { Icon::Grid },
                                    16.,
                                    if list == self.browse.list_mode {
                                        FG
                                    } else {
                                        MUTED
                                    },
                                ))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.screens.browse.list_mode = list;
                                    a.screens.persist_preferences(cx);
                                    cx.notify();
                                }))
                        })),
                ),
        );
        let mut quick = div().flex().flex_wrap().gap_2();
        for (i, label) in ["Все", "Выходят", "Завершены"].into_iter().enumerate()
        {
            quick = quick.child(chip(
                format!("status-{i}"),
                label.into(),
                n(&self.browse.page_data.facets["counts"]["status"][i]),
                self.browse.filters.status == i,
                cx,
                move |a, _, cx| {
                    a.screens.browse.filters.status = i;
                    a.screens.browse.offset = 0;
                    a.screens.fetch(cx)
                },
            ));
        }
        if active == 0 {
            for g in list(&self.browse.page_data.facets["genres"]).iter().take(4) {
                let genre = s(&g[0]).to_owned();
                if !genre.is_empty() {
                    quick = quick.child(self.genre_chip(genre, n(&g[1]), cx));
                }
            }
        } else {
            quick = quick.children(self.browse.filters.selected_chips(false, cx));
            if active > 0 {
                quick = quick.child(chip(
                    "reset-filters".into(),
                    "Сбросить".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.screens.browse.filters = Default::default();
                        a.screens.browse.offset = 0;
                        a.screens.fetch(cx)
                    },
                ));
            }
        }
        body = body.child(quick);
        let items = self.browse.page_data.titles.as_slice();
        if (self.browse.loading || self.browse.syncing) && items.is_empty() {
            body = body.child(note("Загрузка каталога…"));
        } else if items.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py_8()
                    .gap(px(GROUP_GAP))
                    .child(note(if self.browse.query.is_empty() {
                        "В каталоге пока нет тайтлов."
                    } else {
                        "По этим условиям ничего нет."
                    }))
                    .child(action(
                        "refresh",
                        "Обновить каталог",
                        false,
                        cx,
                        |a, _, cx| a.screens.refresh("refresh", cx),
                    )),
            );
        }
        body = body.child(div().pt_2().child(self.grid(items, width, cx)));
        if total > SIZE || self.browse.offset > 0 {
            let pages = total.div_ceil(SIZE).max(1);
            let current = self.browse.offset / SIZE + 1;
            let start = current.saturating_sub(2).max(1);
            let finish = (start + 4).min(pages);
            let mut page = div().flex().items_center().justify_center().gap_2();
            if current > 1 {
                page = page.child(chip(
                    "page-prev".into(),
                    "‹".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.screens.browse.offset = a.screens.browse.offset.saturating_sub(SIZE);
                        a.screens.fetch(cx)
                    },
                ));
            }
            if start > 1 {
                page = page.child(self.page_chip(1, current, cx)).child(note("…"));
            }
            for i in start..=finish {
                page = page.child(self.page_chip(i, current, cx));
            }
            if finish < pages {
                page = page
                    .child(note("…"))
                    .child(self.page_chip(pages, current, cx));
            }
            if current < pages {
                page = page.child(chip(
                    "page-next".into(),
                    "›".into(),
                    String::new(),
                    false,
                    cx,
                    |a, _, cx| {
                        a.screens.browse.offset += SIZE;
                        a.screens.fetch(cx)
                    },
                ));
            }
            body = body
                .child(div().pt_5().child(page))
                .child(div().flex().justify_center().child(note(format!(
                    "{}–{} из {}",
                    self.browse.offset + 1,
                    (self.browse.offset + SIZE).min(total),
                    total
                ))));
        }
        body
    }
    pub(super) fn genre_chip(
        &self,
        genre: String,
        count: String,
        cx: &Context<AnimeView>,
    ) -> AnyElement {
        let active = self.browse.filters.genres.contains(&genre);
        chip(
            format!("genre-{genre}"),
            genre.clone(),
            count,
            active,
            cx,
            move |a, _, cx| {
                let c = &mut a.screens;
                c.browse.filters.toggle(&genre);
                c.browse.offset = 0;
                c.fetch(cx);
            },
        )
    }
    pub(super) fn page_chip(
        &self,
        i: usize,
        current: usize,
        cx: &Context<AnimeView>,
    ) -> AnyElement {
        chip(
            format!("page-{i}"),
            i.to_string(),
            String::new(),
            i == current,
            cx,
            move |a, _, cx| {
                a.screens.browse.offset = (i - 1) * SIZE;
                a.screens.fetch(cx)
            },
        )
    }
}
