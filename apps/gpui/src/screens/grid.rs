use super::*;
impl Screens {
    pub(super) fn grid(&self, items: &[Arc<Value>], width: f32, cx: &Context<AnimeView>) -> Div {
        let (cols, w, gap) = grid_metrics(width, self.browse.list_mode);
        let mut grid =
            div()
                .flex()
                .flex_col()
                .gap(px(if self.browse.list_mode { 6. } else { 26. }));
        if (self.browse.loading || self.browse.syncing) && items.is_empty() {
            grid = grid.child(div().flex().gap(px(gap)).children((0..cols).map(|_| {
                div()
                    .w(px(w))
                    .flex()
                    .flex_col()
                    .gap(px(GROUP_GAP))
                    .child(
                        div()
                            .w(px(w))
                            .h(px(poster_height(w)))
                            .rounded(px(CARD_RADIUS))
                            .bg(rgb(PLACEHOLDER)),
                    )
                    .child(
                        div()
                            .w(px(w * 0.58))
                            .h(px(14.))
                            .rounded_md()
                            .bg(rgb(PLACEHOLDER)),
                    )
                    .child(
                        div()
                            .w(px(w * 0.38))
                            .h(px(11.))
                            .rounded_md()
                            .bg(rgb(PLACEHOLDER)),
                    )
            })));
        }
        for (row, group) in items.chunks(cols).enumerate() {
            grid = grid.child(
                div().flex().gap(px(gap)).children(
                    group
                        .iter()
                        .enumerate()
                        .map(|(i, t)| self.card(t, row * cols + i, w, cx)),
                ),
            );
        }
        grid
    }
}
