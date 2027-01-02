use super::*;
impl Screens {
    pub fn search(&self, cx: &Context<AnimeView>) -> AnyElement {
        let collection = match self.artwork.art_page {
            Page::Favorites => Some(0),
            Page::History => Some(1),
            _ => None,
        };
        let query = collection
            .map(|i| self.library.library_queries[i].as_str())
            .unwrap_or(self.browse.query.as_str());
        let placeholder = match collection {
            Some(0) => "В избранном",
            Some(1) => "В истории",
            _ => "Поиск по названию…",
        };
        div()
            .id("catalog-search")
            .track_focus(&self.browse.focus)
            .border_1()
            .border_color(rgba(0xffffff08))
            .hover(|s| s.bg(rgb(PANEL)))
            .focus(|s| s.border_color(rgb(BLUE)))
            .w_full()
            .h(px(CONTROL_HEIGHT))
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(0x1e1e21))
            .rounded_full()
            .px_3()
            .child(icon(Icon::Search, 16., MUTED))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(BODY))
                    .text_color(rgb(if query.is_empty() { MUTED } else { FG }))
                    .child(if query.is_empty() {
                        placeholder.to_owned()
                    } else {
                        query.to_owned()
                    }),
            )
            .children(collection.is_none().then(|| {
                div()
                    .bg(rgb(0x29292c))
                    .rounded_md()
                    .px_1()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child("↵")
            }))
            .on_click(cx.listener(|a, _: &ClickEvent, w, cx| a.screens.browse.focus.focus(w, cx)))
            .on_key_down(cx.listener(|a, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let collection = match a.page {
                    Page::Favorites => Some(0),
                    Page::History => Some(1),
                    _ => None,
                };
                if key.key == "enter" {
                    a.screens.reset_detail();
                    if collection.is_some() {
                        a.screens.library.library_offset = 0;
                        a.screens.fetch_art(cx);
                        cx.notify();
                    } else {
                        a.navigate(Page::Catalog, window, cx);
                        a.screens.browse.offset = 0;
                        a.screens.fetch(cx);
                    }
                    return;
                }
                let query = if let Some(i) = collection {
                    &mut a.screens.library.library_queries[i]
                } else {
                    &mut a.screens.browse.query
                };
                let mut changed = false;
                if key.key == "backspace" {
                    changed = query.pop().is_some();
                } else if let Some(ch) = key.key_char.as_ref() {
                    if !ch.chars().any(char::is_control) && query.len() < 256 {
                        query.push_str(ch);
                        changed = true;
                    }
                }
                if collection.is_some() && changed {
                    a.screens.library.library_offset = 0;
                    a.screens.reset_detail();
                    a.screens.fetch_art(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}
