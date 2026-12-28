use std::time::Duration;

use chrono::Utc;
use futures_util::{stream, StreamExt, TryStreamExt};
use rand::Rng;
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tokio::time::sleep;

use super::{
    next_cursor,
    normalize::{enrich, episode_availability, normalize, player_path},
    storage::{self, Material, Page, Pass},
    Result, ANI, KODIK,
};
use crate::routes::kodik::KodikState;

#[derive(Debug, thiserror::Error)]
pub(super) enum FetchError {
    #[error("provider authorization failed")]
    Authorization,
    #[error("expired provider cursor")]
    Cursor,
    #[error("temporarily unavailable (HTTP {0})")]
    Temporary(u16, Option<u64>),
    #[error("network failure")]
    Network,
    #[error("invalid provider response")]
    Invalid,
}

fn retry_after(value: &reqwest::header::HeaderValue) -> Option<u64> {
    let v = value.to_str().ok()?;
    v.parse().ok().or_else(|| {
        chrono::DateTime::parse_from_rfc2822(v)
            .ok()
            .map(|t| (t.timestamp() - Utc::now().timestamp()).max(0) as u64)
    })
}

async fn get(req: RequestBuilder, cursor: bool) -> std::result::Result<Value, FetchError> {
    let mut res = req
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| FetchError::Network)?;
    let status = res.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(FetchError::Authorization);
    }
    if cursor
        && matches!(
            status,
            StatusCode::GONE | StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND
        )
    {
        return Err(FetchError::Cursor);
    }
    if !status.is_success() {
        return Err(FetchError::Temporary(
            status.as_u16(),
            res.headers().get("retry-after").and_then(retry_after),
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| FetchError::Network)? {
        if bytes.len() + chunk.len() > 64 * 1024 * 1024 {
            return Err(FetchError::Invalid);
        }
        bytes.extend(chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| FetchError::Invalid)?;
    if let Some(error) = value.get("error").filter(|e| !e.is_null() && e != &false) {
        let reason = error.to_string().to_lowercase();
        return Err(
            if ["token", "auth", "access denied", "токен", "доступ"]
                .iter()
                .any(|k| reason.contains(k))
            {
                FetchError::Authorization
            } else if cursor
                && ["cursor", "next", "page", "страниц"]
                    .iter()
                    .any(|k| reason.contains(k))
            {
                FetchError::Cursor
            } else {
                FetchError::Invalid
            },
        );
    }
    Ok(value)
}

async fn request(req: RequestBuilder, cursor: bool, source: &str) -> Result<Value> {
    for attempt in 0..=2 {
        tracing::debug!(provider = source, attempt, "catalog provider request");
        let err = match get(
            req.try_clone()
                .ok_or("provider request cannot be retried")?,
            cursor,
        )
        .await
        {
            Ok(value) => return Ok(value),
            Err(err) => err,
        };
        let retry = match &err {
            FetchError::Temporary(status, after)
                if *status == 429 || *status == 408 || *status >= 500 =>
            {
                *after
            }
            FetchError::Network => None,
            _ => return Err(err.into()),
        };
        if attempt == 2 || retry.is_some_and(|s| s > 10) {
            return Err(err.into());
        }
        let jitter = rand::thread_rng().gen_range(0..=400);
        let delay = retry.unwrap_or(0).max(3 * (attempt + 1));
        sleep(Duration::from_millis(delay * 1000 + jitter)).await;
    }
    unreachable!()
}

pub(super) fn kodik_page(pass: &Pass, v: &Value) -> Result<Page> {
    let rows = v["results"]
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or("empty or missing Kodik results")?;
    let mut head = pass.head.clone();
    let mut tail = pass.tail.clone();
    let mut done = false;
    let mut previous = tail.clone();
    let mut items = Vec::new();
    for row in rows {
        let stamp = storage::utc(&row["updated_at"])?;
        if previous.as_ref().is_some_and(|last| last < &stamp) {
            return Err("non-descending Kodik timestamps".into());
        }
        previous = Some(stamp.clone());
        if !pass.full && pass.watermark.as_ref().is_some_and(|last| &stamp < last) {
            done = true;
            continue;
        }
        head.get_or_insert_with(|| stamp.clone());
        tail = Some(stamp.clone());
        let mut item = normalize(row, KODIK)?;
        item["updated_at"] = json!(stamp);
        items.push(item.into());
    }
    let next = if done { String::new() } else { next_cursor(v)? };
    if pass.cursor.is_empty() {
        if let Some(link) = rows
            .iter()
            .filter_map(|r| r["link"].as_str())
            .find(|s| player_path(s).is_some())
        {
            crate::providers::observe_player(link);
        }
    }
    Ok(Page {
        rows: items,
        next,
        head,
        tail,
        feed: None,
    })
}

fn ani_base() -> String {
    #[cfg(test)]
    if let Ok(value) = std::env::var("MOVEX_TEST_ANI_BASE") {
        return value;
    }
    "https://aniliberty.top/api/v1/anime".into()
}

async fn ani_material(db: &SqlitePool, state: &KodikState, raw: Value) -> Result<Material> {
    let summary = normalize(&raw, ANI)?;
    let id = summary["id"].as_str().ok_or("missing release ID")?;
    let signature = summary.to_string();
    let prior = sqlx::query_as::<_, (String, Option<String>, Option<i64>)>(
        "SELECT data,summary,detail_due FROM collector_material WHERE source='anilibria' AND id=?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    if let Some((old, stamp, due)) = &prior {
        if stamp.as_ref() == Some(&signature) && due.is_none() {
            return Ok(Material {
                data: serde_json::from_str(old)?,
                summary: Some(signature),
                retry_detail: false,
            });
        }
    }
    let mut item: Value = prior
        .map(|(data, _, _)| serde_json::from_str(&data))
        .transpose()?
        .unwrap_or_default();
    let saved_restriction = item.get("available").cloned();
    enrich(&mut item, &summary);
    if !has_restriction(&raw) {
        if let Some(saved) = saved_restriction {
            item["available"] = saved;
        }
    }
    let mut retry_detail = false;
    if summary["available"] != false {
        match detail(state, id, &mut item).await {
            Ok(()) => {}
            Err(e)
                if matches!(
                    e.downcast_ref(),
                    Some(FetchError::Authorization | FetchError::Temporary(429, _))
                ) =>
            {
                return Err(e)
            }
            Err(e) => {
                tracing::warn!(provider=ANI,release_id=id,error=%e,"release detail queued for retry");
                retry_detail = true;
            }
        }
    }
    if item["title_ru"].as_str().is_none_or(str::is_empty) {
        return Err("missing AniLibria title".into());
    }
    Ok(Material {
        data: item,
        summary: Some(signature),
        retry_detail,
    })
}

fn has_restriction(value: &Value) -> bool {
    [
        "is_blocked",
        "blocked",
        "available",
        "is_available",
        "is_blocked_by_geo",
        "is_blocked_by_copyrights",
    ]
    .iter()
    .any(|k| value.get(k).is_some())
}

async fn detail(state: &KodikState, id: &str, item: &mut Value) -> Result<()> {
    // Limit sustained request rate in addition to the two-request concurrency cap.
    sleep(Duration::from_millis(220)).await;
    let detail = match request(
        state.http.get(format!("{}/releases/{id}", ani_base())),
        false,
        ANI,
    )
    .await
    {
        Err(e) if matches!(e.downcast_ref(), Some(FetchError::Temporary(404 | 410, _))) => {
            item["available"] = json!(false);
            return Ok(());
        }
        other => other?,
    };
    let mut patch = normalize(&detail, ANI)?;
    if patch["id"] != id {
        return Err("unexpected AniLibria detail ID".into());
    }
    if !has_restriction(&detail) {
        patch.as_object_mut().unwrap().remove("available");
    }
    if detail.get("blocked_countries").is_none() {
        patch.as_object_mut().unwrap().remove("blocked_countries");
    }
    enrich(item, &patch);
    episode_availability(item);
    Ok(())
}

pub(super) async fn retry_detail(db: &SqlitePool, state: &KodikState) -> Result<()> {
    let now = Utc::now().timestamp();
    let row=sqlx::query_as::<_,(String,String)>("SELECT id,data FROM collector_material WHERE source='anilibria' AND misses<2 AND detail_due<=? ORDER BY detail_due,id LIMIT 1")
        .bind(now).fetch_optional(db).await?;
    let Some((id, data)) = row else {
        return Ok(());
    };
    let mut item: Value = serde_json::from_str(&data)?;
    let result = detail(state, &id, &mut item).await;
    if let Err(e) = &result {
        if matches!(
            e.downcast_ref(),
            Some(FetchError::Authorization | FetchError::Temporary(429, _))
        ) {
            return result;
        }
        tracing::warn!(provider=ANI,release_id=%id,error=%e,"release detail retry deferred");
        sqlx::query("UPDATE collector_material SET detail_due=? WHERE source='anilibria' AND id=?")
            .bind(now + 300)
            .bind(id)
            .execute(db)
            .await?;
        return Ok(());
    }
    crate::media::flush().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let data = item.to_string();
    let changed=sqlx::query("UPDATE collector_material SET data=?,generation=generation+1 WHERE source='anilibria' AND id=? AND data<>?")
        .bind(&data).bind(&id).bind(&data).execute(&mut *tx).await?.rows_affected()>0;
    sqlx::query("UPDATE collector_material SET detail_due=NULL WHERE source='anilibria' AND id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if changed && super::identity::rebuild(&mut tx).await? {
        sqlx::query("UPDATE collector_state SET changed=? WHERE source='anilibria'")
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn ani_page(db: &SqlitePool, state: &KodikState, pass: &Pass) -> Result<Page> {
    let base = ani_base();
    let page_num = if pass.cursor.is_empty() {
        1
    } else {
        pass.cursor.parse::<u64>()?
    };
    let route = if pass.full {
        "catalog/releases"
    } else {
        "releases/latest"
    };
    let req = state
        .http
        .get(format!("{base}/{route}"))
        .query(&[("limit", 50), ("page", page_num)]);
    let page = request(req, false, ANI).await?;
    let rows = page
        .as_array()
        .or_else(|| page["data"].as_array())
        .filter(|r| !r.is_empty())
        .ok_or("empty or missing AniLibria results")?;
    let pages = page["meta"]["pagination"]["total_pages"].as_u64();
    if pass.full && pages.is_none_or(|pages| pages < page_num) {
        return Err("invalid AniLibria pagination".into());
    }
    if page["meta"]["pagination"]["current_page"]
        .as_u64()
        .is_some_and(|p| p != page_num)
    {
        return Err("repeated AniLibria page".into());
    }
    let next = if pages.is_some_and(|n| page_num < n) {
        (page_num + 1).to_string()
    } else {
        String::new()
    };
    // At most two detail requests in flight. Failed pages are replayed from the
    // durable cursor; completed pages and their enrichment survive restarts.
    let items = stream::iter(rows.iter().cloned())
        .map(|r| ani_material(db, state, r))
        .buffered(2)
        .try_collect::<Vec<_>>()
        .await?;
    let feed = (!pass.full && pages.is_none()).then(|| {
        items
            .iter()
            .filter_map(|r| r.data["id"].as_str().map(str::to_owned))
            .collect()
    });
    Ok(Page {
        rows: items,
        next,
        feed,
        head: None,
        tail: None,
    })
}

pub(super) async fn page(db: &SqlitePool, state: &KodikState, pass: &Pass) -> Result<Page> {
    if pass.source == ANI {
        return ani_page(db, state, pass).await;
    }
    let mut req = state
        .http
        .get(format!("{}/list", state.api_origin))
        .query(&[
            (
                "token",
                state.token.as_deref().ok_or(FetchError::Authorization)?,
            ),
            ("types", "anime,anime-serial"),
            ("sort", "updated_at"),
            ("order", "desc"),
            ("limit", "100"),
            ("with_material_data", "true"),
            ("with_episodes_data", "true"),
        ]);
    if !pass.cursor.is_empty() {
        req = req.query(&[("next", &pass.cursor)]);
    }
    let value = request(req, !pass.cursor.is_empty(), KODIK).await?;
    kodik_page(pass, &value)
}
