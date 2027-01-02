use super::*;
impl Screens {
    fn track_menu(
        &self,
        current: &Episode,
        seasons: bool,
        label: String,
        cx: &Context<AnimeView>,
    ) -> AnyElement {
        let choices = track_choices(&self.title.detail_tracks, current, seasons);
        let index = choices
            .iter()
            .position(|(i, _)| *i == self.title.detail_track)
            .unwrap_or(0);
        let (ids, labels): (Vec<_>, Vec<_>) = choices.into_iter().unzip();
        dropdown(
            if seasons { "season" } else { "release" },
            label,
            labels,
            index,
            move |a, i, _, cx| {
                if a.screens.title.detail_track != ids[i] {
                    a.screens.change_track(ids[i], cx)
                }
            },
            cx,
        )
        .into_any_element()
    }
    pub(super) fn episode_panel(
        &self,
        t: &Value,
        viewport: f32,
        width: f32,
        cx: &Context<AnimeView>,
    ) -> Div {
        let tracks = &self.title.detail_tracks;
        let current = tracks.get(self.title.detail_track);
        let all = current.map(Vec::as_slice).unwrap_or_default();
        let count = all.len();
        let first = all.first();
        let mut titlebar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(GROUP_GAP))
            .child(
                div()
                    .text_size(px(21.))
                    .font_weight(FontWeight::BOLD)
                    .child("Серии"),
            )
            .child(
                div()
                    .text_size(px(LABEL))
                    .text_color(rgb(MUTED))
                    .child(count.to_string()),
            );
        let mut providers: Vec<&str> = Vec::new();
        for track in tracks {
            if let Some(e) = track.first() {
                if !providers.contains(&e.provider.as_str()) {
                    providers.push(&e.provider);
                }
            }
        }
        for provider in providers {
            let active = first.is_some_and(|e| e.provider == provider);
            let name = if provider == "kodik" {
                "Kodik"
            } else {
                "AniLibria"
            };
            let index = tracks
                .iter()
                .position(|t| t.first().is_some_and(|e| e.provider == provider))
                .unwrap_or(0);
            titlebar = titlebar.child(
                div()
                    .id(format!("provider-{name}"))
                    .text_size(px(BODY))
                    .pb_1()
                    .border_b_2()
                    .border_color(if active {
                        rgba(0xf6f6f8ff)
                    } else {
                        rgba(0x00000000)
                    })
                    .text_color(rgb(if active { FG } else { MUTED }))
                    .cursor_pointer()
                    .child(name)
                    .on_click(cx.listener(move |a, _, _, cx| a.screens.change_track(index, cx))),
            );
        }
        titlebar = titlebar.child(div().flex_1());
        if let Some(ep) = first {
            let voice = if ep.voice.is_empty() {
                if ep.provider == "kodik" {
                    "Kodik"
                } else {
                    "AniLibria"
                }
            } else {
                ep.voice.as_str()
            };
            titlebar = titlebar.child(self.track_menu(ep, false, voice.to_owned(), cx));
            if tracks
                .iter()
                .filter_map(|t| t.first())
                .filter(|e| e.provider == ep.provider && e.release == ep.release)
                .count()
                > 1
            {
                titlebar =
                    titlebar.child(self.track_menu(ep, true, format!("Сезон {}", ep.season), cx));
            }
            titlebar = titlebar.child(
                div()
                    .id("episode-search")
                    .track_focus(&self.title.episode_focus)
                    .w(px(225.))
                    .h(px(34.))
                    .rounded(px(11.))
                    .border_1()
                    .border_color(rgb(0x303034))
                    .bg(rgb(SURFACE))
                    .px_3()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(LABEL))
                            .text_color(rgb(if self.title.episode_query.is_empty() {
                                MUTED
                            } else {
                                FG
                            }))
                            .child(if self.title.episode_query.is_empty() {
                                "Номер или название серии".into()
                            } else {
                                self.title.episode_query.clone()
                            }),
                    )
                    .on_click(cx.listener(|a, _, w, cx| a.screens.title.episode_focus.focus(w, cx)))
                    .on_key_down(cx.listener(|a, event: &KeyDownEvent, _, cx| {
                        let key = &event.keystroke;
                        if key.key == "enter" {
                            if let Some(ep) = a.screens.visible_episodes().into_iter().next() {
                                a.screens.select_episode(ep, cx);
                            }
                            return;
                        }
                        if key.key == "backspace" {
                            a.screens.title.episode_query.pop();
                        } else if let Some(ch) = key.key_char.as_ref() {
                            if !ch.chars().any(char::is_control)
                                && a.screens.title.episode_query.len() < 128
                            {
                                a.screens.title.episode_query.push_str(ch);
                            }
                        }
                        a.screens.title.detail_offset = 0;
                        a.screens.fetch_art(cx);
                        cx.notify();
                    })),
            );
        }
        let mut episodes_body = div().flex().flex_col().gap_4().pt_4().child(titlebar);
        if self.title.resolving {
            episodes_body = episodes_body.child(note("Получаем варианты качества…"));
        }
        if !self.title.streams.is_empty() {
            episodes_body =
                episodes_body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(SURFACE))
                        .child(note("Качество видео"))
                        .children(self.title.streams.iter().enumerate().map(
                            |(i, (quality, url))| {
                                let url = url.clone();
                                let episode = self.title.selected_episode.clone();
                                let title = t.clone();
                                action(
                                    format!("quality-{i}"),
                                    quality.clone(),
                                    true,
                                    cx,
                                    move |a, w, cx| {
                                        let resume = episode
                                            .as_ref()
                                            .map(|e| a.screens.resume_at(&title, e))
                                            .unwrap_or(0.);
                                        a.open_url_at(url.clone(), resume, w, cx);
                                        if let Some(episode) = episode.clone() {
                                            a.screens.playing = Some((title.clone(), episode));
                                        }
                                    },
                                )
                            },
                        )),
                );
        }
        let matches = all.iter().filter(|e| self.episode_matches(e)).count();
        let visible = self.visible_episodes();
        if visible.is_empty() {
            episodes_body = episodes_body.child(note(if count == 0 {
                "Нет доступных прямых источников."
            } else {
                "Серии не найдены."
            }));
        }
        let cols = if viewport >= 1280. {
            4
        } else if viewport >= 1024. {
            3
        } else if viewport >= 640. {
            2
        } else {
            1
        };
        let card_w = ((width - 14. * (cols - 1) as f32) / cols as f32)
            .floor()
            .max(1.);
        for (row, batch) in visible.chunks(cols).enumerate() {
            episodes_body = episodes_body.child(div().flex().gap(px(14.)).children(
                batch.iter().enumerate().map(|(i, e)| {
                    let episode = e.clone();
                    let mut card = div()
                        .relative()
                        .w(px(card_w))
                        .h(px(card_w * 9. / 16.))
                        .rounded(px(CARD_RADIUS))
                        .overflow_hidden()
                        .bg(rgb(PANEL));
                    if let Some(art) = self
                        .artwork
                        .images
                        .get(&e.preview)
                        .or_else(|| self.artwork.images.get(s(&t["backdrop"])))
                        .or_else(|| self.artwork.images.get(s(&t["poster_url"])))
                    {
                        card =
                            card.child(cover(&art.image, card_w, card_w * 9. / 16., CARD_RADIUS));
                    }
                    card = card
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .rounded(px(CARD_RADIUS))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(rgba(0x00000000), 0.4),
                                    linear_color_stop(rgba(0x000000db), 1.),
                                )),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom(px(10.))
                                .left(px(12.))
                                .right_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(LABEL))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(HIGHLIGHT))
                                        .child(format!("Серия {}", e.label)),
                                )
                                .children((!e.name.is_empty()).then(|| {
                                    div()
                                        .truncate()
                                        .text_size(px(CAPTION))
                                        .child(e.name.clone())
                                })),
                        );
                    if e.duration > 0. && e.duration.is_finite() {
                        let secs = e.duration as u64;
                        card = card.child(
                            div()
                                .absolute()
                                .top_2()
                                .right_2()
                                .rounded_md()
                                .px_1()
                                .text_size(px(11.))
                                .bg(rgba(0x000000b8))
                                .child(format!("{}:{:02}", secs / 60, secs % 60)),
                        );
                    }
                    let resume = self.resume_at(t, e);
                    if resume > 0. && e.duration > 0. {
                        card = card.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .h(px(3.))
                                .bg(rgba(0xffffff22))
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(
                                            (resume / e.duration).clamp(0., 1.) as f32
                                        ))
                                        .bg(rgb(0x70b7ff)),
                                ),
                        );
                    }
                    card.id(("episode-card", row * cols + i))
                        .hover(|s| s.opacity(0.88))
                        .active(|s| s.opacity(0.72))
                        .cursor_pointer()
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.screens.select_episode(episode.clone(), cx)
                        }))
                }),
            ));
        }
        if matches > SIZE || self.title.detail_offset > 0 {
            let mut pager = div()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(note(format!(
                    "{}–{} из {}",
                    self.title.detail_offset + 1,
                    (self.title.detail_offset + SIZE).min(matches),
                    matches
                )));
            if self.title.detail_offset > 0 {
                pager = pager.child(action("episode-prev", "‹", false, cx, |a, _, cx| {
                    a.screens.title.detail_offset =
                        a.screens.title.detail_offset.saturating_sub(SIZE);
                    a.screens.fetch_art(cx);
                    cx.notify()
                }));
            }
            if self.title.detail_offset + SIZE < matches {
                pager = pager.child(action("episode-next", "›", false, cx, |a, _, cx| {
                    a.screens.title.detail_offset += SIZE;
                    a.screens.fetch_art(cx);
                    cx.notify()
                }));
            }
            episodes_body = episodes_body.child(pager);
        }
        episodes_body
    }
}

// Each release appears once. Prefer the same season when switching voices.
fn track_choices(
    tracks: &[Vec<Episode>],
    current: &Episode,
    seasons: bool,
) -> Vec<(usize, String)> {
    let mut choices = Vec::new();
    let mut releases = HashMap::<&str, usize>::new();
    for (i, e) in tracks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((i, t.first()?)))
    {
        if e.provider != current.provider {
            continue;
        }
        if seasons {
            if e.release == current.release {
                choices.push((i, format!("Сезон {}", e.season)))
            }
        } else if let Some(&slot) = releases.get(e.release.as_str()) {
            if e.season == current.season {
                choices[slot].0 = i;
            }
        } else {
            releases.insert(&e.release, choices.len());
            choices.push((
                i,
                if e.voice.is_empty() {
                    e.provider.clone()
                } else {
                    e.voice.clone()
                },
            ));
        }
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(provider: &str, release: &str, season: &str) -> Vec<Episode> {
        vec![Episode {
            provider: provider.into(),
            release: release.into(),
            season: season.into(),
            voice: release.into(),
            id: String::new(),
            label: "1".into(),
            path: None,
            name: String::new(),
            preview: String::new(),
            duration: 0.,
        }]
    }
    #[test]
    fn alternative_requires_same_episode_and_season() {
        use super::super::unavailable::alternative;
        let mut tracks = vec![
            track("kodik", "one", "1"),
            track("anilibria", "two", "2"),
            track("anilibria", "three", "1"),
        ];
        assert_eq!(alternative(&tracks, &tracks[0][0]), Some((2, 0)));
        assert_eq!(alternative(&tracks, &tracks[2][0]), None);
        tracks[2][0].label = "2".into();
        assert_eq!(alternative(&tracks, &tracks[0][0]), None);
    }
    #[test]
    fn standalone_sequel_can_restart_season_numbers() {
        use super::super::unavailable::alternative;
        let mut tracks = vec![track("kodik", "one", "2"), track("anilibria", "two", "1")];
        assert_eq!(alternative(&tracks, &tracks[0][0]), Some((1, 0)));
        tracks.push(track("kodik", "one", "1"));
        assert_eq!(alternative(&tracks, &tracks[0][0]), None);
    }
    #[test]
    fn voice_menu_keeps_season_and_scopes_provider() {
        let tracks = vec![
            track("a", "one", "1"),
            track("a", "one", "2"),
            track("a", "two", "1"),
            track("a", "two", "2"),
            track("b", "three", "2"),
        ];
        let current = &tracks[1][0];
        assert_eq!(
            track_choices(&tracks, current, false),
            vec![(1, "one".into()), (3, "two".into())]
        );
        assert_eq!(
            track_choices(&tracks, current, true),
            vec![(0, "Сезон 1".into()), (1, "Сезон 2".into())]
        );
    }
}
