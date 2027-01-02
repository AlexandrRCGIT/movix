use super::*;
impl Screens {
    pub(super) fn detail_view(&self, t: &Value, viewport: f32, cx: &Context<AnimeView>) -> Div {
        let inset = (viewport * 0.04).round().min(64.);
        let width = (viewport.min(1280.) - 2. * inset).max(180.);
        let poster_w = 208_f32.min(width * 0.36);
        let poster_h = poster_height(poster_w);
        let backdrop_h = (viewport * 0.40).clamp(420., 590.);
        let record = self.record(s(&t["id"]));
        let all = self.active_episodes();
        let saved = record["favorite"] == true;
        let mut root = div().relative().flex().flex_col().w_full().bg(rgb(BG));
        if let Some(art) = self
            .artwork
            .images
            .get(s(&t["backdrop"]))
            .or_else(|| self.artwork.images.get(s(&t["poster_url"])))
        {
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(backdrop_h))
                    .overflow_hidden()
                    .child(cover(&art.image, viewport.min(1280.), backdrop_h, 0.))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(rgba((BG << 8) | 237), 0.),
                                linear_color_stop(rgba((BG << 8) | 69), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgba(BG << 8), 0.25),
                                linear_color_stop(rgba((BG << 8) | 255), 1.),
                            )),
                    ),
            );
        }
        let mut poster = div()
            .flex_shrink_0()
            .w(px(poster_w))
            .h(px(poster_h))
            .rounded(px(CARD_RADIUS))
            .overflow_hidden()
            .bg(rgb(PLACEHOLDER));
        if let Some(art) = self
            .artwork
            .images
            .get(s(&t["poster_url"]))
            .or_else(|| self.artwork.images.get(s(&t["backdrop"])))
        {
            poster = poster.child(cover(&art.image, poster_w, poster_h, CARD_RADIUS));
        }
        let mut info = div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px((viewport * 0.03).clamp(28., 46.)))
                    .line_height(px((viewport * 0.033).clamp(31., 50.)))
                    .child(name(t)),
            );
        let alternate = s(&t["title_en"]);
        if !alternate.is_empty() && alternate != name(t) {
            info = info.child(
                div()
                    .text_size(px(SUBTITLE))
                    .text_color(rgb(MUTED))
                    .child(alternate.to_owned()),
            );
        }
        let mut ratings = div().flex().flex_wrap().gap_2();
        for rating in list(&t["ratings"]) {
            let Some(score) = rating["score"]
                .as_f64()
                .or_else(|| s(&rating["score"]).parse().ok())
                .filter(|score| *score > 0.)
            else {
                continue;
            };
            let source = match s(&rating["source"]) {
                "imdb" => "IMDb",
                "kinopoisk" => "Кинопоиск",
                "shikimori" => "Shikimori",
                "mydramalist" => "MyDramaList",
                v => v,
            };
            ratings = ratings.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(9.))
                    .bg(rgba(0x00000099))
                    .child(icon(Icon::Star, 16., GOLD))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(score.to_string()),
                    )
                    .child(div().text_size(px(LABEL)).child(source.to_owned())),
            );
        }
        if !list(&t["ratings"]).is_empty() {
            info = info.child(ratings);
        }
        let mut tags = div().flex().flex_wrap().gap_2();
        let year = n(&t["year"]);
        if !year.is_empty() {
            tags = tags.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(8.))
                    .text_size(px(CAPTION))
                    .bg(rgb(PANEL))
                    .child(year),
            );
        }
        let mut seen = HashSet::new();
        for genre in list(&t["genres"])
            .iter()
            .filter_map(Value::as_str)
            .filter(|g| seen.insert(*g))
        {
            tags = tags.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(8.))
                    .text_size(px(CAPTION))
                    .text_color(rgb(HIGHLIGHT))
                    .bg(rgba(0xffffff11))
                    .child(genre.to_owned()),
            );
        }
        info = info.child(tags);
        let meta = [
            s(&self.title.detail["age"]["label"]),
            s(&self.title.detail["status"]),
            s(&self.title.detail["format"]),
        ]
        .into_iter()
        .chain(
            list(&self.title.detail["studios"])
                .iter()
                .filter_map(Value::as_str),
        )
        .chain(
            list(&self.title.detail["countries"])
                .iter()
                .filter_map(Value::as_str),
        )
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        if !meta.is_empty() {
            info = info.child(
                div()
                    .text_color(rgb(MUTED))
                    .text_size(px(CAPTION))
                    .child(meta),
            );
        }
        let desc = self.title.detail["synopsis"]
            .as_str()
            .or_else(|| t["synopsis"].as_str())
            .unwrap_or_default();
        if !desc.is_empty() {
            info = info.child(
                div()
                    .max_w(px(672.))
                    .text_size(px(BODY))
                    .line_height(px(21.7))
                    .text_color(rgb(0xd4d4d8))
                    .child(desc.to_owned()),
            );
        }
        let status = s(&record["status"]);
        let status_label = WATCH_STATUSES
            .iter()
            .find(|(key, _)| *key == status)
            .map(|(_, label)| *label)
            .unwrap_or("Без статуса");
        let mut controls = div().flex().flex_wrap().items_center().gap(px(GROUP_GAP));
        if let Some(ep) = all
            .iter()
            .find(|e| self.resume_at(t, e) > 0.)
            .or_else(|| all.first())
        {
            let resume = self.resume_at(t, ep) > 0.;
            let episode = ep.clone();
            controls = controls.child(
                div()
                    .id("detail-play")
                    .hover(|s| s.bg(rgb(PRIMARY_HOVER)))
                    .active(|s| s.opacity(0.8))
                    .h(px(CONTROL_HEIGHT))
                    .rounded_full()
                    .bg(rgb(PRIMARY))
                    .text_color(rgb(BG))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(BODY))
                    .cursor_pointer()
                    .child(icon(Icon::Play, 16., BG))
                    .child(if resume {
                        "Продолжить"
                    } else {
                        "Смотреть"
                    })
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.screens.select_episode(episode.clone(), cx)
                    })),
            );
        }
        let title = t.clone();
        controls = controls
            .child(dropdown("watch-status",status_label.into(),WATCH_STATUSES.iter().map(|(_,l)|l.to_string()).collect(),WATCH_STATUSES.iter().position(|(key,_)|*key==status).unwrap_or(0),|a,i,_,cx|{let key=WATCH_STATUSES[i].0;if let Some(title)=a.screens.title.selected.as_ref(){let id=s(&title["id"]).to_owned();if !id.is_empty(){a.screens.profile(Action::Change{id,patch:json!({"status":(!key.is_empty()).then_some(key),"summary":compact(title)})},cx);}}},cx))
            .child(
                div()
                    .id("detail-bookmark")
                    .h(px(CONTROL_HEIGHT))
                    .rounded_full()
                    .bg(rgb(if saved { 0x1b3654 } else { PANEL }))
                    .text_color(rgb(if saved { HIGHLIGHT } else { FG }))
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .text_size(px(BODY))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(ACTIVE)))
                    .active(|s| s.opacity(0.8))
                    .child(icon(
                        if saved { Icon::Saved } else { Icon::Bookmark },
                        16.,
                        if saved { HIGHLIGHT } else { FG },
                    ))
                    .child(if saved {
                        "Избранное"
                    } else {
                        "В избранное"
                    })
                    .on_click(cx.listener(move |a, _, _, cx| a.screens.bookmark(&title, cx))),
            );
        info = info.child(controls);
        let mut body = div()
            .relative()
            .flex()
            .flex_col()
            .gap_6()
            .w_full()
            .px(px(inset))
            .pt_8()
            .child(
                div()
                    .id("detail-back")
                    .hover(|s| s.text_color(rgb(FG)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(BODY))
                    .text_color(rgb(MUTED))
                    .cursor_pointer()
                    .child(icon(Icon::Back, 16., FG))
                    .child("Назад")
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.screens.reset_detail();
                        a.screens.fetch_art(cx);
                        cx.notify();
                    })),
            )
            .child(div().flex().gap_6().items_start().child(poster).child(info));
        if self.title.detail.is_null() {
            body = body.child(note("Загрузка карточки…"));
            return root.child(body);
        }
        body = body.child(self.episode_panel(t, viewport, width, cx));
        root.child(body)
    }
}
