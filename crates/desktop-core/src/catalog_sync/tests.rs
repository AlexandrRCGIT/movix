use super::*;
use axum::{extract::State, response::IntoResponse, routing::get, Json, Router};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

#[derive(Default)]
struct Fixture {
    revision: AtomicU64,
    domain: AtomicU64,
    checks: AtomicU64,
    snapshots: AtomicU64,
    changes: AtomicU64,
}

fn package(to: u64, from: Option<u64>) -> Vec<u8> {
    let header = json!({"dataset_id":"test", "schema_version":1, "from":from,"to":to,"count":1});
    let op = json!({"op":"upsert","title_id":"mx:1","title":{
        "title_id":"mx:1","title_ru":format!("Север {to}"),"genres":["Драма"],
        "sources":[{"provider":"anilibria","material_id":"9","available":true}]
    }});
    zstd::encode_all(format!("{header}\n{op}\n").as_bytes(), 1).unwrap()
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

async fn manifest(
    State(f): State<Arc<Fixture>>,
    headers: header::HeaderMap,
) -> axum::response::Response {
    f.checks.fetch_add(1, SeqCst);
    tokio::time::sleep(Duration::from_millis(10)).await;
    let r = f.revision.load(SeqCst);
    let tag = format!("\"{r}\"");
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|s| s == &tag)
    {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let bytes = package(r, None);
    (
        [(header::ETAG, tag)],
        Json(Manifest {
            dataset_id: "test".into(),
            schema_version: if r == 5 { 2 } else { 1 },
            revision: r,
            min_from: 0,
            published_at: "2026-01-15T16:32:10Z".into(),
            snapshot_bytes: bytes.len() as u64,
            snapshot_sha256: digest(&bytes),
        }),
    )
        .into_response()
}

#[tokio::test]
async fn checks_once_applies_delta_keeps_last_good_copy_and_recovers() {
    let f = Arc::new(Fixture::default());
    f.revision.store(1, SeqCst);
    let app = Router::new()
        .route(
            "/api/v1/providers/config",
            get(|State(f): State<Arc<Fixture>>| async move {
                let n = f.domain.load(SeqCst);
                Json(
                    json!({"version":n,"origins":{"kodik_player":format!("https://p{n}.example")}}),
                )
            }),
        )
        .route("/api/v1/catalog/manifest", get(manifest))
        .route(
            "/api/v1/catalog/snapshots/test/{revision}",
            get(|State(f): State<Arc<Fixture>>| async move {
                f.snapshots.fetch_add(1, SeqCst);
                package(f.revision.load(SeqCst), None)
            }),
        )
        .route(
            "/api/v1/catalog/changes",
            get(|State(f): State<Arc<Fixture>>| async move {
                f.changes.fetch_add(1, SeqCst);
                let r = f.revision.load(SeqCst);
                if r == 4 {
                    return StatusCode::GONE.into_response();
                }
                let bytes = package(r, Some(r - 1));
                let hash = if r == 3 {
                    "0".repeat(64)
                } else {
                    digest(&bytes)
                };
                ([("X-Content-SHA256", hash)], bytes).into_response()
            }),
        )
        .with_state(f.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let tmp = tempfile::tempdir().unwrap();
    let open = || Arc::new(Session::new(tmp.path(), addr.clone()).unwrap());
    let session = open();
    let (a, b) = tokio::join!(session.sync("auto"), session.sync("auto"));
    assert_eq!(a.unwrap().revision, Some(1));
    assert_eq!(b.unwrap().revision, Some(1));
    let session = open();
    assert_eq!(session.sync("auto").await.unwrap().revision, Some(1));
    assert_eq!(f.checks.load(SeqCst), 1);
    f.domain.store(1, SeqCst);
    session.sync("refresh").await.unwrap();
    assert_eq!(session.origin().as_deref(), Some("https://p1.example"));
    assert_eq!(f.snapshots.load(SeqCst), 1);
    f.revision.store(2, SeqCst);
    assert_eq!(session.sync("refresh").await.unwrap().revision, Some(2));
    assert_eq!(f.changes.load(SeqCst), 1);
    f.revision.store(3, SeqCst);
    let failed = session.sync("refresh").await.unwrap();
    assert_eq!(failed.error.as_deref(), Some("invalid"));
    assert_eq!(failed.revision, Some(2));
    assert_eq!(
        catalog_store::title(&session.dir, "mx:1").unwrap()["title_ru"],
        "Север 2"
    );
    session.sync("auto").await.unwrap();
    assert_eq!(f.changes.load(SeqCst), 2);
    f.revision.store(4, SeqCst);
    assert_eq!(session.sync("refresh").await.unwrap().revision, Some(4));
    assert_eq!(f.snapshots.load(SeqCst), 2);
    f.revision.store(5, SeqCst);
    assert_eq!(
        session.sync("refresh").await.unwrap().error.as_deref(),
        Some("upgrade")
    );
    server.abort();
    let offline = open();
    assert_eq!(offline.sync("refresh").await.unwrap().revision, Some(4));
    assert_eq!(offline.origin().as_deref(), Some("https://p1.example"));
    assert_eq!(
        Session::new(tmp.path(), "http://other.example".into())
            .unwrap()
            .status()
            .revision,
        None
    );
}

#[tokio::test]
#[ignore = "requires a populated local MoveX server"]
async fn import_live_catalog() {
    let server = address(&std::env::var("MOVEX_TEST_CATALOG").unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let s = Arc::new(Session::new(dir.path(), server.clone()).unwrap());
    let status = s.sync("restore").await.unwrap();
    assert_eq!(status.error, None);
    let request = json!({"query":"","filters":{"genres":[],"status":0,"era":0,"source":0,"sort":0,"length":0},"weights":{},"offset":0,"limit":100});
    let data = catalog_store::page(&s.dir, &server, request).unwrap();
    let titles = data["titles"].as_array().unwrap();
    assert!(!titles.is_empty());
    for title in titles {
        let detail = catalog_store::title(&s.dir, title["id"].as_str().unwrap()).unwrap();
        assert_eq!(detail["title_id"], title["id"]);
        assert!(!detail["sources"].as_array().unwrap().is_empty());
    }
    println!(
        "revision {:?}, total {}, opened {}, SQLite bytes {}",
        status.revision,
        data["total"],
        titles.len(),
        status.size_bytes
    );
    assert_eq!(s.sync("refresh").await.unwrap().revision, status.revision);
}
