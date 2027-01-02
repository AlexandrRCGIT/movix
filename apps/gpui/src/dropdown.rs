use super::*;
use crate::components::{icon, Icon};
use gpui::{canvas, FocusHandle, KeyDownEvent, Pixels, ScrollHandle};
use std::{cell::Cell, rc::Rc};

type Select = Rc<dyn Fn(&mut AnimeView, usize, &mut Window, &mut Context<AnimeView>)>;
pub struct Menu {
    target: Bounds<Pixels>,
    labels: Rc<[String]>,
    selected: usize,
    cursor: usize,
    width: f32,
    focus: FocusHandle,
    scroll: ScrollHandle,
    select: Select,
}

pub fn dropdown(
    id: &'static str,
    label: String,
    labels: Vec<String>,
    selected: usize,
    select: impl Fn(&mut AnimeView, usize, &mut Window, &mut Context<AnimeView>) + 'static,
    cx: &Context<AnimeView>,
) -> impl IntoElement {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let select: Select = Rc::new(select);
    let labels: Rc<[String]> = labels.into();
    div()
        .id(id)
        .occlude()
        .relative()
        .h(px(CONTROL_HEIGHT))
        .max_w(px(258.))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(CONTROL_RADIUS))
        .bg(rgb(TOOLBAR))
        .text_size(px(LABEL))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ACTIVE)))
        .active(|s| s.opacity(0.82))
        .child(div().min_w_0().truncate().child(label))
        .child(icon(Icon::Down, 14., MUTED))
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .on_click(cx.listener(move |a, _, window, cx| {
            cx.stop_propagation();
            if labels.is_empty() {
                return;
            }
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let scroll = ScrollHandle::new();
            let cursor = selected.min(labels.len() - 1);
            scroll.scroll_to_item(cursor);
            let width = match id {
                "release" => 320.,
                "speed" => 136.,
                _ => 214.,
            };
            a.menu = Some(Menu {
                target: bounds.get(),
                labels: labels.clone(),
                selected,
                cursor,
                width,
                focus,
                scroll,
                select: select.clone(),
            });
            cx.notify();
        }))
}

const ROW: f32 = 36.;
fn placement(top: f32, bottom: f32, viewport: f32, count: usize) -> (f32, f32) {
    let wanted = (count as f32 * ROW + 14.).min(338.);
    let top = top.clamp(0., viewport);
    let bottom = bottom.clamp(0., viewport);
    let below = viewport - bottom - 18.;
    let above = top - 18.;
    let up = below < wanted && above > below;
    let height = wanted.min(above.max(below).max(ROW + 14.));
    (if up { top - 6. - height } else { bottom + 6. }, height)
}
impl AnimeView {
    fn choose(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            window.blur(cx);
            if let Some(ix) = ix.filter(|ix| *ix < menu.labels.len()) {
                (menu.select)(self, ix, window, cx);
            }
            if self.page == Page::Player {
                self.wake_chrome(window, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn menu_layer(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let menu = self.menu.as_ref()?;
        let size = window.viewport_size();
        let (y, h) = placement(
            menu.target.top().into(),
            menu.target.bottom().into(),
            size.height.into(),
            menu.labels.len(),
        );
        let x = (f32::from(menu.target.right()) - menu.width)
            .clamp(10., (f32::from(size.width) - menu.width - 10.).max(10.));
        let rows = menu.labels.iter().enumerate().map(|(i, name)| {
            let selected = i == menu.selected;
            let cursor = i == menu.cursor;
            div()
                .id(("option", i))
                .w_full()
                .h(px(ROW))
                .flex_shrink_0()
                .flex()
                .items_center()
                .rounded(px(8.))
                .px_3()
                .gap_2()
                .cursor_pointer()
                .bg(rgb(if cursor { ACTIVE } else { TOOLBAR }))
                .hover(|s| s.bg(rgb(0x414148)))
                .text_color(rgb(if selected { HIGHLIGHT } else { FG }))
                .text_size(px(BODY))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .children(selected.then(|| nav_icon("M5 12l5 5L20 6", 16., BLUE)))
                .on_click(cx.listener(move |a, _, w, cx| a.choose(Some(i), w, cx)))
        });
        let panel = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(menu.width))
            .h(px(h))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(0x39393f))
            .bg(rgb(TOOLBAR))
            .shadow_lg()
            .p(px(6.))
            .occlude()
            .child(
                div()
                    .id("options")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&menu.scroll)
                    .children(rows),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .track_focus(&menu.focus)
                .child(
                    div()
                        .id("dismiss-menu")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_click(cx.listener(|a, _, w, cx| a.choose(None, w, cx))),
                )
                .child(panel)
                .on_key_down(cx.listener(|a, e: &KeyDownEvent, w, cx| {
                    let Some(menu) = a.menu.as_mut() else { return };
                    let n = menu.labels.len();
                    let i = menu.cursor;
                    match e.keystroke.key.as_str() {
                        "escape" => return a.choose(None, w, cx),
                        "enter" => return a.choose(Some(i), w, cx),
                        "up" => menu.cursor = (i + n - 1) % n,
                        "down" => menu.cursor = (i + 1) % n,
                        "home" => menu.cursor = 0,
                        "end" => menu.cursor = n - 1,
                        _ => return,
                    }
                    menu.scroll.scroll_to_item(menu.cursor);
                    cx.notify();
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flips_and_limits_long_menus() {
        for y in 0..605 {
            for n in [1, 6, 8, 90] {
                let (top, h) = placement(y as f32, y as f32 + 36., 640., n);
                assert!(top >= 10. && top + h <= 630.);
                assert!(top + h <= y as f32 || top >= y as f32 + 36.);
            }
        }
    }
}
