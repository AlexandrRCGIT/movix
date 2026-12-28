mod identity;
mod normalize;
mod provider;
mod storage;

use axum::{body::Bytes, extract::State, http::header, response::IntoResponse};
use chrono::Utc;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{Notify, RwLock},
    time::sleep,
};

use crate::routes::kodik::KodikState;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const ANI: &str = "anilibria";
const KODIK: &str = "kodik";

pub(crate) fn next_cursor(page: &Value) -> Result<String> {
    let Some(link) = page.get("next_page").filter(|v| !v.is_null()) else {
        return Ok(String::new());
    };
    let link = link.as_str().ok_or("invalid next_page type")?;
    if link.is_empty() {
        return Ok(String::new());
    }
    let url = reqwest::Url::parse(link).map_err(|_| "invalid Kodik pagination link")?;
    let mut keys = url.query_pairs().filter(|(k, _)| k == "next");
    let (_, value) = keys.next().ok_or("missing Kodik cursor")?;
    if keys.next().is_some()
        || value.is_empty()
        || value.len() > 4096
        || value
            .chars()
            .any(|c| c.is_control() || matches!(c, '?' | '&' | '#' | ':'))
    {
        return Err("invalid Kodik cursor".into());
    }
    Ok(value.into_owned())
}

#[derive(Clone)]
pub struct Catalog(Arc<RwLock<Bytes>>);

impl Default for Catalog {
    fn default() -> Self {
        Self(Arc::new(RwLock::new(Bytes::from_static(
            br#"{"titles":[],"indexing":true,"failed":false}"#,
        ))))
    }
}

impl Catalog {
    pub fn start(state: KodikState) -> Self {
        let catalog = Self::default();
        let cache = catalog.clone();
        tokio::spawn(async move {
            loop {
                match storage::database().await {
                    Ok(db) => {
                        let notify = Arc::new(Notify::new());
                        tokio::spawn(deliver(db.clone(), cache, notify.clone()));
                        tokio::join!(
                            worker(&db, &state, ANI, notify.clone()),
                            worker(&db, &state, KODIK, notify.clone())
                        );
                        break;
                    }
                    Err(e) => {
                        tracing::error!("catalog database unavailable: {e}");
                        sleep(Duration::from_secs(30)).await;
                    }
                }
            }
        });
        catalog
    }
}

async fn collect(db: &SqlitePool, state: &KodikState, source: &'static str) -> Result<()> {
    let mut pass = storage::begin_pass(db, source, Utc::now().timestamp()).await?;
    let started = std::time::Instant::now();
    let mut pages = 0;
    let mut rows = 0;
    loop {
        let page = provider::page(db, state, &pass).await?;
        crate::media::flush().await?;
        pages += 1;
        rows += page.rows.len();
        if storage::commit(db, &mut pass, page, Utc::now().timestamp()).await? {
            tracing::info!(
                provider = source,
                full = pass.full,
                pages,
                materials = rows,
                elapsed_ms = started.elapsed().as_millis(),
                "catalog check complete"
            );
            return Ok(());
        }
        sleep(Duration::from_millis(220)).await;
    }
}

async fn worker(db: &SqlitePool, state: &KodikState, source: &'static str, notify: Arc<Notify>) {
    if source == KODIK && state.token.is_none() {
        tracing::warn!(
            provider = source,
            "catalog task paused until credentials are configured"
        );
        return;
    }
    loop {
        let result = async {
            let due: i64 = sqlx::query_scalar("SELECT due FROM collector_state WHERE source=?")
                .bind(source)
                .fetch_one(db)
                .await?;
            let detail_due=if source==ANI {
                sqlx::query_scalar::<_,Option<i64>>("SELECT min(detail_due) FROM collector_material WHERE source='anilibria' AND misses<2").fetch_one(db).await?
            }else{None};
            let next=detail_due.unwrap_or(due).min(due);
            sleep(Duration::from_secs((next-Utc::now().timestamp()).max(0) as u64)).await;
            if next<due {provider::retry_detail(db,state).await} else {collect(db,state,source).await}
        }
        .await;
        match result {
            Ok(()) => notify.notify_one(),
            Err(e) => {
                tracing::warn!(provider=source,error=%e,"catalog check interrupted");
                let (discard, delay) = match e.downcast_ref::<provider::FetchError>() {
                    Some(provider::FetchError::Authorization) => return,
                    Some(provider::FetchError::Cursor) => (true, 0),
                    Some(provider::FetchError::Temporary(_, after)) => {
                        (false, after.unwrap_or(0).min(i64::MAX as u64) as i64)
                    }
                    Some(provider::FetchError::Network) => (false, 300),
                    _ => (e.downcast_ref::<sqlx::Error>().is_none(), 300),
                };
                let delay = if matches!(e.downcast_ref(), Some(provider::FetchError::Cursor)) {
                    0
                } else {
                    delay.max(300)
                };
                if let Err(e) = storage::postpone(db, source, discard, delay).await {
                    tracing::error!(provider=source,error=%e,"cannot persist catalog retry");
                    sleep(Duration::from_secs(30)).await;
                }
            }
        }
    }
}

fn legacy(titles: &[String]) -> Result<Bytes> {
    let base = std::env::var("MOVEX_PUBLIC_BASE").unwrap_or_else(|_| {
        format!(
            "http://localhost:{}",
            std::env::var("SERVER_PORT").unwrap_or_else(|_| "8080".into())
        )
    });
    let image = |id: &Value, size| {
        id.as_str()
            .map(|id| format!("{}/api/v1/media/{id}/{size}", base.trim_end_matches('/')))
    };
    let legacy: Vec<_> = titles
        .iter()
        .map(|serialized| -> serde_json::Result<Value> {
            let title:Value=serde_json::from_str(serialized)?;
            let mut item = json!({"poster_url":image(&title["poster"],480),
            "backdrop":title["backdrops"].get(0).and_then(|id|image(id,1920)).or_else(||image(&title["preview"],480))});
            for k in [
                "id",
                "provider",
                "title_ru",
                "title_en",
                "year",
                "season",
                "format",
                "synopsis",
                "status",
                "shikimori_id",
                "kinopoisk_id",
                "kodik_id",
                "aliases",
                "variants",
                "episodes_count",
                "genres",
            ] {
                item[k] = title[k].clone();
            }
            Ok(item)
        })
        .collect::<serde_json::Result<_>>()?;
    Ok(Bytes::from(serde_json::to_vec(
        &json!({"titles":legacy,"indexing":false,"failed":false}),
    )?))
}

async fn publish_next(db: &SqlitePool, catalog: &Catalog, restart: bool) -> Result<bool> {
    // Restore the last published edition before draining any pending updates.
    let delivered: i64 =
        sqlx::query_scalar("SELECT coalesce((SELECT seq FROM collector_delivered WHERE id=1),0)")
            .fetch_one(db)
            .await?;
    let seq = if restart && delivered > 0 {
        Some(delivered)
    } else {
        sqlx::query_scalar::<_, i64>(
            "SELECT seq FROM collector_edition WHERE seq>? ORDER BY seq LIMIT 1",
        )
        .bind(delivered)
        .fetch_optional(db)
        .await?
    };
    let Some(seq) = seq else {
        return Ok(false);
    };
    let titles:Vec<String>=sqlx::query_scalar("SELECT body FROM collector_object WHERE since<=? AND (until IS NULL OR until>?) ORDER BY stamp DESC,title")
        .bind(seq).bind(seq).fetch_all(db).await?;
    let legacy_body = legacy(&titles)?;
    if restart && delivered == seq {
        *catalog.0.write().await = legacy_body.clone();
    }
    // A crash can leave the journal one edition ahead of collector_delivered.
    // Restore legacy bytes without rolling a healthy journal back on restart.
    if !(restart && delivered == seq && crate::publication::ready()) {
        crate::publication::publish(&titles).await?;
    }
    *catalog.0.write().await = legacy_body.clone();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("INSERT INTO collector_delivered VALUES(1,?) ON CONFLICT(id) DO UPDATE SET seq=excluded.seq").bind(seq).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM collector_edition WHERE seq<?")
        .bind(seq)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM collector_object WHERE until<=?")
        .bind(seq)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

async fn deliver(db: SqlitePool, catalog: Catalog, notify: Arc<Notify>) {
    let mut restart = true;
    loop {
        match publish_next(&db, &catalog, restart).await {
            Ok(work) => {
                restart = false;
                if !work {
                    notify.notified().await;
                }
            }
            Err(e) => {
                tracing::error!(error=%e,"catalog publication deferred");
                sleep(Duration::from_secs(30)).await;
            }
        }
    }
}

pub async fn get_catalog(State(catalog): State<Catalog>) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/json")],
        catalog.0.read().await.clone(),
    )
}

#[cfg(test)]
mod tests;
