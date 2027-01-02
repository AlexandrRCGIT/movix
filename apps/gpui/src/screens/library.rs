use super::*;
impl Screens {
    pub(super) fn library_match(&self, record: &Value, favorites: bool) -> bool {
        let included = if !favorites {
            !record["progress"].is_null()
        } else if self.library.library_filter == 0 {
            record["favorite"] == true
        } else {
            WATCH_STATUSES
                .get(self.library.library_filter)
                .is_some_and(|(key, _)| record["status"] == *key)
        };
        if !included {
            return false;
        }
        let q = self.library.library_queries[if favorites { 0 } else { 1 }]
            .trim()
            .to_lowercase();
        q.is_empty()
            || ["title_ru", "title_en", "title_orig"]
                .iter()
                .any(|key| s(&record["summary"][*key]).to_lowercase().contains(&q))
    }
    pub(super) fn library_records(&self, favorites: bool) -> Vec<&Value> {
        let mut records: Vec<_> = list(&self.profile.profile_data["records"])
            .iter()
            .filter(|r| self.library_match(r, favorites))
            .collect();
        if !favorites {
            records.sort_by_key(|r| {
                std::cmp::Reverse(r["progress"]["updated_at"].as_u64().unwrap_or_default())
            });
        }
        records
    }
    pub(super) fn personal(&self, favorites: bool, width: f32, cx: &Context<AnimeView>) -> Div {
        let records = self.library_records(favorites);
        let total = records.len();
        let title_name = if favorites {
            if self.library.library_filter == 0 {
                "Избранное"
            } else {
                WATCH_STATUSES
                    .get(self.library.library_filter)
                    .map(|(_, label)| *label)
                    .unwrap_or("Избранное")
            }
        } else {
            "История"
        };
        let mut heading = div()
            .flex()
            .gap(px(GROUP_GAP))
            .items_center()
            .child(
                div()
                    .text_size(px(PAGE_TITLE))
                    .font_weight(FontWeight::BOLD)
                    .child(title_name),
            )
            .child(
                div()
                    .text_size(px(BODY))
                    .text_color(rgb(MUTED))
                    .child(total.to_string()),
            );
        if favorites {
            heading = heading.child(div().flex_1()).child(dropdown(
                "library-status",
                "Списки".into(),
                WATCH_STATUSES
                    .iter()
                    .enumerate()
                    .map(|(i, (_, label))| {
                        if i == 0 {
                            "Избранное".into()
                        } else {
                            label.to_string()
                        }
                    })
                    .collect(),
                self.library.library_filter,
                |a, i, _, cx| {
                    a.screens.library.library_filter = i;
                    a.screens.library.library_offset = 0;
                    a.screens.fetch_art(cx);
                    cx.notify()
                },
                cx,
            ));
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .pt(px(36.))
            .child(heading);
        let title_for = |r: &Value| {
            let id = s(&r["title_id"]);
            let mut t = self
                .library
                .saved
                .get(id)
                .cloned()
                .or_else(|| {
                    self.browse
                        .page_data
                        .titles
                        .as_slice()
                        .iter()
                        .find(|t| t["id"] == id)
                        .map(|t| (**t).clone())
                })
                .unwrap_or_else(|| r["summary"].clone());
            t["id"] = Value::String(id.to_owned());
            t
        };
        let visible = records.iter().skip(self.library.library_offset).take(SIZE);
        if favorites {
            let items: Vec<_> = visible.map(|r| Arc::new(title_for(r))).collect();
            if !items.is_empty() {
                body = body.child(self.grid(&items, width, cx));
            }
        } else {
            for (i, r) in visible.enumerate() {
                let t = title_for(r);
                let open = t.clone();
                let resume = t.clone();
                let p = &r["progress"];
                let id = s(&r["title_id"]).to_owned();
                let remove_id = id.clone();
                let pos = p["position_sec"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .unwrap_or(0.);
                let duration = p["duration_sec"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .unwrap_or(0.);
                let clock = |s: f64| {
                    let s = s as u64;
                    format!("{}:{:02}", s / 60, s % 60)
                };
                let mut info = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .child(name(&t)),
                    )
                    .child(note(format!(
                        "Серия {}  ·  {} / {}",
                        n(&p["episode"]),
                        clock(pos),
                        clock(duration)
                    )));
                if duration > 0. {
                    info = info.child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(0x333337))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(gpui::relative((pos / duration).clamp(0., 1.) as f32))
                                    .bg(rgb(0x70b7ff)),
                            ),
                    );
                }
                let mut line = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(GROUP_GAP))
                    .p_3()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(SURFACE))
                    .child(
                        div()
                            .id(("history-open", i))
                            .flex()
                            .items_center()
                            .gap_4()
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .child(self.art(artwork::poster(&t), 62., 88.))
                            .child(info)
                            .on_click(
                                cx.listener(move |a, _, _, cx| a.screens.open(open.clone(), cx)),
                            ),
                    )
                    .child(action(
                        format!("history-resume-{i}"),
                        if p["watched"] == true {
                            "Сначала"
                        } else {
                            "Продолжить"
                        },
                        true,
                        cx,
                        move |a, _, cx| {
                            a.screens.open(resume.clone(), cx);
                            a.screens.title.resume_requested = true;
                        },
                    ));
                if self.library.history_remove.as_deref() == Some(id.as_str()) {
                    line = line
                        .child(action(
                            format!("history-remove-confirm-{i}"),
                            "Удалить запись",
                            false,
                            cx,
                            move |a, _, cx| {
                                let mut patch = json!({"progress":null,"watched":null});
                                if let Some(record) = a.screens.record(&remove_id).as_object() {
                                    for key in record.keys().filter(|k| k.starts_with("episode:")) {
                                        patch[key] = Value::Null;
                                    }
                                }
                                a.screens.library.history_remove = None;
                                a.screens.profile(
                                    Action::Change {
                                        id: remove_id.clone(),
                                        patch,
                                    },
                                    cx,
                                );
                            },
                        ))
                        .child(action(
                            format!("history-cancel-{i}"),
                            "Отмена",
                            false,
                            cx,
                            |a, _, cx| {
                                a.screens.library.history_remove = None;
                                cx.notify();
                            },
                        ));
                } else {
                    line = line.child(action(
                        format!("history-remove-{i}"),
                        "Убрать",
                        false,
                        cx,
                        move |a, _, cx| {
                            a.screens.library.history_remove = Some(id.clone());
                            cx.notify();
                        },
                    ));
                }
                body = body.child(line);
            }
        }
        if total == 0 {
            let message = if !self.library.library_queries[if favorites { 0 } else { 1 }]
                .trim()
                .is_empty()
            {
                "Совпадений нет"
            } else if favorites {
                "Нажмите на закладку в каталоге, чтобы сохранить тайтл."
            } else {
                "Начните смотреть серию, чтобы продолжить с этого места."
            };
            body = body.child(note(message)).child(div().flex().child(action(
                "open-catalog",
                "Открыть каталог",
                true,
                cx,
                |a, w, cx| a.navigate(Page::Catalog, w, cx),
            )));
        }
        if total > SIZE || self.library.library_offset > 0 {
            let mut paging = div()
                .flex()
                .justify_center()
                .items_center()
                .gap_2()
                .child(note(format!(
                    "{} / {}",
                    self.library.library_offset / SIZE + 1,
                    total.div_ceil(SIZE).max(1)
                )));
            if self.library.library_offset > 0 {
                paging = paging.child(action("library-prev", "‹", false, cx, |a, _, cx| {
                    a.screens.library.library_offset =
                        a.screens.library.library_offset.saturating_sub(SIZE);
                    a.screens.fetch_art(cx);
                    cx.notify();
                }));
            }
            if self.library.library_offset + SIZE < total {
                paging = paging.child(action("library-next", "›", false, cx, |a, _, cx| {
                    a.screens.library.library_offset += SIZE;
                    a.screens.fetch_art(cx);
                    cx.notify();
                }));
            }
            body = body.child(paging);
        }
        if favorites {
            body
        } else {
            div()
                .flex()
                .justify_center()
                .child(body.w(px(width.min(960.))))
        }
    }
}
