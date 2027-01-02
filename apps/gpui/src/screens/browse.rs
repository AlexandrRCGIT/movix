use super::*;
impl Screens {
    pub(super) fn request(&self) -> Value {
        let mut weights = std::collections::BTreeMap::new();
        if self.browse.sort == 5 {
            for record in list(&self.profile.profile_data["records"]) {
                for genre in list(&record["summary"]["genres"])
                    .iter()
                    .filter_map(Value::as_str)
                {
                    *weights.entry(genre).or_insert(0_u32) +=
                        if record["favorite"] == true { 2 } else { 1 };
                }
            }
        }
        json!({
            "query":self.browse.query.trim(), "weights":weights,
            "offset":self.browse.offset, "limit":SIZE,
            "filters":{
                "genres":self.browse.filters.genres,"source":self.browse.filters.source,
                "status":self.browse.filters.status,"era":self.browse.filters.era,
                "length":self.browse.filters.length,"rating":self.browse.filters.rating,"sort":self.browse.sort
            }
        })
    }
    pub(super) fn fetch(&mut self, cx: &mut Context<AnimeView>) {
        self.browse.revision += 1;
        let revision = self.browse.revision;
        self.browse.loading = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let request = self.request();
        let task = runtime().spawn(async move {
            service::catalog_page(root, server, request)
                .await
                .map(CatalogPage::from)
        });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Каталог недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                if cat.browse.revision != revision {
                    return;
                }
                cat.browse.loading = false;
                match result {
                    Ok(data) => {
                        cat.browse.page_data = data;
                        cat.browse.feature = 0;
                        cat.fetch_art(cx);
                    }
                    Err(e) => cat.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn refresh(&mut self, mode: &str, cx: &mut Context<AnimeView>) {
        self.fetch(cx);
        if self.browse.syncing {
            return;
        }
        self.browse.syncing = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let mode = mode.to_owned();
        let poll_root = root.clone();
        let poll_server = server.clone();
        let task = runtime().spawn(async move { service::catalog_sync(root, server, mode).await });
        cx.spawn(async move |entity, cx| {
            while !task.is_finished() {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if task.is_finished() {
                    break;
                }
                let status = runtime()
                    .spawn(service::catalog_status(
                        poll_root.clone(),
                        poll_server.clone(),
                    ))
                    .await;
                let Ok(Ok(status)) = status else { continue };
                if entity
                    .update(cx, |a, cx| {
                        let cat = &mut a.screens;
                        let old = &cat.browse.catalog_status;
                        let ready = status.preview_total.is_some() && old.preview_total.is_none();
                        if ready || old.phase != status.phase || old.progress != status.progress {
                            cat.browse.catalog_status = status;
                            if ready {
                                cat.fetch(cx);
                            }
                            if matches!(a.page, Page::Catalog | Page::Settings) {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = task
                .await
                .map_err(|_| "Синхронизация недоступна".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                cat.browse.syncing = false;
                match result {
                    Ok(status) => {
                        cat.browse.catalog_status = status;
                        cat.fetch(cx);
                    }
                    Err(e) => cat.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

// Event handlers keep shared title references. Deep copies are only needed
// when opening a title, not on every keystroke or image completion.
#[derive(Default)]
pub(super) struct CatalogPage {
    pub(super) titles: Vec<Arc<Value>>,
    pub(super) featured: Vec<Arc<Value>>,
    pub(super) facets: Value,
}

impl From<Value> for CatalogPage {
    fn from(mut data: Value) -> Self {
        let mut take_rows = |key: &str| match data.get_mut(key).map(Value::take) {
            Some(Value::Array(rows)) => rows.into_iter().map(Arc::new).collect(),
            _ => Vec::new(),
        };
        Self {
            titles: take_rows("titles"),
            featured: take_rows("featured"),
            facets: data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_separates_rows_from_facets() {
        let page =
            CatalogPage::from(json!({"total":23,"titles":[{"id":"a"}],"featured":[{"id":"b"}]}));
        assert_eq!(page.titles[0]["id"], "a");
        assert_eq!(page.featured[0]["id"], "b");
        assert_eq!(page.facets["total"], 23);
        assert!(page.facets["titles"].is_null());
        assert!(CatalogPage::from(Value::Null).titles.is_empty());
    }
}
