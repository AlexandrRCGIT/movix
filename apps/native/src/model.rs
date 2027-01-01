use crate::timeline::{Chapter, Chapters};
use movex_desktop_core::{
    catalog_sync,
    providers::{anilibria::AniLibriaProvider, kodik, AnimeProvider},
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::OnceLock};

pub const PAGE_SIZE: usize = 24;
pub fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn number(v: &Value) -> String {
    v.as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| string(v).to_owned())
}
pub fn clock(t: f64) -> String {
    let t = t.max(0.) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}
pub fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars()
                .take(n.saturating_sub(1))
                .collect::<String>()
                .trim_end()
        )
    } else {
        s.to_owned()
    }
}
pub fn compact(t: &Value) -> Value {
    let mut out = json!({});
    for k in [
        "id",
        "provider",
        "title_ru",
        "title_en",
        "year",
        "season",
        "status",
        "episodes_count",
        "genres",
    ] {
        out[k] = t[k].clone()
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct Filters {
    pub choices: [usize; 6],
    pub genres: Vec<String>,
}
impl Filters {
    pub fn request(&self, query: &str, offset: usize) -> Value {
        let [status, source, era, length, rating, sort] = self.choices;
        json!({"query":query.trim(),"weights":{},"offset":offset,"limit":PAGE_SIZE,
            "filters":{"genres":self.genres,"source":source,"status":status,"era":era,"length":length,"rating":rating,"sort":sort}})
    }
}
#[derive(Clone, Debug, Default)]
pub struct Episode {
    pub chapters: Chapters,
    pub label: String,
    pub preview: String,
    pub duration: f64,
    pub name: String,
    pub season: String,
    pub release: String,
    pub id: String,
    pub path: Option<String>,
    pub provider: String,
    pub voice: String,
}
impl Episode {
    pub fn matches(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        let q = q
            .trim_start_matches("серия ")
            .trim_start_matches("episode ")
            .trim_start_matches('#');
        match q.parse::<u32>() {
            Ok(n) => self.label.parse::<u32>() == Ok(n),
            Err(_) => format!("{} {}", self.label, self.name)
                .to_lowercase()
                .contains(q),
        }
    }
    pub fn resume(&self, record: &Value) -> f64 {
        let mut p = &record[format!("episode:{}:{}", self.season, self.label)];
        if p.is_null() {
            p = &record["progress"];
        }
        if p["watched"] == true
            || number(&p["episode"]) != self.label
            || (!p["season"].is_null() && number(&p["season"]) != self.season)
        {
            0.
        } else {
            p["position_sec"].as_f64().unwrap_or_default()
        }
    }
    pub fn patch(&self, pos: f64, duration: f64) -> Value {
        let watched = duration > 0. && pos >= duration * 0.9;
        let progress = json!({"provider":self.provider,"voice":self.voice,"release_id":self.release,
            "episode_id":self.id,"season":self.season,"episode":self.label,"position_sec":pos,"duration_sec":duration,
            "watched":watched,"updated_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()});
        let mut patch = json!({"progress":progress,"watched":watched});
        if self.label.parse::<u32>().is_ok() && self.season.parse::<u32>().is_ok() {
            patch[format!("episode:{}:{}", self.season, self.label)] = progress
        }
        patch
    }
}
#[derive(Debug, Clone)]
pub struct Track {
    pub title: String,
    pub episodes: Vec<Episode>,
}
pub fn tracks(detail: &Value, server: &str) -> Vec<Track> {
    let mut tracks = vec![];
    for src in list(&detail["sources"])
        .iter()
        .filter(|s| s["available"] == true)
    {
        let provider = string(&src["provider"]);
        if !matches!(provider, "anilibria" | "kodik") {
            continue;
        }
        let release = number(&src["material_id"]);
        let voice = if provider == "kodik" {
            release.clone()
        } else {
            "anilibria".into()
        };
        let title = if provider == "kodik" {
            format!("Kodik · {}", string(&src["translation"]["title"]))
        } else {
            format!("AniLibria · {}", string(&src["title_ru"]))
        };
        let film = string(&src["player"]["path"]);
        if provider == "kodik"
            && list(&src["seasons"]).is_empty()
            && src["player"]["origin_key"] == "kodik_player"
            && film.starts_with("/video/")
            && valid_path(film)
        {
            tracks.push(Track {
                title: title.clone(),
                episodes: vec![Episode {
                    label: "1".into(),
                    season: "1".into(),
                    release: release.clone(),
                    id: release.clone(),
                    path: Some(film.into()),
                    provider: provider.into(),
                    voice: voice.clone(),
                    ..Episode::default()
                }],
            });
        }
        for season in list(&src["seasons"])
            .iter()
            .filter(|s| s["available"] == true)
        {
            let mut episodes = vec![];
            for ep in list(&season["episodes"])
                .iter()
                .filter(|e| e["available"] == true)
            {
                let path = if provider == "kodik" {
                    let path = string(&ep["player"]["path"]);
                    if ep["player"]["origin_key"] != "kodik_player" || !valid_path(path) {
                        continue;
                    }
                    Some(path.into())
                } else {
                    None
                };
                episodes.push(Episode {
                    chapters: catalog_chapters(ep),
                    label: number(&ep["label"]),
                    preview: ep["preview"]
                        .as_str()
                        .or_else(|| ep["screenshots"][0].as_str())
                        .filter(|id| {
                            !id.is_empty()
                                && id
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                        })
                        .map(|id| format!("{server}/api/v1/media/{id}/480"))
                        .unwrap_or_default(),
                    duration: ep["duration"].as_f64().unwrap_or_default(),
                    name: string(&ep["title"]).into(),
                    season: number(&season["label"]),
                    release: release.clone(),
                    id: number(&ep["id"]),
                    provider: provider.into(),
                    voice: voice.clone(),
                    path,
                });
            }
            episodes.sort_by_key(|e| e.label.parse::<u32>().unwrap_or(u32::MAX));
            if !episodes.is_empty() {
                tracks.push(Track {
                    title: title.clone(),
                    episodes,
                })
            }
        }
    }
    tracks
}
fn catalog_chapters(ep: &Value) -> Chapters {
    fn seconds(value: &Value) -> Option<f64> {
        value.as_f64().or_else(|| value.as_str()?.parse().ok())
    }

    let range = |name: &str| {
        let raw = &ep[name];
        let start = seconds(&raw["start"]);
        Chapter::new(
            start,
            seconds(&raw["stop"]).or_else(|| seconds(&raw["end"])),
        )
    };
    Chapters {
        opening: range("opening"),
        ending: range("ending"),
    }
}

fn anilibria() -> &'static AniLibriaProvider {
    static PROVIDER: OnceLock<AniLibriaProvider> = OnceLock::new();
    PROVIDER.get_or_init(AniLibriaProvider::new)
}

pub async fn episode_chapters(ep: Episode) -> Chapters {
    let mut chapters = ep.chapters;
    if ep.provider != "anilibria"
        || ep.release.is_empty()
        || ep.id.is_empty()
        || chapters.complete()
    {
        return chapters;
    }

    let request = anilibria().title_bundle(&ep.release);
    let Ok(Ok((details, episodes))) =
        tokio::time::timeout(std::time::Duration::from_secs(12), request).await
    else {
        return chapters;
    };
    if details.summary.id != ep.release {
        return chapters;
    }
    if let Some(skips) = episodes
        .into_iter()
        .find(|e| e.id == ep.id)
        .and_then(|e| e.skips)
    {
        chapters.opening = chapters
            .opening
            .fill_missing(Chapter::new(skips.opening_start, skips.opening_end));
        chapters.ending = chapters
            .ending
            .fill_missing(Chapter::new(skips.ending_start, skips.ending_end));
    }
    chapters
}

fn valid_path(path: &str) -> bool {
    let raw = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    ["/serial/", "/seria/", "/video/"].iter().any(|prefix| {
        raw.strip_prefix(prefix)
            .is_some_and(|s| !s.is_empty() && !s.starts_with('/'))
    }) && !path.chars().any(|c| c <= ' ' || c == '\\')
        && !raw.split('/').any(|p| matches!(p, "." | ".."))
        && !["%2f", "%5c", "%2e", "%25"].iter().any(|v| raw.contains(v))
}
pub type Streams = Vec<(String, String)>;
/// Some Kodik responses label one playlist as both 720p and 480p.
/// Preserve the requested URL, but only offer its lowest advertised height.
/// Keep signed query strings intact: different URLs may be different renditions.
pub fn distinct_streams(streams: Streams, preferred: &str) -> (Streams, usize) {
    let selected = streams
        .iter()
        .find(|(q, _)| q == preferred)
        .map(|(_, url)| url.clone());
    let mut unique: Streams = Vec::new();
    for (quality, url) in streams {
        if let Some((label, _)) = unique.iter_mut().find(|(_, u)| *u == url) {
            let height = |s: &str| s.strip_suffix('p')?.parse::<u32>().ok();
            if matches!((height(&quality),height(label)),(Some(a),Some(b)) if a<b) {
                *label = quality;
            }
        } else {
            unique.push((quality, url));
        }
    }
    let index = unique
        .iter()
        .position(|(_, url)| Some(url) == selected.as_ref())
        .unwrap_or(0);
    (unique, index)
}

pub async fn resolve(root: PathBuf, server: String, ep: Episode) -> Result<Streams, String> {
    let sources = if let Some(path) = ep.path {
        let origin = catalog_sync::catalog_origin(root, server, false)
            .await?
            .ok_or("source")?;
        let url = reqwest::Url::parse(&origin).map_err(|_| "source")?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !valid_path(&path)
        {
            return Err("source".into());
        }
        kodik::extract_m3u8_sources(&reqwest::Client::new(), &format!("{origin}{path}")).await?
    } else {
        anilibria()
            .get_stream_sources(&ep.release, ep.label.parse().unwrap_or(1), Some(&ep.id))
            .await?
    };
    let result: Streams = sources
        .into_iter()
        .filter(|s| s.url.starts_with("https://") || s.url.starts_with("http://"))
        .map(|s| (s.quality, s.url))
        .collect();
    if result.is_empty() {
        Err("source".into())
    } else {
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_quality_keeps_preferred_stream_and_distinct_urls() {
        let streams = vec![
            ("1080p".into(), "master".into()),
            ("720p".into(), "episode?a".into()),
            ("480p".into(), "episode?a".into()),
            ("360p".into(), "episode?b".into()),
        ];
        for requested in ["720p", "480p"] {
            let (options, index) = distinct_streams(streams.clone(), requested);
            assert_eq!(options.len(), 3);
            assert_eq!(index, 1);
            assert_eq!(options[index].0, "480p");
            assert_eq!(options[2].1, "episode?b");
        }
        let (options, index) = distinct_streams(streams[..2].to_vec(), "720p");
        assert_eq!(options[index].0, "720p");
    }

    #[test]
    fn exact_episode() {
        let episodes: Vec<_> = (1..=12)
            .map(|i| Episode {
                label: i.to_string(),
                ..Episode::default()
            })
            .collect();
        for q in ["7", "#7", "серия 07", "Episode 7"] {
            assert_eq!(episodes.iter().position(|e| e.matches(q)), Some(6));
        }
        assert!(!episodes.iter().any(|e| e.matches("999")));
    }
    #[test]
    fn position_is_scoped() {
        let ep = Episode {
            season: "1".into(),
            label: "2".into(),
            ..Episode::default()
        };
        let mut p = ep.patch(30., 100.);
        p["progress"] = Value::Null;
        assert_eq!(ep.resume(&p), 30.);
        assert_eq!(ep.resume(&ep.patch(95., 100.)), 0.);
    }
    #[test]
    fn only_direct_available_episodes_are_selectable() {
        let card = json!({"sources":[
            {"provider":"anilibria","available":false,"material_id":"a"},
            {"provider":"kodik","material_id":"m","available":true,"translation":{"title":"studio"},
             "seasons":[{"label":"2","available":true,"episodes":[
                {"label":"7","id":"7","available":true,"player":{"origin_key":"kodik_player","path":"/seria/7"}},
                {"label":"8","available":false},{"label":"9","available":true,"player":{"origin_key":"other","path":"/seria/9"}}]}]},
            {"provider":"kodik","material_id":"f","available":true,"player":{"origin_key":"kodik_player","path":"/video/film"}}
        ]});
        let options = tracks(&card, "https://localhost");
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].episodes.len(), 1);
        assert_eq!(options[0].episodes[0].label, "7");
        assert_eq!(options[0].episodes[0].voice, "m");
        assert_eq!(options[1].episodes[0].path.as_deref(), Some("/video/film"));
    }
    #[test]
    fn tracks_keep_chapters_scoped_to_their_source_and_episode() {
        let mut episode = json!({"available":true, "id":"a", "label":"1",
            "opening":{"start":0,"stop":90},"ending":{"start":"1300", "end":"1390"}});
        let mut source = json!({"provider":"anilibria","material_id":"release","available":true,
            "seasons":[{"available":true, "label":"1", "episodes":[episode.clone()]}]});
        episode["opening"] = json!({"start":50, "stop":19});
        episode["ending"] = Value::Null;
        episode["label"] = json!("2");
        source["seasons"][0]["episodes"]
            .as_array_mut()
            .unwrap()
            .push(episode);
        let tracks = tracks(&json!({"sources":[source]}), "");
        let episodes = &tracks[0].episodes;
        assert_eq!(episodes[0].chapters.skip(0., 1450.), Some((true, 90.)));
        assert_eq!(
            episodes[0].chapters.skip(1300., 1450.),
            Some((false, 1390.))
        );
        assert_eq!(episodes[1].chapters, Chapters::default());
    }

    #[test]
    fn library_does_not_store_remote_art_or_sources() {
        let summary = compact(
            &json!({"id":"1","title_ru":"Test","poster_url":"example","sources":["example"]}),
        );
        assert_eq!(summary["title_ru"], "Test");
        assert!(summary.get("poster_url").is_none() && summary.get("sources").is_none());
    }
    #[test]
    fn no_foreign_player() {
        for p in [
            "//another.host",
            "/video/%2e",
            "/serial/../foo",
            "/video/\\a",
        ] {
            assert!(!valid_path(p))
        }
    }
}
