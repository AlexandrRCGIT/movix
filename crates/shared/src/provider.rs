use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchFilter {
    pub query: Option<String>,
    pub genres: Vec<String>,
    pub year: Option<i32>,
    pub season: Option<String>,
    pub status: Option<String>,
    pub page: Option<u32>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitleSummary {
    pub id: String,
    pub provider: String,
    pub title_ru: String,
    pub title_en: Option<String>,
    pub poster_url: Option<String>,
    pub year: Option<i32>,
    pub season: Option<String>,
    pub status: Option<String>,
    pub episodes_count: Option<u32>,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitleDetails {
    pub banner_url: Option<String>,
    pub summary: TitleSummary,
    pub description: Option<String>,
    pub age_rating: Option<String>,
    pub type_label: Option<String>,
    pub shikimori_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkipTimestamps {
    pub opening_start: Option<f64>,
    pub opening_end: Option<f64>,
    pub ending_start: Option<f64>,
    pub ending_end: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    pub id: String,
    pub number: u32,
    pub name: Option<String>,
    pub preview_url: Option<String>,
    pub duration_sec: Option<f64>,
    pub skips: Option<SkipTimestamps>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    Hls,
    Mp4,
    Torrent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSource {
    pub kind: StreamKind,
    pub quality: String,
    pub url: String,
    pub label: Option<String>,
}
