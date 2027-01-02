use super::*;

fn line(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded_md()
        .bg(rgb(PLACEHOLDER))
}
pub(super) fn hero_placeholder(viewport: f32) -> Div {
    let w = (viewport * 0.42).min(540.);
    div()
        .w_full()
        .h(px((viewport * 0.26).clamp(280., 385.)))
        .rounded(px(HERO_RADIUS))
        .flex()
        .flex_col()
        .justify_center()
        .gap_4()
        .px(px((viewport * 0.03).clamp(28., 52.)))
        .bg(rgb(HERO_BASE))
        .child(line(180., 12.))
        .child(line(w, 32.))
        .child(line(w * 0.7, 32.))
        .child(line(w * 0.86, 14.))
        .child(line(w * 0.6, 14.))
        .child(
            div()
                .mt_2()
                .rounded_full()
                .w(px(144.))
                .h(px(ACTION_SIZE))
                .bg(rgb(PLACEHOLDER)),
        )
}
impl Screens {
    pub(super) fn grid(&self, items: &[Arc<Value>], width: f32, cx: &Context<AnimeView>) -> Div {
        let (cols, w, gap) = grid_metrics(width, self.browse.list_mode);
        let mut grid =
            div()
                .flex()
                .flex_col()
                .gap(px(if self.browse.list_mode { 6. } else { 26. }));
        if self.browse.waiting() && items.is_empty() {
            for start in (0..SIZE).step_by(cols) {
                grid = grid.child(div().flex().gap(px(gap)).children(
                    (start..(start + cols).min(SIZE)).map(|_| {
                        let list = self.browse.list_mode;
                        let (pw, ph) = if list {
                            (68., 96.)
                        } else {
                            (w, poster_height(w))
                        };
                        let mut tile = div().w(px(w)).flex().gap(px(GROUP_GAP));
                        tile = if list {
                            tile.items_center()
                        } else {
                            tile.flex_col()
                        };
                        tile.child(line(pw, ph).rounded(px(CARD_RADIUS))).child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(line(w * 0.72, 14.))
                                .child(line(w * 0.45, 11.)),
                        )
                    }),
                ));
            }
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
