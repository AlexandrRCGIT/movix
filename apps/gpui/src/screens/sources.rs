use super::*;
fn valid_path(path: &str) -> bool {
    let raw = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    ["/serial/", "/seria/", "/video/"].iter().any(|prefix| {
        raw.strip_prefix(prefix)
            .is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
    }) && !path.chars().any(|c| c <= ' ' || c == '\\')
        && !raw.split('/').any(|p| matches!(p, "." | ".."))
        && !["%2f", "%5c", "%2e", "%25"].iter().any(|v| raw.contains(v))
}
#[derive(Clone)]
pub(super) struct Episode {
    pub(super) provider: String,
    pub(super) release: String,
    pub(super) label: String,
    pub(super) id: String,
    pub(super) season: String,
    pub(super) path: Option<String>,
    pub(super) name: String,
    pub(super) voice: String,
    pub(super) preview: String,
    pub(super) duration: f64,
}
pub(super) fn episodes(details: &Value, server: &str) -> Vec<Episode> {
    let mut result = Vec::new();
    for src in list(&details["sources"])
        .iter()
        .filter(|s| s["available"] == true)
    {
        let p = s(&src["provider"]);
        if !matches!(p, "kodik" | "anilibria") {
            continue;
        }
        let release = n(&src["material_id"]);
        let voice = if p == "kodik" {
            s(&src["translation"]["title"])
        } else {
            s(&src["title_ru"])
        };
        for season in list(&src["seasons"])
            .iter()
            .filter(|s| s["available"] == true)
        {
            for ep in list(&season["episodes"])
                .iter()
                .filter(|e| e["available"] == true)
            {
                let path = if p == "kodik" {
                    let path = s(&ep["player"]["path"]);
                    if ep["player"]["origin_key"] != "kodik_player" || !valid_path(path) {
                        continue;
                    }
                    Some(path.to_owned())
                } else {
                    None
                };
                let label = n(&ep["label"]);
                let sl = n(&season["label"]);
                result.push(Episode {
                    provider: p.into(),
                    release: release.clone(),
                    label,
                    id: n(&ep["id"]),
                    season: sl,
                    path,
                    name: s(&ep["title"]).into(),
                    voice: voice.to_owned(),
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
                });
            }
        }
        let film = s(&src["player"]["path"]);
        if p == "kodik"
            && list(&src["seasons"]).is_empty()
            && src["player"]["origin_key"] == "kodik_player"
            && film.starts_with("/video/")
            && valid_path(film)
        {
            result.push(Episode {
                provider: p.into(),
                release: release.clone(),
                label: "1".into(),
                id: release.clone(),
                season: "1".into(),
                path: Some(film.into()),
                name: String::new(),
                voice: voice.to_owned(),
                preview: String::new(),
                duration: 0.,
            });
        }
    }
    result.sort_by_key(|e| {
        (
            e.provider.clone(),
            e.release.clone(),
            e.season.parse::<u32>().unwrap_or(u32::MAX),
            e.label.parse::<u32>().unwrap_or(u32::MAX),
        )
    });
    result
}
pub(super) async fn resolve(
    root: PathBuf,
    server: String,
    ep: Episode,
) -> Result<Vec<(String, String)>, String> {
    let results = if let Some(path) = ep.path {
        let origin = service::catalog_origin(root, server, false)
            .await?
            .ok_or("Источник недоступен")?;
        let url = reqwest::Url::parse(&origin).map_err(|_| "Неверный источник")?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !valid_path(&path)
        {
            return Err("Неверный источник".into());
        }
        kodik::extract_m3u8_sources(&reqwest::Client::new(), &format!("{origin}{path}")).await?
    } else {
        AniLibriaProvider::new()
            .get_stream_sources(&ep.release, ep.label.parse().unwrap_or(1), Some(&ep.id))
            .await?
    };
    let mut streams = Vec::new();
    for r in results {
        if (r.url.starts_with("https://") || r.url.starts_with("http://"))
            && !streams.iter().any(|(_, u): &(String, String)| u == &r.url)
        {
            streams.push((r.quality, r.url));
        }
    }
    if streams.is_empty() {
        Err("Прямой поток недоступен".into())
    } else {
        Ok(streams)
    }
}
