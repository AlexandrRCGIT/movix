use super::{
    http::routes,
    store::{snapshot_path, Store},
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    response::Response,
    Router,
};
use chrono::{Duration, Utc};
use movex_shared::catalog::{Header, Manifest, Operation};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, sync::Arc};
use tempfile::tempdir;
use tower::ServiceExt;

const MANIFEST: &str = "/api/v1/catalog/manifest";

fn titles(items: &[(&str, i64)]) -> Vec<String> {
    items
        .iter()
        .map(|(id, ep)| {
            json!({"title_id":id,"episodes_count":ep,"sources":[{"material_id":"a","episode":ep}]})
                .to_string()
        })
        .collect()
}
async fn get(app: &Router, path: &str, tag: Option<&str>) -> Response {
    let mut req = Request::builder().uri(path);
    if let Some(tag) = tag {
        req = req.header("If-None-Match", tag);
    }
    app.clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}
async fn body(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap()
        .to_vec()
}
async fn edition(app: &Router) -> Manifest {
    serde_json::from_slice(&body(get(app, MANIFEST, None).await).await).unwrap()
}
fn snapshot(m: &Manifest, rev: u64) -> String {
    format!("/api/v1/catalog/snapshots/{}/{rev}", m.dataset_id)
}
fn delta(m: &Manifest, from: u64, to: u64) -> String {
    format!(
        "/api/v1/catalog/changes?dataset_id={}&from={from}&to={to}",
        m.dataset_id
    )
}
async fn unpack(r: Response) -> (Header, Vec<Operation>, String) {
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "application/zstd");
    let len = r.headers()["content-length"]
        .to_str()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let digest = r.headers()["x-content-sha256"].to_str().unwrap().to_owned();
    let bytes = body(r).await;
    assert_eq!(bytes.len(), len);
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), digest);
    let jsonl = String::from_utf8(zstd::decode_all(bytes.as_slice()).unwrap()).unwrap();
    let mut lines = jsonl.lines();
    let header: Header = serde_json::from_str(lines.next().unwrap()).unwrap();
    let records: Vec<Operation> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(records.len() as u64, header.count);
    (header, records, digest)
}
fn apply(state: &mut BTreeMap<String, Value>, ops: Vec<Operation>) {
    for op in ops {
        match op {
            Operation::Upsert { title_id, title } => {
                assert_eq!(title["title_id"], title_id);
                state.insert(title_id, title);
            }
            Operation::Delete { title_id } => {
                state.remove(&title_id);
            }
        }
    }
}

#[tokio::test]
async fn published_ranges_match_snapshots_and_keep_open_downloads() {
    let dir = tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path().into()).unwrap());
    let app = routes(store.clone());
    for path in [
        MANIFEST,
        "/api/v1/catalog/snapshots/missing/1",
        "/api/v1/catalog/changes?dataset_id=d&from=1&to=2",
    ] {
        let response = get(&app, path, None).await;
        assert_eq!(response.status(), 503);
        assert!(response.headers().contains_key("Retry-After"));
    }
    let initial = titles(&[("b", 5), ("a", 1), ("untouched", 10)]);
    store.publish(&initial, Utc::now()).unwrap();
    let m = edition(&app).await;
    let pinned = get(&app, &snapshot(&m, 1), None).await;
    let res = get(&app, MANIFEST, None).await;
    let tag = res.headers()["etag"].to_str().unwrap();
    let cached = get(&app, MANIFEST, Some(&format!("W/{tag}, \"other\""))).await;
    assert_eq!(cached.status(), 304);
    assert!(body(cached).await.is_empty());
    store.publish(&initial, Utc::now()).unwrap();
    assert_eq!(edition(&app).await, m);
    store
        .publish(&titles(&[("a", 2), ("untouched", 10)]), Utc::now())
        .unwrap();
    assert_eq!(get(&app, &snapshot(&m, 1), None).await.status(), 200);
    let third = titles(&[("c", 1), ("a", 3), ("untouched", 10)]);
    store.publish(&third, Utc::now()).unwrap();
    let m3 = edition(&app).await;
    let third_file = get(&app, &snapshot(&m, 3), None).await;
    assert_eq!(get(&app, &snapshot(&m, 1), None).await.status(), 410);
    assert_eq!(
        get(&app, "/api/v1/catalog/snapshots/wrong/1", None)
            .await
            .status(),
        409
    );
    assert_eq!(
        get(
            &app,
            "/api/v1/catalog/changes?dataset_id=wrong&from=1&to=3",
            None
        )
        .await
        .status(),
        409
    );
    assert_eq!(get(&app, &delta(&m, 3, 1), None).await.status(), 400);
    assert_eq!(get(&app, &delta(&m, 0, 9), None).await.status(), 410);
    store.publish(&titles(&[("a", 4)]), Utc::now()).unwrap();
    let (h, first_ops, hash) = unpack(pinned).await;
    assert_eq!(
        (h.dataset_id, h.from, h.to, h.count, hash),
        (m.dataset_id.clone(), None, 1, 3, m.snapshot_sha256.clone())
    );
    assert!(matches!(&first_ops[0], Operation::Upsert{title_id,..} if title_id == "b"));
    let (h, ops, _) = unpack(get(&app, &delta(&m, 1, 3), None).await).await;
    assert_eq!((h.from, h.to, h.count), (Some(1), 3, 3));
    let mut state = BTreeMap::new();
    apply(&mut state, first_ops);
    apply(&mut state, ops);
    let (_, expected, hash) = unpack(third_file).await;
    assert_eq!(hash, m3.snapshot_sha256);
    let mut full = BTreeMap::new();
    apply(&mut full, expected);
    assert_eq!(state, full);
    assert_eq!(state["a"]["episodes_count"], 3);
    assert!(unpack(get(&app, &delta(&m, 3, 3), None).await)
        .await
        .1
        .is_empty());
}

#[tokio::test]
async fn journal_expiry_prunes_old_objects_and_preserves_warm_recovery() {
    let dir = tempdir().unwrap();
    let now = Utc::now();
    let store = Arc::new(Store::open(dir.path().into()).unwrap());
    let app = routes(store.clone());
    store
        .publish(
            &titles(&[("old", 1), ("stable", 2)]),
            now - Duration::days(32),
        )
        .unwrap();
    store
        .publish(&titles(&[("stable", 2)]), now - Duration::days(31))
        .unwrap();
    store
        .publish(&titles(&[("new", 1), ("stable", 2)]), now)
        .unwrap();
    let m = edition(&app).await;
    assert_eq!(m.min_from, 2);
    assert_eq!(get(&app, &delta(&m, 1, 3), None).await.status(), 410);
    assert_eq!(
        unpack(get(&app, &delta(&m, 2, 3), None).await)
            .await
            .1
            .len(),
        1
    );
    let db = store.connect().unwrap();
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM journal WHERE title_id='old'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
    let file = snapshot_path(dir.path(), &m);
    fs::write(&file, vec![0; m.snapshot_bytes as usize]).unwrap();
    let warm = Arc::new(Store::open(dir.path().into()).unwrap());
    assert_eq!(edition(&routes(warm.clone())).await, m);
    assert_eq!(
        unpack(get(&routes(warm), &snapshot(&m, 3), None).await)
            .await
            .2,
        m.snapshot_sha256
    );
}

#[tokio::test]
async fn failed_transaction_recovers_previous_manifest_then_retries() {
    let dir = tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path().into()).unwrap());
    let app = routes(store.clone());
    store.publish(&titles(&[("a", 1)]), Utc::now()).unwrap();
    let m = edition(&app).await;
    let second = titles(&[("a", 2)]);
    let db = store.connect().unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON edition BEGIN SELECT RAISE(FAIL,'disk failure'); END;").unwrap();
    assert!(store.publish(&second, Utc::now()).is_err());
    assert_eq!(edition(&app).await, m);
    assert!(store
        .publish(&titles(&[("a", 3), ("a", 2)]), Utc::now())
        .is_err());
    db.execute_batch("DROP TRIGGER fail").unwrap();
    let warm = Arc::new(Store::open(dir.path().into()).unwrap());
    let app = routes(warm.clone());
    assert_eq!(edition(&app).await, m);
    assert_eq!(get(&app, &snapshot(&m, 2), None).await.status(), 410);
    warm.publish(&second, Utc::now()).unwrap();
    assert_eq!(edition(&app).await.revision, 2);
    let recovered =
        Arc::new(Store::open_after_restore(dir.path().into(), Some("restore-2")).unwrap());
    let app = routes(recovered.clone());
    assert_eq!(get(&app, MANIFEST, None).await.status(), 503);
    recovered.publish(&second, Utc::now()).unwrap();
    let fresh = edition(&app).await;
    assert_ne!(fresh.dataset_id, m.dataset_id);
    assert_eq!(fresh.revision, 1);
    assert_eq!(get(&app, &snapshot(&m, 1), None).await.status(), 409);
    let resumed = Store::open_after_restore(dir.path().into(), Some("restore-2")).unwrap();
    assert_eq!(edition(&routes(Arc::new(resumed))).await, fresh);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hundred_manifest_checks_while_writer_is_busy() {
    let dir = tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path().into()).unwrap());
    store.publish(&titles(&[("a", 1)]), Utc::now()).unwrap();
    let app = routes(store.clone());
    let db = store.connect().unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let publisher = tokio::task::spawn_blocking(move || {
        started.send(()).unwrap();
        store.publish(&titles(&[("a", 2)]), Utc::now()).unwrap();
    });
    waiting.await.unwrap();
    let gate = Arc::new(tokio::sync::Barrier::new(101));
    let mut requests = Vec::new();
    for _ in 0..100 {
        let (app, gate) = (app.clone(), gate.clone());
        requests.push(tokio::spawn(async move {
            gate.wait().await;
            get(&app, MANIFEST, Some("*")).await.status()
        }));
    }
    gate.wait().await;
    for req in requests {
        assert_eq!(req.await.unwrap(), StatusCode::NOT_MODIFIED);
    }
    db.execute_batch("ROLLBACK").unwrap();
    publisher.await.unwrap();
    assert_eq!(edition(&app).await.revision, 2);
}
