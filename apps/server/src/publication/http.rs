use super::{
    artifact::{fingerprint, Lines},
    store::{latest, snapshot_path, Store},
};
use anyhow::Result;
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use futures_util::StreamExt;
use movex_shared::catalog::{Header, Manifest, SCHEMA_VERSION};
use rusqlite::{params, types::ValueRef};
use serde::Deserialize;
use std::{fs::File, io, sync::Arc};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::io::ReaderStream;

pub(super) fn routes(store: Arc<Store>) -> Router {
    Router::new()
        .route("/api/v1/catalog/manifest", get(manifest))
        .route(
            "/api/v1/catalog/snapshots/{dataset}/{revision}",
            get(snapshot),
        )
        .route("/api/v1/catalog/changes", get(changes))
        .with_state(store)
}

fn pending() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "60")],
    )
        .into_response()
}

fn failed(e: impl std::fmt::Display) -> Response {
    tracing::error!(error=%e, "catalog artifact unavailable");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

async fn manifest(State(store): State<Arc<Store>>, headers: HeaderMap) -> Response {
    let view = store.view.read().unwrap();
    let Some(m) = view.first() else {
        return pending();
    };
    let etag = format!(r#""{}-{}-{}""#, m.dataset_id, m.revision, m.min_from);
    let unchanged = headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .any(|s| s == "*" || s.strip_prefix("W/").unwrap_or(s) == etag);
    let headers = [
        (header::ETAG, etag.as_str()),
        (header::CACHE_CONTROL, "no-cache"),
    ];
    if unchanged {
        (StatusCode::NOT_MODIFIED, headers).into_response()
    } else {
        (headers, Json(m)).into_response()
    }
}

fn download(
    file: File,
    bytes: u64,
    hash: String,
    permit: Option<OwnedSemaphorePermit>,
) -> Response {
    let stream = ReaderStream::new(tokio::fs::File::from_std(file)).map(move |chunk| {
        // Bound total temporary disk space, including files still downloading.
        let _keep_slot = &permit;
        chunk
    });
    let mut response = Body::from_stream(stream).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, "application/zstd".parse().unwrap());
    headers.insert(header::CONTENT_LENGTH, bytes.into());
    headers.insert("x-content-sha256", hash.parse().unwrap());
    headers.insert(
        header::CACHE_CONTROL,
        "public, max-age=31536000, immutable".parse().unwrap(),
    );
    response
}

async fn snapshot(
    State(store): State<Arc<Store>>,
    Path((dataset, rev)): Path<(String, u64)>,
) -> Response {
    let view = store.view.read().unwrap();
    let Some(current) = view.first() else {
        return pending();
    };
    if current.dataset_id != dataset {
        return StatusCode::CONFLICT.into_response();
    }
    let Some(m) = view.iter().find(|m| m.revision == rev) else {
        return StatusCode::GONE.into_response();
    };
    // Pin the open file while it is still in the active set.
    match File::open(snapshot_path(&store.dir, m)) {
        Ok(f) => download(f, m.snapshot_bytes, m.snapshot_sha256.clone(), None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => StatusCode::GONE.into_response(),
        Err(e) => failed(e),
    }
}

#[derive(Deserialize)]
struct Range {
    dataset_id: String,
    from: u64,
    to: u64,
}

impl Range {
    fn check(&self, current: Option<&Manifest>) -> Option<Response> {
        let Some(m) = current else {
            return Some(pending());
        };
        let status = if self.dataset_id != m.dataset_id {
            StatusCode::CONFLICT
        } else if self.from > self.to {
            StatusCode::BAD_REQUEST
        } else if self.from < m.min_from || self.to > m.revision {
            StatusCode::GONE
        } else {
            return None;
        };
        Some(status.into_response())
    }
}

async fn changes(State(store): State<Arc<Store>>, Query(range): Query<Range>) -> Response {
    if let Some(response) = range.check(store.view.read().unwrap().first()) {
        return response;
    }
    let permit = store.delta_slots.clone().acquire_owned().await.unwrap();
    match tokio::task::spawn_blocking(move || build_changes(&store, range, permit)).await {
        Ok(Ok(response)) => response,
        Ok(Err(e))
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::FileTooLarge) =>
        {
            StatusCode::GONE.into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e),
    }
}

fn build_changes(store: &Store, range: Range, permit: OwnedSemaphorePermit) -> Result<Response> {
    let mut db = store.connect()?;
    let tx = db.transaction()?;
    // Pin the journal and recheck retention in the same SQLite read transaction.
    if let Some(response) = range.check(latest(&tx)?.first()) {
        return Ok(response);
    }
    let bounds = params![range.from, range.to];
    let count = tx.query_row(
        "SELECT COUNT(DISTINCT title_id) FROM journal WHERE revision>? AND revision<=?",
        bounds,
        |r| r.get(0),
    )?;
    let mut file = tempfile::tempfile_in(&store.dir)?;
    let header = Header {
        dataset_id: range.dataset_id,
        schema_version: SCHEMA_VERSION,
        from: Some(range.from),
        to: range.to,
        count,
    };
    let mut lines = Lines::new(&mut file, &header)?;
    let mut stmt = tx.prepare(
        "SELECT changed.title_id,
             (SELECT body FROM journal j WHERE j.title_id=changed.title_id AND j.revision=changed.revision)
         FROM (SELECT title_id,max(revision) AS revision FROM journal
               WHERE revision>? AND revision<=? GROUP BY title_id ORDER BY title_id) changed"
    )?;
    let mut rows = stmt.query(bounds)?;
    while let Some(row) = rows.next()? {
        let body = match row.get_ref(1)? {
            ValueRef::Null => None,
            body => Some(body.as_str()?),
        };
        lines.write(row.get_ref(0)?.as_str()?, body)?;
    }
    lines.finish()?;
    let (len, hash) = fingerprint(&mut file)?;
    Ok(download(file, len, hash, Some(permit)))
}
