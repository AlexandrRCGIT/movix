//! Domain changes are independent of material hashes and catalog revisions.
use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use movex_shared::catalog::{Origins, ProviderConfig};
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

static CONFIG: OnceLock<RwLock<Settings>> = OnceLock::new();

struct Settings {
    path: PathBuf,
    fixed: bool,
    current: Option<ProviderConfig>,
}

fn player_origin(link: &str) -> Option<String> {
    let relative = link
        .strip_prefix("https:")
        .or_else(|| link.strip_prefix("http:"))
        .unwrap_or(link);
    if !relative.starts_with("//") || relative.starts_with("///") || link.contains('\\') {
        return None;
    }
    let url = reqwest::Url::parse(&format!("https:{relative}")).ok()?;
    let host = url.domain()?;
    if !host.contains('.')
        || ["localhost", "internal", "local"].contains(&host.rsplit('.').next()?)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

impl Settings {
    fn open(path: PathBuf, fixed: Option<&str>) -> std::io::Result<Self> {
        let current = match std::fs::read(&path) {
            Ok(data) => Some(serde_json::from_slice::<ProviderConfig>(&data)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let mut settings = Self {
            path,
            fixed: fixed.is_some(),
            current,
        };
        if let Some(origin) = fixed {
            settings.update(
                player_origin(origin)
                    .ok_or_else(|| std::io::Error::other("invalid player domain"))?,
            )?;
        }
        Ok(settings)
    }

    fn update(&mut self, origin: String) -> std::io::Result<()> {
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.origins.kodik_player == origin)
        {
            return Ok(());
        }
        let config = ProviderConfig {
            version: self.current.as_ref().map_or(1, |c| c.version + 1),
            origins: Origins {
                kodik_player: origin,
            },
        };
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&config)?)?;
        std::fs::rename(tmp, &self.path)?;
        self.current = Some(config);
        Ok(())
    }
}

pub fn init(fixed: Option<&str>) -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::var("MOVEX_CATALOG_DIR").unwrap_or_else(|_| ".movex".into()));
    std::fs::create_dir_all(&dir)?;
    let settings = Settings::open(dir.join("providers.json"), fixed)?;
    CONFIG
        .set(RwLock::new(settings))
        .map_err(|_| std::io::Error::other("providers already initialized"))
}

/// Observe only the trusted collector's top-level link, never episode hosts.
pub fn observe_player(link: &str) {
    let Some(lock) = CONFIG.get() else { return };
    let Some(origin) = player_origin(link) else {
        return;
    };
    let mut state = lock.write().unwrap();
    if !state.fixed {
        if let Err(e) = state.update(origin) {
            tracing::warn!("Failed to persist provider configuration: {e}");
        }
    }
}

pub async fn config(headers: HeaderMap) -> Response {
    let current = CONFIG.get().and_then(|c| c.read().unwrap().current.clone());
    let Some(config) = current else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "60")],
        )
            .into_response();
    };
    let etag = format!(
        r#""origins-{}-{}""#,
        config.version, config.origins.kodik_player
    );
    let unchanged = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| {
            s.split(',')
                .any(|t| t.trim().trim_start_matches("W/") == etag)
        });
    if unchanged {
        (StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response()
    } else {
        ([(header::ETAG, etag)], Json(config)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_change_survives_restart_without_catalog() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let mut s = Settings::open(path.clone(), None).unwrap();
        s.update(player_origin("//a.example/video/1?token=private").unwrap())
            .unwrap();
        let s = Settings::open(path.clone(), Some("https://a.example")).unwrap();
        assert_eq!(s.current.unwrap().version, 1);
        let s = Settings::open(path.clone(), Some("https://b.example")).unwrap();
        assert_eq!(s.current.unwrap().version, 2);
        let s = Settings::open(path, None).unwrap();
        assert_eq!(s.current.unwrap().origins.kodik_player, "https://b.example");
        std::fs::remove_dir_all(dir).unwrap();
        for bad in [
            "/video/123",
            "https://user@a.example/",
            "https://127.0.0.1",
            "//app.localhost/",
        ] {
            assert!(player_origin(bad).is_none());
        }
    }
}
