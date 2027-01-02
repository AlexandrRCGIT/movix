use super::*;
impl AnimeView {
    pub(super) fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Account && self.page != Page::Account {
            self.account_return = if self.page == Page::Player {
                Page::Catalog
            } else {
                self.page
            };
        }
        if self.page == Page::Player && page != Page::Player {
            self.stop(window, cx);
        }
        if page != Page::Player && !self.catalog_ready {
            self.catalog_ready = true;
            self.screens.refresh("auto", cx);
            self.screens.profile(Action::View, cx);
        }
        if self.page != page
            && page != Page::Account
            && self.page != Page::Account
            && !(self.page == Page::Player && page == Page::Catalog)
        {
            self.screens.reset_detail();
        }
        self.page = page;
        self.screens.show_page(page, cx);
        if page == Page::Account {
            self.screens.focus_account(window, cx);
        }
        cx.notify();
    }
    pub(super) fn close_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(self.account_return, window, cx);
    }

    pub(super) fn nav(&self, width: f32, cx: &Context<Self>) -> Div {
        use gpui::FontWeight;
        let mut brand = div()
            .id("brand")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(ITEM_GAP))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                this.screens.reset_detail();
                this.navigate(Page::Catalog, window, cx);
            }));
        if let Some(logo) = &self.logo {
            brand = brand.child(img(logo.clone()).w(px(32.0)).h(px(32.0)).rounded_full());
        }
        let brand = brand.child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(SUBTITLE))
                .child("AnimeView"),
        );
        let mut tabs = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded_full()
            .bg(rgb(0x1e1e22));
        for (page, id, tab_width, path) in [
            (
                Page::Catalog,
                "nav-catalog",
                104.0,
                "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
            ),
            (
                Page::Favorites,
                "nav-favorites",
                134.0,
                "M6 3h12v18l-6-4-6 4z",
            ),
            (
                Page::History,
                "nav-history",
                108.0,
                "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2",
            ),
        ] {
            let on = self.page == page && !self.screens.detail_active();
            let ink = if on { FG } else { MUTED };
            tabs = tabs.child(
                div()
                    .id(id)
                    .w(px(tab_width))
                    .h(px(34.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .rounded_full()
                    .bg(if on {
                        rgba(0x3d3d42ff)
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(|style| style.bg(rgb(ACTIVE)))
                    .text_color(rgb(ink))
                    .text_size(px(LABEL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(nav_icon(path, 14.0, ink))
                    .child(page.name())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.screens.reset_detail();
                        this.navigate(page, window, cx);
                    })),
            );
        }

        let right = div().flex().flex_shrink_0().items_center().gap(px(ITEM_GAP))
            .child(div().w(px((width*0.2).clamp(185.0,320.0))).h(px(36.0))
                .child(self.screens.search(cx)))
            .child(div().id("nav-account").w(px(32.0)).h(px(32.0)).flex()
                .items_center().justify_center().bg(rgb(0x24384f)).rounded_full()
                .hover(|style| style.bg(rgb(ACTIVE))).cursor_pointer()
                .child(nav_icon("M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0M6 19a6 5 0 0 1 12 0",19.0,0xb9dbff))
                .on_click(cx.listener(|this,_,window,cx| this.navigate(Page::Account,window,cx))))
            .child(div().id("nav-settings").w(px(32.0)).h(px(32.0)).flex()
                .items_center().justify_center().rounded_full().border_1()
                .border_color(rgb(if self.page == Page::Settings {0x727276} else {0x303034}))
                .bg(rgb(if self.page == Page::Settings {ACTIVE} else {0x1e1e22}))
                .hover(|style| style.bg(rgb(ACTIVE))).cursor_pointer()
                .child(nav_icon("M9 4l1-2h4l1 2 2 1 3-.1 2 4-2 2v2l2 2-2 4-3-.1-2 1-1 2h-4l-1-2-2-1-3 .1-2-4 2-2v-2L2 9l2-4 3 .1z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",16.0,if self.page == Page::Settings {FG} else {MUTED}))
                .on_click(cx.listener(|this,_,window,cx| this.navigate(Page::Settings,window,cx))))
            // Localization has not yet been ported; display the active locale without a fake toggle.
            .child(div().w(px(38.0)).h(px(32.0)).flex().items_center().justify_center()
                .rounded_full().border_1().border_color(rgb(0x303034)).bg(rgb(0x1e1e22))
                .text_color(rgb(MUTED)).font_weight(FontWeight::BOLD).text_size(px(11.0)).child("RU"));
        div()
            .h(px(66.0))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px(px(24.0))
            .bg(rgb(0x121216))
            .child(brand)
            .child(tabs)
            .child(right)
    }
}
pub(super) fn load_brand_logo() -> Option<Arc<RenderImage>> {
    let mut buffer =
        image::load_from_memory(include_bytes!("../../desktop/src-tauri/icons/128x128.png"))
            .ok()?
            .to_rgba8();
    for p in buffer.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(buffer)
    ])))
}
