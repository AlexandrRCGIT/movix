use super::*;
impl Screens {
    pub(super) fn resume_at(&self, title: &Value, episode: &Episode) -> f64 {
        let record = self.record(s(&title["id"]));
        let key = format!("episode:{}:{}", episode.season, episode.label);
        let mut p = &record[&key];
        if p.is_null() {
            p = &record["progress"];
        }
        let voice = if episode.provider == "kodik" {
            episode.release.as_str()
        } else {
            "anilibria"
        };
        if p["watched"] == true
            || n(&p["episode"]) != episode.label
            || n(&p["season"]) != episode.season
            || p["provider"] != episode.provider
            || p["voice"] != voice
            || n(&p["release_id"]) != episode.release
            || n(&p["episode_id"]) != episode.id
        {
            return 0.;
        }
        p["position_sec"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.)
            .unwrap_or(0.)
    }
    pub fn player_title(&self) -> Option<String> {
        self.playing.as_ref().map(|(title, episode)| {
            format!(
                "{} · Сезон {} · Серия {}",
                name(title),
                episode.season,
                episode.label
            )
        })
    }
    pub fn clear_playing(&mut self) {
        self.playing = None;
    }
    pub fn checkpoint_progress(
        &mut self,
        position: f64,
        duration: f64,
        cx: &mut Context<AnimeView>,
    ) {
        // Do not grow the account queue while a network sync is in flight.
        if self.profile.account_busy {
            return;
        }
        if let Some((t, e)) = self.playing.clone() {
            self.write_progress(t, e, position, duration, cx);
        }
    }
    pub fn save_progress(&mut self, position: f64, duration: f64, cx: &mut Context<AnimeView>) {
        if let Some((title, episode)) = self.playing.take() {
            self.write_progress(title, episode, position, duration, cx);
        }
    }
    pub(super) fn write_progress(
        &mut self,
        title: Value,
        episode: Episode,
        position: f64,
        duration: f64,
        cx: &mut Context<AnimeView>,
    ) {
        if !duration.is_finite() || duration <= 0. || !position.is_finite() || position <= 0. {
            return;
        }
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        let watched = position >= duration * 0.9;
        let voice = if episode.provider == "kodik" {
            episode.release.clone()
        } else {
            "anilibria".into()
        };
        let progress = json!({"provider":episode.provider,"voice":voice,"release_id":episode.release,"episode_id":episode.id,"season":episode.season,"episode":episode.label,"position_sec":position.clamp(0.,duration),"duration_sec":duration,"watched":watched,
          "updated_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()});
        let mut patch = json!({"summary":compact(&title),"progress":progress,"watched":watched});
        if episode.season.parse::<u32>().is_ok() && episode.label.parse::<u32>().is_ok() {
            patch[format!("episode:{}:{}", episode.season, episode.label)] = progress;
        }
        self.profile(Action::Change { id, patch }, cx);
    }
}
