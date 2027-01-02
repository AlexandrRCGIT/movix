use super::*;
impl Screens {
    pub(super) fn persist_preferences(&mut self, cx: &mut Context<AnimeView>) {
        // Coalesce rapid toggles. Only one writer owns the temporary file.
        if self.preferences.writing {
            self.preferences.dirty = true;
            return;
        }
        self.preferences.writing = true;
        let root = self.root.clone();
        let value = json!({"cache_limit_bytes":self.preferences.cache_limit,"list_mode":self.browse.list_mode});
        let task = runtime().spawn_blocking(move || write_prefs(&root, &value));
        cx.spawn(async move |view, cx| {
            let result = task
                .await
                .unwrap_or_else(|_| Err("Не удалось сохранить настройки".into()));
            let _ = view.update(cx, |app, cx| {
                let screens = &mut app.screens;
                screens.preferences.writing = false;
                if std::mem::take(&mut screens.preferences.dirty) {
                    screens.persist_preferences(cx);
                } else if let Err(message) = result {
                    screens.preferences.settings_notice = Some(message);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn set_cache_limit(&mut self, limit: u64, cx: &mut Context<AnimeView>) {
        if self.preferences.cache_busy
            || limit == self.preferences.cache_limit
            || !CACHE_LIMITS.contains(&limit)
        {
            return;
        }
        self.preferences.cache_limit = limit;
        self.preferences.confirm_cache_clear = false;
        self.cache = Arc::new(ImageCache::new(
            self.root.join("gpui-artwork"),
            limit,
            reqwest::Client::new(),
        ));
        self.preferences.settings_notice = None;
        self.persist_preferences(cx);
        self.update_cache_settings(Some(false), cx);
    }
    pub(super) fn update_cache_settings(&mut self, op: Option<bool>, cx: &mut Context<AnimeView>) {
        if self.preferences.cache_busy {
            return;
        }
        self.preferences.cache_busy = true;
        let cache = self.cache.clone();
        let task = runtime().spawn_blocking(move || {
            let operation = match op {
                Some(true) => cache.clear(),
                Some(false) => {
                    cache.enforce_limit();
                    Ok(())
                }
                None => Ok(()),
            };
            (operation, cache.stats())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                cat.preferences.cache_busy = false;
                match result {
                    Ok((result, stats)) => {
                        if result.is_err() {
                            cat.preferences.settings_notice =
                                Some("Не удалось очистить кэш".into());
                        } else if op == Some(true) {
                            cat.preferences.settings_notice = Some(
                                if stats.file_count == 0 {
                                    "Кэш изображений очищен"
                                } else {
                                    "Часть файлов занята, повторите очистку позднее"
                                }
                                .into(),
                            );
                        }
                        cat.preferences.cache_stats = Some(stats);
                    }
                    Err(_) => {
                        cat.preferences.settings_notice =
                            Some("Не удалось прочитать состояние кэша".into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
