//! Exercise the real collector and HTTP handlers in an isolated child process.
//! No external API, credentials, developer database or fixed ports required.
use crate::{catalog, providers, routes::kodik::KodikState};
use axum::{routing::get, Json, Router};
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

async fn listen(router: Router) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    origin
}

fn release() -> Value {
    json!({
        "id": 914, "name": {"main":"Северный поезд", "english":"Northbound"},
        "year":2024, "type":{"value":"TV"}, "shikimori":{"id":830045},
        "updated_at":"2026-01-15T16:30:00Z", "fresh_at":"2026-01-15T16:30:00Z",
        "genres":[{"name":"Приключения"}], "description":"Путешествие через тайгу.",
        "episodes_total":12, "is_ongoing":true,
        "episodes":[{"id":"ep-1","ordinal":1,"name":"Станция","duration":1200,
          "hls_720":"https://videos.example/ep1?signature=temporary"}]
    })
}

fn fixtures() -> Router {
    Router::new()
        .route("/list", get(|| async { Json(json!({"total":1,"results":[{
            "id":"serial-93", "title":"Северный поезд", "type":"anime-serial",
            "year":2024,"shikimori_id":"830045","updated_at":"2026-01-15T16:32:10Z",
            "link":"//player.example/serial/93/key", "quality":"720p",
            "translation":{"id":1,"title":"Студия","type":"voice"},
            "material_data":{"anime_kind":"tv","anime_status":"ongoing","episodes_total":12},
            "seasons":{"1":{"link":"//player.example/serial/93/key","episodes":{
                "1":{"link":"//player.example/seria/94/key/720p?token=private","title":"Станция"}
            }}}
        }]})) }))
        .route("/catalog/releases", get(|| async { Json(json!({
            "data":[release()],"meta":{"pagination":{"current_page":1,"total_pages":1,"total":1,"per_page":50}}
        })) }))
        .route("/releases/latest", get(|| async { Json(json!([release()])) }))
        .route("/releases/914", get(|| async { Json(release()) }))
        .layer(axum::middleware::from_fn(|req, next: axum::middleware::Next| async move {
            REQUESTS.fetch_add(1, Ordering::SeqCst);
            next.run(req).await
        }))
}

#[test]
fn local_catalog() {
    if std::env::var_os("MOVEX_SIMULATION_CHILD").is_none() {
        let temp = std::env::temp_dir().join(format!("movex-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&temp).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "simulation::local_catalog", "--nocapture"])
            .env("MOVEX_SIMULATION_CHILD", "1")
            .env("MOVEX_CATALOG_DIR", &temp)
            .current_dir(&temp)
            .status()
            .unwrap();
        std::fs::remove_dir_all(&temp).unwrap();
        assert!(result.success());
        return;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run());
}

async fn run() {
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let api = listen(fixtures()).await;
    std::env::set_var("MOVEX_TEST_ANI_BASE", &api);
    providers::init(None).unwrap();
    let media = crate::media::router().await.unwrap();
    let publications = crate::publication::router().await.unwrap();
    let catalog = catalog::Catalog::start(KodikState {
        http: client.clone(),
        token: Some("fixture".into()),
        api_origin: api,
        player_origin: None,
    });
    let server = listen(
        Router::new()
            .route("/api/catalog", get(catalog::get_catalog))
            .with_state(catalog)
            .merge(media)
            .merge(publications)
            .route("/api/v1/providers/config", get(providers::config)),
    )
    .await;
    let legacy = format!("{server}/api/catalog");
    let config = format!("{server}/api/v1/providers/config");
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let response = client.get(&legacy).send().await.unwrap();
            if let Ok(data) = response.json::<Value>().await {
                let t = &data["titles"][0];
                if t["title_ru"] == "Северный поезд"
                    && t["kodik_id"].is_string()
                    && t["provider"] == "anilibria"
                {
                    assert_eq!(data["titles"].as_array().unwrap().len(), 1);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("collector did not combine both mock sources");
    let response = client.get(&config).send().await.unwrap();
    let etag = response.headers()["etag"].clone();
    assert_eq!(
        response.json::<Value>().await.unwrap()["origins"]["kodik_player"],
        "https://player.example"
    );
    let response = client
        .get(&config)
        .header("If-None-Match", etag)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 304);
    assert!(response.bytes().await.unwrap().is_empty());
    let before = REQUESTS.load(Ordering::SeqCst);
    let manifest = format!("{server}/api/v1/catalog/manifest");
    let response = client.get(&manifest).send().await.unwrap();
    let tag = response.headers()["etag"].clone();
    let version = response
        .json::<movex_shared::catalog::Manifest>()
        .await
        .unwrap();
    let snapshot = client
        .get(format!(
            "{server}/api/v1/catalog/snapshots/{}/{}",
            version.dataset_id, version.revision
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(snapshot.len() as u64, version.snapshot_bytes);
    let jsonl = zstd::decode_all(&snapshot[..]).unwrap();
    let text = std::str::from_utf8(&jsonl).unwrap();
    assert!(text.contains("/seria/94/key/720p"));
    assert!(
        !text.contains("player.example")
            && !text.contains("temporary")
            && !text.contains("private")
    );
    providers::observe_player("//new.example/serial/93/key");
    let response = client
        .get(&manifest)
        .header("If-None-Match", tag)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 304);
    assert!(response.bytes().await.unwrap().is_empty());
    assert_eq!(
        client
            .get(&config)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["origins"]["kodik_player"],
        "https://new.example"
    );
    for _ in 0..100 {
        let body = client
            .get(&legacy)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(body.contains("Северный поезд"));
        assert!(
            !body.contains("player.example")
                && !body.contains("private")
                && !body.contains("temporary")
        );
    }
    assert_eq!(before, REQUESTS.load(Ordering::SeqCst));
}
