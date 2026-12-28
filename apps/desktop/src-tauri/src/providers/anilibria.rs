use async_trait::async_trait;
use movex_shared::{
    Episode, SearchFilter, SkipTimestamps, StreamKind, StreamSource, TitleDetails, TitleSummary,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct TorrentReleaseDto {
    pub id: u64,
    pub label: String,
    pub magnet: String,
    pub size: u64,
    pub seeders: u32,
    pub quality: String,
    pub codec: String,
    pub description: Option<String>,
}

use super::AnimeProvider;

const API_BASE: &str = "https://aniliberty.top/api/v1";
const CDN_BASE: &str = "https://aniliberty.top";

pub struct AniLibriaProvider {
    client: Client,
    recent: tokio::sync::Mutex<Option<(String, std::time::Instant, ApiRelease)>>,
}

#[derive(Serialize)]
pub struct DiscoveryItem {
    #[serde(flatten)]
    summary: TitleSummary,
    backdrop: Option<String>,
    format: Option<String>,
    synopsis: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ReleasePage {
    data: Vec<ApiRelease>,
    meta: PageMeta,
}

#[derive(Clone, Deserialize)]
struct PageMeta {
    pagination: Pagination,
}

#[derive(Clone, Deserialize)]
struct Pagination {
    total_pages: u32,
    total: u32,
}

impl AniLibriaProvider {
    pub async fn discovery(&self, page: u32) -> Result<serde_json::Value, String> {
        let url = if page == 0 {
            format!("{API_BASE}/anime/releases/latest?limit=50")
        } else {
            format!("{API_BASE}/anime/catalog/releases?limit=50&page={page}")
        };
        let response = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?;
        let (items, pages, total) = if page == 0 {
            (
                response
                    .json::<Vec<ApiRelease>>()
                    .await
                    .map_err(|e| e.to_string())?,
                0,
                0,
            )
        } else {
            let result: ReleasePage = response.json().await.map_err(|e| e.to_string())?;
            (
                result.data,
                result.meta.pagination.total_pages,
                result.meta.pagination.total,
            )
        };
        let titles: Vec<_> = items
            .into_iter()
            .map(|mut r| {
                let format = r.release_type.take().and_then(|v| v.value);
                let backdrop = r
                    .latest_episode
                    .take()
                    .and_then(|e| e.preview)
                    .and_then(|p| Self::resolve_asset(p.optimized.and_then(|o| o.src).or(p.src)));
                let synopsis = if page == 0 {
                    r.description.take()
                } else {
                    None
                };
                DiscoveryItem {
                    summary: Self::map_summary(r),
                    format,
                    backdrop,
                    synopsis,
                }
            })
            .collect();
        Ok(serde_json::json!({"titles": titles, "pages": pages, "total": total}))
    }

    pub fn new() -> Self {
        Self {
            client: Client::builder()
                .user_agent(concat!("AnimeView/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("initialize AniLibria client"),
            recent: Default::default(),
        }
    }

    // Details, streams and torrents are all returned by the same endpoint.
    async fn release(&self, id: &str) -> Result<ApiRelease, String> {
        let mut recent = self.recent.lock().await;
        if let Some((key, fetched, release)) = recent.as_ref() {
            if key == id && fetched.elapsed().as_secs() < 120 {
                return Ok(release.clone());
            }
        }
        let release = self
            .client
            .get(format!("{API_BASE}/anime/releases/{id}"))
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?
            .json::<ApiRelease>()
            .await
            .map_err(|e| e.to_string())?;
        *recent = Some((id.into(), std::time::Instant::now(), release.clone()));
        Ok(release)
    }

    fn resolve_asset(path: Option<String>) -> Option<String> {
        path.map(|u| {
            if u.starts_with("http") {
                u
            } else {
                format!("{CDN_BASE}{u}")
            }
        })
    }

    fn map_summary(r: ApiRelease) -> TitleSummary {
        let poster_path = r.poster.and_then(|p| {
            p.optimized
                .and_then(|o| o.preview.or(o.src))
                .or(p.preview)
                .or(p.src)
        });

        let status = if r.is_ongoing.unwrap_or(false) {
            Some("Онгоинг".to_string())
        } else {
            Some("Завершён".to_string())
        };

        let genres = r
            .genres
            .unwrap_or_default()
            .into_iter()
            .map(|g| g.name)
            .collect();

        TitleSummary {
            id: r.id.to_string(),
            provider: "anilibria".into(),
            title_ru: r.name.main,
            title_en: r.name.english,
            poster_url: Self::resolve_asset(poster_path),
            year: r.year,
            season: r.season.and_then(|s| s.description.or(s.value)),
            status,
            episodes_count: r.episodes_total,
            genres,
        }
    }
}

#[async_trait]
impl AnimeProvider for AniLibriaProvider {
    fn id(&self) -> &'static str {
        "anilibria"
    }

    async fn search(&self, filter: SearchFilter) -> Result<Vec<TitleSummary>, String> {
        let limit = filter.limit.unwrap_or(20);

        let url = if let Some(q) = filter.query.filter(|q| !q.trim().is_empty()) {
            format!(
                "{API_BASE}/app/search/releases?query={}",
                urlencoding_simple(&q)
            )
        } else {
            format!("{API_BASE}/anime/releases/latest?limit={limit}")
        };

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(format!("AniLibria API HTTP {}", resp.status()));
        }

        let releases: Vec<ApiRelease> = resp.json().await.map_err(|e| e.to_string())?;
        Ok(releases.into_iter().map(Self::map_summary).collect())
    }

    async fn title_bundle(&self, id: &str) -> Result<(TitleDetails, Vec<Episode>), String> {
        let mut r = self.release(id).await?;

        let description = r.description.clone();
        let age_rating = r.age_rating.as_ref().and_then(|a| a.label.clone());
        let type_label = r.release_type.as_ref().and_then(|t| t.description.clone());
        let shikimori_id = r
            .shikimori
            .as_ref()
            .and_then(|s| s.id)
            .map(|id| id.to_string());
        let banner_url = r
            .background_covers
            .take()
            .unwrap_or_default()
            .into_iter()
            .find_map(|p| Self::resolve_asset(p.src.or(p.preview)));
        let eps = r.episodes.take();
        let summary = Self::map_summary(r);
        let details = TitleDetails {
            banner_url,
            summary,
            description,
            age_rating,
            type_label,
            shikimori_id,
        };
        let episodes = eps
            .unwrap_or_default()
            .into_iter()
            .map(|ep| {
                let preview_path = ep.preview.and_then(|p| {
                    p.optimized
                        .and_then(|o| o.preview.or(o.src))
                        .or(p.preview)
                        .or(p.src)
                });
                let skips = Some(SkipTimestamps {
                    opening_start: ep.opening.as_ref().and_then(|o| o.start),
                    opening_end: ep.opening.as_ref().and_then(|o| o.stop),
                    ending_start: ep.ending.as_ref().and_then(|e| e.start),
                    ending_end: ep.ending.as_ref().and_then(|e| e.stop),
                });

                Episode {
                    id: ep.id,
                    number: ep.ordinal.round().max(1.0) as u32,
                    name: ep.name,
                    preview_url: Self::resolve_asset(preview_path),
                    duration_sec: ep.duration,
                    skips,
                }
            })
            .collect();

        Ok((details, episodes))
    }

    async fn get_stream_sources(
        &self,
        title_id: &str,
        episode_number: u32,
        episode_id: Option<&str>,
    ) -> Result<Vec<StreamSource>, String> {
        let r = self.release(title_id).await?;

        let mut sources = Vec::new();
        if let Some(ep) = r
            .episodes
            .unwrap_or_default()
            .into_iter()
            .find(|e| match episode_id {
                Some(id) => e.id == id,
                None => (e.ordinal.round().max(1.0) as u32) == episode_number,
            })
        {
            for (quality, url_opt) in [
                ("1080p", ep.hls_1080),
                ("720p", ep.hls_720),
                ("480p", ep.hls_480),
            ] {
                if let Some(u) = url_opt {
                    sources.push(StreamSource {
                        kind: StreamKind::Hls,
                        quality: quality.into(),
                        url: u,
                        label: Some(format!("HLS {quality}")),
                    });
                }
            }
        }

        Ok(sources)
    }
}

impl AniLibriaProvider {
    pub async fn get_torrents(&self, title_id: &str) -> Result<Vec<TorrentReleaseDto>, String> {
        let r = self.release(title_id).await?;

        let torrents = r
            .torrents
            .unwrap_or_default()
            .into_iter()
            .map(|t| TorrentReleaseDto {
                id: t.id,
                label: t.label.unwrap_or_else(|| "Torrent".into()),
                magnet: t.magnet,
                size: t.size.unwrap_or(0),
                seeders: t.seeders.unwrap_or(0),
                quality: t.quality.and_then(|q| q.value).unwrap_or_default(),
                codec: t.codec.and_then(|c| c.label).unwrap_or_default(),
                description: t.description,
            })
            .collect();

        Ok(torrents)
    }
}

fn urlencoding_simple(input: &str) -> String {
    input
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            _ => format!("%{:02X}", b),
        })
        .collect()
}

#[derive(Clone, Deserialize)]
struct ApiRelease {
    latest_episode: Option<LatestEpisode>,
    id: u64,
    name: ApiName,
    year: Option<i32>,
    season: Option<ApiValueDesc>,
    #[serde(rename = "type")]
    release_type: Option<ApiValueDesc>,
    poster: Option<ApiPoster>,
    background_covers: Option<Vec<ApiPoster>>,
    is_ongoing: Option<bool>,
    age_rating: Option<ApiAgeRating>,
    shikimori: Option<ApiShikimori>,
    description: Option<String>,
    episodes_total: Option<u32>,
    genres: Option<Vec<ApiGenre>>,
    episodes: Option<Vec<ApiEpisode>>,
    torrents: Option<Vec<ApiTorrent>>,
}

#[derive(Clone, Deserialize)]
struct LatestEpisode {
    preview: Option<ApiPoster>,
}

#[derive(Clone, Deserialize)]
struct ApiTorrent {
    id: u64,
    label: Option<String>,
    magnet: String,
    size: Option<u64>,
    seeders: Option<u32>,
    quality: Option<ApiValueDesc>,
    codec: Option<ApiCodec>,
    description: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiCodec {
    label: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiName {
    main: String,
    english: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiValueDesc {
    value: Option<String>,
    description: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiAgeRating {
    label: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiShikimori {
    id: Option<u64>,
}

#[derive(Clone, Deserialize)]
struct ApiPoster {
    src: Option<String>,
    preview: Option<String>,
    optimized: Option<ApiPosterOptimized>,
}

#[derive(Clone, Deserialize)]
struct ApiPosterOptimized {
    src: Option<String>,
    preview: Option<String>,
}

#[derive(Clone, Deserialize)]
struct ApiGenre {
    name: String,
}

#[derive(Clone, Deserialize)]
struct ApiEpisode {
    id: String,
    name: Option<String>,
    ordinal: f64,
    opening: Option<ApiSkipRange>,
    ending: Option<ApiSkipRange>,
    preview: Option<ApiPoster>,
    hls_480: Option<String>,
    hls_720: Option<String>,
    hls_1080: Option<String>,
    duration: Option<f64>,
}

#[derive(Clone, Deserialize)]
struct ApiSkipRange {
    start: Option<f64>,
    stop: Option<f64>,
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn catalog_parses_page_and_filter_metadata() {
        let mut page: ReleasePage = serde_json::from_value(serde_json::json!({
            "meta": {"pagination":{"total": 53, "total_pages": 2}},
            "data": [{"id":42, "name":{"main":"Тест"}, "genres":[{"name":"Драма"}],
                "year":2024,"episodes_total":12,"is_ongoing":true,
                "type":{"value":"TV"},"latest_episode":{"preview":{"src":"/frame.jpg"}}}]
        }))
        .unwrap();
        assert_eq!(page.meta.pagination.total_pages, 2);
        let release = page.data.pop().unwrap();
        assert!(release.latest_episode.is_some());
        let title = AniLibriaProvider::map_summary(release);
        assert_eq!(title.genres, ["Драма"]);
        assert_eq!(title.status.as_deref(), Some("Онгоинг"));
        assert_eq!(title.episodes_count, Some(12));
    }

    #[test]
    fn missing_previews_and_genres_do_not_break_results() {
        let release: ApiRelease = serde_json::from_str(r#"{"id":7,"name":{"main":"A"}}"#).unwrap();
        let title = AniLibriaProvider::map_summary(release);
        assert!(title.genres.is_empty());
        assert_eq!(title.poster_url, None);
    }
}
