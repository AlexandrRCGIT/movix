use super::*;
impl Screens {
    pub(super) fn settings_section(title: &str, path: &str, content: impl IntoElement) -> Div {
        div()
            .flex()
            .w_full()
            .items_start()
            .child(
                div()
                    .w(px(220.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(crate::nav_icon(path, 20., BLUE))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(px(SUBTITLE))
                            .child(title.to_string()),
                    ),
            )
            .child(div().flex_1().min_w_0().child(content))
    }
    pub(super) fn section_separator() -> Div {
        div().w_full().h(px(1.)).bg(rgb(0x242428))
    }
    pub(super) fn settings(&self, cx: &Context<AnimeView>) -> Div {
        let stats = self.preferences.cache_stats.as_ref();
        let user = self.profile.profile_data["user"]["username"]
            .as_str()
            .filter(|s| !s.is_empty());
        let profile=div().flex().items_center().gap(px(12.))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(5.))
                .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(15.)).child(user.unwrap_or("Гость").to_string()))
                .child(note(if user.is_none() {"История и избранное хранятся на этом устройстве. Войдите, чтобы продолжить просмотр на другом."}else{"Управление профилем, синхронизацией и локальной историей."})))
            .child(pill_button("settings-profile",if user.is_none() {"Войти"}else{"Профиль"},true,true,cx,|a,w,cx|a.navigate(Page::Account,w,cx)));
        let player=div().flex().flex_col().gap(px(8.))
            .children(["Следующая серия","Пропускать опенинг","Пропускать эндинг"].map(|label|
                div().flex().items_center().justify_between().text_color(rgb(MUTED)).text_size(px(BODY))
                    .child(label.to_string()).child(div().w(px(30.)).h(px(18.)).rounded_full().bg(rgb(0x303034))
                        .flex().items_center().px(px(3.)).child(div().size(px(12.)).rounded_full().bg(rgb(0x77777e))))))
            .child(note("Переключатели автоматического пропуска и следующей серии ещё не перенесены в новый GPUI-плеер."));
        let sync_status = if self.browse.syncing {
            "Обновление каталога…".to_string()
        } else if self.browse.catalog_status.error.is_some() {
            "Не удалось обновить каталог".to_string()
        } else if let Some(rev) = self.browse.catalog_status.revision {
            format!("Каталог обновлён · ревизия {rev}")
        } else {
            "Локальная копия каталога ещё не загружена".to_string()
        };
        let catalog=div().flex().flex_col().gap(px(10.))
            .child(div().flex().items_center().gap(px(10.)).child(note(sync_status).flex_1())
                .child(pill_button("settings-refresh","Обновить",false,!self.browse.syncing,cx,|a,_,cx|a.screens.refresh("refresh",cx))))
            .child(note("Локальная копия позволяет искать и открывать карточки без сети. Обновите каталог, чтобы увидеть новые тайтлы и серии."))
            .child(div().flex().items_center().gap(px(10.))
                .child(note(format!("Сведения о каталоге · {:.1} MB",self.browse.catalog_status.size_bytes as f64/MIB as f64)).flex_1())
                .child(pill_button("settings-restore","Восстановить",false,!self.browse.syncing,cx,|a,_,cx|a.screens.refresh("restore",cx))));
        let cache=div().flex().flex_col().gap(px(8.))
            .child(div().flex().items_center().gap(px(12.))
                .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(15.)).child("Изображения"))
                .child(note(stats.map(|s|format!("{:.1} MB · Файлов {}",s.size_bytes as f64/MIB as f64,s.file_count)).unwrap_or_else(||"Статистика пока не измерена".into())).flex_1())
                .child(pill_button("cache-clear","Очистить",false,!self.preferences.cache_busy && stats.is_some_and(|s|s.file_count>0),cx,|a,_,cx|{a.screens.preferences.confirm_cache_clear=true;cx.notify();})))
            .child(note("Постеры и превью серий сохраняются на диске, чтобы быстрее открываться. После очистки они загрузятся заново при просмотре каталога."))
            .child(div().flex().items_center().gap(px(4.)).child(div().text_size(px(BODY)).flex_1().child("Лимит кэша изображений"))
                .children(CACHE_LIMITS.into_iter().map(|limit|pill_button(format!("cache-limit-{limit}"),if limit==1024*MIB {"1 GB".into()}else{format!("{} MB",limit/MIB)},self.preferences.cache_limit==limit,!self.preferences.cache_busy,cx,move|a,_,cx|a.screens.set_cache_limit(limit,cx)))))
            .children(self.preferences.confirm_cache_clear.then(||div().flex().flex_col().gap_2()
                .child(note("Удалить сохранённые изображения из кэша?"))
                .child(div().flex().items_center().gap_2()
                    .child(pill_button("cache-confirm","Да, очистить",true,true,cx,|a,_,cx|{a.screens.preferences.confirm_cache_clear=false;a.screens.preferences.settings_notice=None;a.screens.update_cache_settings(Some(true),cx);}))
                    .child(pill_button("cache-cancel","Отмена",false,true,cx,|a,_,cx|{a.screens.preferences.confirm_cache_clear=false;cx.notify();})))))
            .children(self.preferences.cache_busy.then(||note("Выполняется операция с кэшем…")))
            .children(self.preferences.settings_notice.as_ref().map(|s|note(s.clone())))
            .child(pill_button("cache-size","Проверить размер",false,!self.preferences.cache_busy,cx,|a,_,cx|a.screens.update_cache_settings(None,cx)));
        div().flex().flex_col().gap(px(25.)).max_w(px(768.)).pt(px(52.))
            .child(div().font_weight(gpui::FontWeight::BOLD).text_size(px(PAGE_TITLE)).child("Настройки"))
            .child(div().h(px(1.)))
            .child(Self::settings_section("Профиль","M12 2a10 10 0 1 0 0 20a10 10 0 0 0 0-20M12 6a3 3 0 1 0 0 6a3 3 0 0 0 0-6M6 19a6 6 0 0 1 12 0",profile))
            .child(Self::section_separator())
            .child(Self::settings_section("Плеер","M3 4h18v16H3z M10 8l6 4-6 4z",player))
            .child(Self::section_separator())
            .child(Self::settings_section("Каталог","M4 3v18M8 3v18M12 4l4 16M17 3l3 17",catalog))
            .child(Self::section_separator())
            .child(Self::settings_section("Кэш","M5 5h14l3 7v7H2v-7zM2 12h20M6 16h2",cache))
            .child(Self::section_separator())
            .child(Self::settings_section("Язык","M4 5h12M10 3v2c0 6-3 9-6 10M6 8c1 3 4 5 7 6M14 20l4-10 4 10M15 17h6",note("Русский. Переключение языка пока не перенесено.")))
            .child(Self::section_separator())
            .child(Self::settings_section("Ваши данные","M3 4h12l5 5v11H3zM15 4v5h5",note("Отдельный профиль GPUI. Локальная библиотека, каталог и изображения хранятся только в его каталоге данных.")))
    }
}
