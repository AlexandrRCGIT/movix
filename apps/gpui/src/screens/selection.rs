use super::*;
impl Screens {
    pub fn reset_detail(&mut self) {
        self.title.detail_revision += 1;
        self.title.selected = None;
        self.title.detail = Value::Null;
        self.title.streams.clear();
        self.title.resolving = false;
        self.title.unavailable = None;
        self.title.selected_episode = None;
        self.title.detail_track = 0;
        self.title.detail_offset = 0;
        self.title.episode_query.clear();

        self.title.detail_tracks.clear();
        self.title.resume_requested = false;
    }
    pub(super) fn open(&mut self, title: Value, cx: &mut Context<AnimeView>) {
        self.reset_detail();
        let revision = self.title.detail_revision;
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        self.title.selected = Some(title);
        self.fetch_art(cx);
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move { service::catalog_title(root, server, id).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Карточка недоступна".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                if cat.title.detail_revision != revision {
                    return;
                }
                match result {
                    Ok(data) => {
                        cat.title.detail = data;
                        cat.title.detail_tracks = cat.make_tracks();
                        if cat.title.resume_requested {
                            cat.title.resume_requested = false;
                            if let Some(title) = cat.title.selected.as_ref() {
                                let p = &cat.record(s(&title["id"]))["progress"];
                                let found = cat.title.detail_tracks.iter().enumerate().find_map(
                                    |(i, track)| {
                                        track
                                            .iter()
                                            .find(|e| {
                                                p["provider"] == e.provider
                                                    && n(&p["release_id"]) == e.release
                                                    && n(&p["episode"]) == e.label
                                                    && n(&p["season"]) == e.season
                                            })
                                            .cloned()
                                            .map(|e| (i, e))
                                    },
                                );
                                if let Some((i, episode)) = found {
                                    cat.title.detail_track = i;
                                    cat.select_episode(episode, cx);
                                }
                            }
                        }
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
    pub(super) fn select_episode(&mut self, episode: Episode, cx: &mut Context<AnimeView>) {
        self.title.detail_revision += 1;
        let revision = self.title.detail_revision;
        self.title.resolving = true;
        self.title.streams.clear();
        self.title.unavailable = None;
        self.title.selected_episode = Some(episode.clone());
        self.error = None;
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move { resolve(root, server, episode).await });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Поток недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                if cat.title.detail_revision != revision {
                    return;
                }
                cat.title.resolving = false;
                match result {
                    Ok(streams) => cat.title.streams = streams,
                    Err(_) => {
                        if matches!(a.page, Page::Catalog | Page::Favorites | Page::History) {
                            cat.title.unavailable = Some(cx.focus_handle());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn detail_active(&self) -> bool {
        self.title.selected.is_some()
    }
    pub(super) fn make_tracks(&self) -> Vec<Vec<Episode>> {
        let mut tracks: Vec<Vec<Episode>> = Vec::new();
        for e in episodes(&self.title.detail, &self.server) {
            if let Some(track) = tracks.last_mut().filter(|t| {
                t.first().is_some_and(|first| {
                    first.provider == e.provider
                        && first.release == e.release
                        && first.season == e.season
                })
            }) {
                track.push(e);
            } else {
                tracks.push(vec![e]);
            }
        }
        tracks
    }
    pub(super) fn active_episodes(&self) -> &[Episode] {
        self.title
            .detail_tracks
            .get(self.title.detail_track)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub(super) fn episode_matches(&self, e: &Episode) -> bool {
        let q = self.title.episode_query.trim().to_lowercase();
        q.is_empty() || e.label.to_lowercase().contains(&q) || e.name.to_lowercase().contains(&q)
    }
    pub(super) fn visible_episodes(&self) -> Vec<Episode> {
        self.active_episodes()
            .iter()
            .filter(|e| self.episode_matches(e))
            .skip(self.title.detail_offset)
            .take(SIZE)
            .cloned()
            .collect()
    }
    pub(super) fn change_track(&mut self, track: usize, cx: &mut Context<AnimeView>) {
        self.title.detail_track = track;
        self.title.detail_offset = 0;

        self.title.detail_revision += 1;
        self.title.streams.clear();
        self.title.resolving = false;
        self.title.unavailable = None;
        self.title.selected_episode = None;
        self.fetch_art(cx);
        cx.notify();
    }
}
