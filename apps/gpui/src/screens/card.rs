use super::*;
impl Screens {
    pub(super) fn art(&self, url: &str, w: f32, h: f32) -> Div {
        let mut panel = div()
            .flex_shrink_0()
            .w(px(w))
            .h(px(h))
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x202026));
        if let Some(image) = self.artwork.images.get(url) {
            panel = panel.child(cover(&image.image, w, h, 6.));
        }
        panel
    }
    pub(super) fn badge(
        &self,
        t: &Arc<Value>,
        key: usize,
        hero: bool,
        cx: &Context<AnimeView>,
    ) -> AnyElement {
        let saved = self.record(s(&t["id"]))["favorite"] == true;
        let item = t.clone();
        let size = if hero { ACTION_SIZE } else { ICON_BUTTON };
        div()
            .id(format!(
                "{}-bookmark-{key}",
                if hero { "hero" } else { "tile" }
            ))
            .size(px(size))
            .rounded_full()
            .occlude()
            .border_1()
            .border_color(rgba(0xffffff66))
            .bg(rgb(if saved { 0x90ccff } else { 0x15161e }))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(if saved { 0x8fcaff } else { FG }))
            .text_size(px(20.))
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(if saved { 0xbce0ff } else { 0x354256 })))
            .child(icon(
                if saved { Icon::Saved } else { Icon::Bookmark },
                18.,
                if saved { 0x091b30 } else { 0xffffff },
            ))
            .on_click(cx.listener(move |a, _, _, cx| {
                cx.stop_propagation();
                a.screens.bookmark(&item, cx)
            }))
            .into_any_element()
    }
    pub(super) fn tile_meta(&self, t: &Arc<Value>) -> String {
        std::iter::once(n(&t["year"]))
            .chain(
                list(&t["genres"])
                    .iter()
                    .filter_map(|g| g.as_str().map(str::to_owned))
                    .take(2),
            )
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ")
    }
    pub(super) fn card(&self, t: &Arc<Value>, key: usize, w: f32, cx: &Context<AnimeView>) -> Div {
        let title = t.clone();
        let caption = div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(name(t)),
            )
            .child(
                div()
                    .text_size(px(CAPTION))
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(self.tile_meta(t)),
            );
        if self.browse.list_mode {
            return div()
                .w(px(w))
                .flex()
                .items_center()
                .gap(px(GROUP_GAP))
                .p_2()
                .child(
                    div()
                        .id(("card", key))
                        .rounded(px(CONTROL_RADIUS))
                        .hover(|s| s.bg(rgb(SURFACE)))
                        .flex()
                        .items_center()
                        .gap(px(GROUP_GAP))
                        .flex_1()
                        .min_w_0()
                        .child(self.art(artwork::poster(t), 68., 96.))
                        .child(caption)
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |a, _, _, cx| a.screens.open((*title).clone(), cx)),
                        ),
                )
                .child(self.badge(t, key, false, cx));
        }
        let h = poster_height(w);
        let mut poster = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(CARD_RADIUS))
            .overflow_hidden()
            .bg(rgb(PLACEHOLDER));
        if let Some(art) = self
            .artwork
            .images
            .get(s(&t["poster_url"]))
            .or_else(|| self.artwork.images.get(s(&t["backdrop"])))
        {
            poster = poster.child(cover(&art.image, w, h, CARD_RADIUS));
        }
        // The clickable poster and the bookmark are siblings, preventing the bookmark from opening details.
        poster = poster.child(
            div()
                .id(("poster-open", key))
                .rounded(px(CARD_RADIUS))
                .hover(|style| style.bg(rgba(0xffffff12)))
                .active(|style| style.bg(rgba(0x00000030)))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .cursor_pointer()
                .on_click(cx.listener({
                    let title = title.clone();
                    move |a, _, _, cx| a.screens.open((*title).clone(), cx)
                })),
        );
        if let Some(score) = list(&t["ratings"]).iter().find_map(|r| {
            r["score"]
                .as_f64()
                .or_else(|| s(&r["score"]).parse().ok())
                .filter(|v| *v > 0. && *v <= 10.)
        }) {
            poster = poster.child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .bg(rgba(0x101015dd))
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .child(icon(Icon::Star, 14., GOLD))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(BODY))
                            .child(score.to_string()),
                    ),
            );
        }
        let amount = if t["format"] == "MOVIE" {
            "Фильм".into()
        } else if t["episodes_count"].as_u64().unwrap_or_default() > 0 {
            format!("{} сер.", n(&t["episodes_count"]))
        } else {
            n(&t["season"])
        };
        if !amount.is_empty() {
            poster = poster.child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .bg(rgba(0x101015a0))
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(amount),
            )
        }
        poster = poster.child(
            div()
                .absolute()
                .top_2()
                .right_2()
                .child(self.badge(t, key, false, cx)),
        );
        div()
            .w(px(w))
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(poster)
            .child(
                div()
                    .id(("card", key))
                    .cursor_pointer()
                    .child(caption)
                    .on_click(cx.listener(move |a, _, _, cx| a.screens.open((*title).clone(), cx))),
            )
    }
}
