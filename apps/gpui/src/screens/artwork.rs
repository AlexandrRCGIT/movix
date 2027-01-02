use super::*;

pub(super) fn poster(t: &Value) -> &str {
    t["poster_url"]
        .as_str()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| s(&t["backdrop"]))
}
impl Screens {
    pub(super) fn fetch_art(&mut self, cx: &mut Context<AnimeView>) {
        let mut urls = Vec::<String>::new();
        if !self.artwork.art_suspended {
            match self.artwork.art_page {
                Page::Catalog | Page::Favorites | Page::History
                    if self.title.selected.is_some() =>
                {
                    let t = self.title.selected.as_ref().unwrap();
                    for key in ["poster_url", "backdrop"] {
                        if let Some(url) = t[key].as_str() {
                            urls.push(url.to_owned());
                        }
                    }
                    urls.extend(self.visible_episodes().into_iter().map(|ep| ep.preview));
                }
                Page::Catalog => {
                    if let Some(t) = self
                        .browse
                        .page_data
                        .featured
                        .as_slice()
                        .get(self.browse.feature)
                    {
                        urls.push(s(&t["backdrop"]).to_owned());
                        urls.push(poster(t).to_owned());
                    }
                    urls.extend(
                        self.browse
                            .page_data
                            .titles
                            .as_slice()
                            .iter()
                            .map(|t| poster(t).to_owned()),
                    );
                }
                Page::Favorites | Page::History => {
                    let favorites = self.artwork.art_page == Page::Favorites;
                    urls.extend(
                        self.library_records(favorites)
                            .into_iter()
                            .skip(self.library.library_offset)
                            .take(SIZE)
                            .filter_map(|r| {
                                self.library
                                    .saved
                                    .get(s(&r["title_id"]))
                                    .map(|t| poster(t))
                                    .map(str::to_owned)
                            }),
                    );
                }
                _ => (),
            }
        }
        let (urls, wanted) = prioritize(urls, &self.server);
        self.artwork.wanted_images = wanted;
        let wanted = &self.artwork.wanted_images;
        self.artwork.pending_images.retain(|url, (_, task)| {
            let keep = wanted.contains(url);
            if !keep {
                task.abort();
            }
            keep
        });
        self.artwork.images.retain(|url, image| {
            let keep = wanted.contains(url);
            // RenderImage is explicit; don't leave an old decoded atlas entry behind.
            if !keep {
                cx.drop_image(image.image.clone(), None);
            }
            keep
        });
        for url in urls {
            if self.artwork.images.contains_key(&url)
                || self.artwork.pending_images.contains_key(&url)
            {
                continue;
            }
            self.artwork.art_revision += 1;
            let revision = self.artwork.art_revision;
            let cache = self.cache.clone();
            let fetch_url = url.clone();
            let task = runtime().spawn(async move {
                static NETWORK: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
                let network = NETWORK.get_or_init(|| tokio::sync::Semaphore::new(6));
                let mut attempt = 0;
                let (bytes, slot) = loop {
                    let slot = network.acquire().await.ok()?;
                    match cache.get_or_fetch(&fetch_url).await {
                        Ok((bytes, _)) => break (bytes, slot),
                        Err(_) if attempt == 0 => {
                            drop(slot);
                            attempt += 1;
                            tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                        }
                        Err(_) => return None,
                    }
                };
                static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
                let permit = SLOTS
                    .get_or_init(|| tokio::sync::Semaphore::new(2))
                    .acquire()
                    .await
                    .ok()?;
                drop(slot);
                let backdrop = fetch_url.ends_with("/1920");
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                        .with_guessed_format()
                        .ok()?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(3840);
                    limits.max_image_height = Some(3840);
                    limits.max_alloc = Some(64 * 1024 * 1024);
                    reader.limits(limits);
                    let source = reader.decode().ok()?;
                    let (w, h) = if backdrop { (1152, 648) } else { (360, 480) };
                    let mut rgba = if source.width() > w || source.height() > h {
                        source.thumbnail(w, h).to_rgba8()
                    } else {
                        source.to_rgba8()
                    };
                    let tint = artwork_tint(&rgba);
                    // GPUI RenderImage expects BGRA; RgbaImage is only its byte container.
                    for pixel in rgba.pixels_mut() {
                        pixel.0.swap(0, 2);
                    }
                    Some(Artwork {
                        tint,
                        image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                            rgba
                        )])),
                    })
                })
                .await
                .ok()
                .flatten()
            });
            self.artwork
                .pending_images
                .insert(url.clone(), (revision, task.abort_handle()));
            cx.spawn(async move |entity, cx| {
                let result = task.await.ok().flatten();
                let _ = entity.update(cx, |a, cx| {
                    let cat = &mut a.screens;
                    if cat.artwork.pending_images.get(&url).map(|p| p.0) != Some(revision) {
                        return;
                    }
                    cat.artwork.pending_images.remove(&url);
                    if cat.artwork.wanted_images.contains(&url) {
                        if let Some(image) = result {
                            cat.artwork.images.insert(url, image);
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
        }
    }
}

pub(super) struct Artwork {
    pub(super) image: Arc<RenderImage>,
    pub(super) tint: u32,
}
// Preserve viewport order instead of sorting by asset URL.
fn prioritize(mut urls: Vec<String>, server: &str) -> (Vec<String>, HashSet<String>) {
    let prefix = format!("{server}/api/v1/media/");
    let mut wanted = HashSet::new();
    urls.retain(|url| {
        url.starts_with(&prefix) && wanted.len() < SIZE + 2 && wanted.insert(url.clone())
    });
    (urls, wanted)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_posters_use_backdrop() {
        for url in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("cover"),
        ] {
            let item = serde_json::json!({"poster_url":url,"backdrop":"frame"});
            assert_eq!(
                poster(&item),
                if url == "cover" { "cover" } else { "frame" }
            );
        }
    }
    #[test]
    fn priority_and_budget() {
        let url = |i| format!("https://app/api/v1/media/{i}");
        let mut input = vec![url(99), url(99), "https://other/api/v1/media/1".into()];
        input.extend((0..40).map(url));
        let (actual, wanted) = prioritize(input, "https://app");
        assert_eq!(&actual[..3], &[url(99), url(0), url(1)]);
        assert_eq!(actual.len(), 26);
        assert_eq!(wanted.len(), 26);
        assert!(!wanted.contains(&url(25)));
    }
}
