use super::*;
impl Screens {
    pub(super) fn hero(
        &self,
        t: &Arc<Value>,
        width: f32,
        viewport: f32,
        cx: &Context<AnimeView>,
    ) -> Div {
        let h = (viewport * 0.26).clamp(280., 385.);
        let pad = (viewport * 0.03).clamp(28., 52.);
        let title_size = (viewport * 0.033).clamp(30., 58.);
        let copy_width = (width * 0.60).min(680.) - 2. * pad;
        let title = t.clone();
        let mut tint = HERO_BASE;
        let mut hero = div()
            .relative()
            .w_full()
            .h(px(h))
            .overflow_hidden()
            .rounded(px(HERO_RADIUS))
            .bg(rgb(0x161b22));
        if let Some(art) = self
            .artwork
            .images
            .get(s(&t["backdrop"]))
            .or_else(|| self.artwork.images.get(s(&t["poster_url"])))
        {
            tint = art.tint;
            hero = hero.bg(rgb(tint)).child(
                cover(&art.image, width * 0.78, h, HERO_RADIUS)
                    .absolute()
                    .top_0()
                    .right_0(),
            );
        }
        hero = hero
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(HERO_RADIUS))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba((tint << 8) | 255), 0.30),
                        linear_color_stop(rgba(tint << 8), 0.87),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(HERO_RADIUS))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x05060a00), 0.35),
                        linear_color_stop(rgba(0x05060adb), 1.),
                    )),
            );
        let synopsis = s(&t["synopsis"])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        hero = hero.child(
            div()
                .absolute()
                .left(px(pad))
                .bottom(px(pad))
                .w(px(copy_width))
                .flex()
                .flex_col()
                .gap(px(GROUP_GAP))
                .child(
                    div()
                        .text_size(px(LABEL))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0xe4e6ed))
                        .child(format!("Недавно обновлено  ·  {}", self.tile_meta(t))),
                )
                .child(
                    div()
                        .text_size(px(title_size))
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(title_size * 1.04))
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(name(t)),
                )
                .child(
                    div()
                        .max_w(px(480.))
                        .text_size(px(BODY))
                        .line_height(px(20.3))
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_color(rgb(0xdddfe3))
                        .child(synopsis),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pt_2()
                        .child(
                            div()
                                .id("featured-open")
                                .h(px(40.))
                                .px_5()
                                .rounded_full()
                                .bg(rgb(PRIMARY))
                                .text_color(rgb(BG))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(BODY))
                                .flex()
                                .items_center()
                                .gap(px(GROUP_GAP))
                                .cursor_pointer()
                                .child("Подробнее")
                                .hover(|style| style.bg(rgb(PRIMARY_HOVER)))
                                .active(|style| style.opacity(0.82))
                                .child(icon(Icon::Right, 16., BG))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.screens.open((*title).clone(), cx)
                                })),
                        )
                        .child(self.badge(t, 0, true, cx)),
                ),
        );
        let count = self.browse.page_data.featured.as_slice().len();
        if count > 1 {
            let arrow = |id: &'static str, back: bool| {
                div()
                    .id(id)
                    .size(px(ACTION_SIZE))
                    .rounded_full()
                    .bg(rgba(0xffffff23))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(27.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(0xffffff45)))
                    .active(|style| style.opacity(0.8))
                    .child(icon(if back { Icon::Left } else { Icon::Right }, 20., FG))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        let count = a.screens.browse.page_data.featured.as_slice().len();
                        if count > 0 {
                            let i = a.screens.browse.feature;
                            a.screens.browse.feature = if back {
                                (i + count - 1) % count
                            } else {
                                (i + 1) % count
                            };
                            a.screens.fetch_art(cx);
                            cx.notify();
                        }
                    }))
            };
            hero = hero.child(
                div()
                    .absolute()
                    .right(px(28.))
                    .bottom(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(GROUP_GAP))
                    .child(arrow("featured-prev", true))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .children((0..count).map(|i| {
                                div()
                                    .id(("feature-dot", i))
                                    .size(px(if i == self.browse.feature { 9. } else { 7. }))
                                    .rounded_full()
                                    .bg(rgb(if i == self.browse.feature {
                                        FG
                                    } else {
                                        0x59595d
                                    }))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        a.screens.browse.feature = i;
                                        a.screens.fetch_art(cx);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(arrow("featured-next", false)),
            );
        }
        hero
    }
}
