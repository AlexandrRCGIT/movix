use super::*;
use gpui::{AnyElement, ClickEvent, FontWeight};

pub(crate) fn action(
    id: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    cx: &Context<AnimeView>,
    f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
) -> AnyElement {
    div()
        .id(Into::<String>::into(id))
        .px_3()
        .py_2()
        .rounded_full()
        .text_size(px(BODY))
        .bg(rgb(if selected { 0x34495c } else { PANEL }))
        .text_color(rgb(if selected { BLUE } else { FG }))
        .hover(|style| style.bg(rgb(ACTIVE)))
        .active(|style| style.bg(rgb(SELECTED)))
        .cursor_pointer()
        .child(Into::<String>::into(label))
        .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| f(a, w, cx)))
        .into_any_element()
}

pub(crate) fn header(text: impl Into<String>) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_size(px(HEADING))
        .child(Into::<String>::into(text))
}

pub(crate) fn note(text: impl Into<String>) -> Div {
    div()
        .text_color(rgb(MUTED))
        .text_size(px(LABEL))
        .child(Into::<String>::into(text))
}

pub(crate) fn nav_icon(path: &str, size: f32, color: u32) -> gpui::Svg {
    svg_icon(path, size, color, false)
}
fn svg_icon(path: &str, size: f32, color: u32, solid: bool) -> gpui::Svg {
    let fill = if solid { "#fff" } else { "none" };
    let source = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="{fill}" stroke="#fff" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7"><path d="{path}"/></svg>"##
    );
    gpui::svg()
        .data(source.as_bytes())
        .w(px(size))
        .h(px(size))
        .text_color(rgb(color))
}

pub(crate) fn chip(
    id: String,
    label: String,
    count: String,
    selected: bool,
    cx: &Context<AnimeView>,
    f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(32.))
        .rounded_full()
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .bg(rgb(if selected { SELECTED } else { SURFACE }))
        .text_color(rgb(if selected { HIGHLIGHT } else { 0xd7d7de }))
        .text_size(px(LABEL))
        .cursor_pointer()
        .hover(move |style| style.bg(rgb(if selected { 0x234567 } else { PANEL })))
        .active(|style| style.bg(rgb(ACTIVE)))
        .child(label)
        .children((!count.is_empty()).then(|| {
            div()
                .text_color(rgb(if selected { 0x88aed1 } else { 0xa1a1a7 }))
                .text_size(px(CAPTION))
                .child(count)
        }))
        .on_click(cx.listener(move |a, _, w, cx| f(a, w, cx)))
        .into_any_element()
}

pub(crate) fn pill_button(
    id: impl Into<String>,
    label: impl Into<String>,
    primary: bool,
    enabled: bool,
    cx: &Context<AnimeView>,
    f: impl Fn(&mut AnimeView, &mut Window, &mut Context<AnimeView>) + 'static,
) -> AnyElement {
    let button = div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(CONTROL_HEIGHT))
        .font_weight(FontWeight::SEMIBOLD)
        .px(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(LABEL))
        .bg(rgb(if !enabled {
            PANEL
        } else if primary {
            PRIMARY
        } else {
            SURFACE
        }))
        .text_color(rgb(if !enabled {
            MUTED
        } else if primary {
            BG
        } else {
            FG
        }))
        .child(label.into());
    if enabled {
        button
            .hover(move |style| style.bg(rgb(if primary { PRIMARY_HOVER } else { 0x343439 })))
            .active(|style| style.opacity(0.78))
            .cursor_pointer()
            .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| f(a, w, cx)))
            .into_any_element()
    } else {
        button.into_any_element()
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Search,
    Filters,
    List,
    Grid,
    Left,
    Right,
    Down,
    Bookmark,
    Saved,
    Star,
    Back,
    Play,
}

pub fn icon(kind: Icon, size: f32, color: u32) -> gpui::Svg {
    let path=match kind {
        Icon::Search=>"M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6",
        Icon::Filters=>"M3 6h3m4 0h11M3 12h11m4 0h3M3 18h5m4 0h9M10 6a2 2 0 1 1-4 0 2 2 0 1 1 4 0M18 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0M12 18a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
        Icon::List=>"M4 5h1m4 0h11M4 12h1m4 0h11M4 19h1m4 0h11",
        Icon::Grid=>"M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
        Icon::Left=>"M15 5l-7 7 7 7",
        Icon::Right=>"M9 5l7 7-7 7",
        Icon::Down=>"M5 9l7 7 7-7",
        Icon::Bookmark|Icon::Saved=>"M6 3h12v18l-6-4-6 4z",
        Icon::Star=>"M12 2l3 6.5 7 .9-5.2 5 1.4 7L12 18l-6.2 3.4 1.4-7-5.2-5 7-.9z",
        Icon::Back=>"M20 12H4m7-7-7 7 7 7",
        Icon::Play=>"M6 4l14 8-14 8z",
    };
    svg_icon(
        path,
        size,
        color,
        matches!(kind, Icon::Saved | Icon::Star | Icon::Play),
    )
}

// GPUI applies the crop and corner mask to the image itself. Give it definite
// bounds so the source aspect ratio cannot push corners outside the parent.
pub fn cover(image: &Arc<RenderImage>, width: f32, height: f32, radius: f32) -> gpui::Img {
    img(image.clone())
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .object_fit(ObjectFit::Cover)
}
