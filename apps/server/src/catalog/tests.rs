use super::*;
use sqlx::sqlite::SqlitePoolOptions;
use storage::{begin_pass, commit, Page};

fn kodik() -> Value {
    serde_json::from_str(include_str!("fixtures/kodik.json")).unwrap()
}
fn ani() -> Value {
    serde_json::from_str(include_str!("fixtures/anilibria.json")).unwrap()
}

async fn db() -> SqlitePool {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    storage::initialize(&db).await.unwrap();
    db
}

async fn object_rows(db: &SqlitePool, revision: i64) -> Vec<Value> {
    sqlx::query_scalar::<_,String>("SELECT body FROM collector_object WHERE since<=? AND (until IS NULL OR until>?) ORDER BY title").bind(revision).bind(revision)
        .fetch_all(db).await.unwrap().iter().map(|s|serde_json::from_str(s).unwrap()).collect()
}
async fn revision(db: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT coalesce(max(seq),0) FROM collector_edition")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn kodik_import(db: &SqlitePool, body: Value, now: i64) {
    let mut pass = begin_pass(db, KODIK, now).await.unwrap();
    let page = provider::kodik_page(&pass, &body).unwrap();
    commit(db, &mut pass, page, now).await.unwrap();
}

async fn ani_import(db: &SqlitePool, release: Value, now: i64) {
    let mut pass = begin_pass(db, ANI, now).await.unwrap();
    let page = Page {
        rows: vec![normalize::normalize(&release, ANI).unwrap().into()],
        next: String::new(),
        feed: None,
        head: None,
        tail: None,
    };
    commit(db, &mut pass, page, now).await.unwrap();
}

#[tokio::test]
async fn resumes_tied_boundary_and_publishes_only_complete_passes() {
    let db = db().await;
    kodik_import(&db, kodik(), 100).await;
    let mut newer = kodik()["results"][0].clone();
    newer["updated_at"] = json!("2026-01-15T16:32:10Z");
    let seed = kodik();
    let first = json!({"results":[newer,seed["results"][1]],"next_page":"https://api.example/list?token=private&next=resume%2B1"});
    let mut pass = begin_pass(&db, KODIK, 900).await.unwrap();
    let page = provider::kodik_page(&pass, &first).unwrap();
    assert!(!commit(&db, &mut pass, page, 900).await.unwrap());
    assert_eq!(revision(&db).await, 1);
    let mut resumed = begin_pass(&db, KODIK, 910).await.unwrap();
    assert_eq!(resumed.cursor, "resume+1");
    assert_eq!(
        resumed.watermark.as_deref(),
        Some("2026-01-15T16:23:15.000000000Z")
    );
    let mut tied = seed["results"][1].clone();
    tied["id"] = json!("serial-new");
    let second =
        json!({"results":[tied,seed["results"][2]],"next_page":"https://api.example/?next=unused"});
    let page = provider::kodik_page(&resumed, &second).unwrap();
    assert!(page.next.is_empty());
    assert_eq!(page.rows.len(), 1);
    assert!(commit(&db, &mut resumed, page, 920).await.unwrap());
    let last = begin_pass(&db, KODIK, 921).await.unwrap();
    assert_eq!(
        last.watermark.as_deref(),
        Some("2026-01-15T16:32:10.000000000Z")
    );
    assert_eq!(revision(&db).await, 2);
    assert!(object_rows(&db, 2)
        .await
        .iter()
        .any(|t| t["sources"].as_array().unwrap().len() == 3));
}

#[tokio::test]
async fn malformed_page_or_cycle_keeps_committed_revision_and_checkpoint() {
    let db = db().await;
    kodik_import(&db, kodik(), 1).await;
    let mut pass = begin_pass(&db, KODIK, 2).await.unwrap();
    let row = kodik()["results"][0].clone();
    for invalid in [
        json!({"results":[]}),
        json!({"results":[{"updated_at":"bad"}]}),
        json!({"results":[row,{"updated_at":"2099-01-01T00:00:00Z"}]}),
    ] {
        assert!(provider::kodik_page(&pass, &invalid).is_err());
    }
    let body = json!({"results":[row],"next_page":"https://example.test/?next=again"});
    let page = provider::kodik_page(&pass, &body).unwrap();
    commit(&db, &mut pass, page, 2).await.unwrap();
    let next = provider::kodik_page(&pass, &body).unwrap();
    assert!(commit(&db, &mut pass, next, 3).await.is_err());
    storage::postpone(&db, KODIK, true, 300).await.unwrap();
    let restarted = begin_pass(&db, KODIK, 4).await.unwrap();
    assert_eq!(restarted.watermark, pass.watermark);
    assert!(restarted.cursor.is_empty());
    assert_eq!(revision(&db).await, 1);
}

#[tokio::test]
async fn changing_player_host_or_query_token_keeps_publication_and_paths() {
    let db = db().await;
    kodik_import(&db, kodik(), 1).await;
    let original = object_rows(&db, 1).await;
    let alternate = serde_json::from_str(
        &kodik()
            .to_string()
            .replace("player-a.example", "player-b.example")
            .replace("token=secret", "token=changed"),
    )
    .unwrap();
    kodik_import(&db, alternate, 2).await;
    assert_eq!(revision(&db).await, 1);
    assert_eq!(original, object_rows(&db, 1).await);
    let serialized = serde_json::to_string(&original).unwrap();
    assert!(!serialized.contains(".example"));
    assert!(!serialized.contains("token="));
    assert!(serialized.contains("/seria/11/x?episode=1"));
    for bad in [
        "//name:pw@p.example/seria/1",
        "/seria//other",
        "/video/x/../y",
        "/video/%2e%2e/serial/x",
        "/seria/x\\a",
        "javascript:bad",
        "/other/x",
    ] {
        assert!(normalize::player_path(bad).is_none(), "{bad}");
    }
}

#[tokio::test]
async fn preserves_identity_on_second_source_and_retires_after_two_full_checks() {
    let db = db().await;
    kodik_import(&db, kodik(), 1).await;
    let initial = object_rows(&db, 1).await;
    let title = initial.iter().find(|t| t["shikimori_id"] == "901").unwrap();
    let title_id = title["title_id"].clone();
    ani_import(&db, ani(), 2).await;
    let combined = object_rows(&db, 2).await;
    let merged = combined.iter().find(|t| t["title_id"] == title_id).unwrap();
    assert_eq!(merged["sources"].as_array().unwrap().len(), 3);
    assert_eq!(merged["id"], "701");
    assert!(merged["legacy_ids"]
        .as_array()
        .unwrap()
        .contains(&json!("kodik:s:901")));
    assert!(!merged.to_string().contains("magnet:"));
    let mut movie_only = kodik();
    movie_only["results"] = json!([movie_only["results"][2]]);
    for n in 3..=4 {
        sqlx::query("UPDATE collector_state SET full_due=0 WHERE source='kodik'")
            .execute(&db)
            .await
            .unwrap();
        kodik_import(&db, movie_only.clone(), n).await;
        assert_eq!(revision(&db).await, if n == 3 { 2 } else { 3 });
    }
    let titles = object_rows(&db, 3).await;
    let remaining = titles.iter().find(|t| t["title_id"] == title_id).unwrap();
    assert_eq!(remaining["sources"].as_array().unwrap().len(), 1);
    let mut blocked = ani();
    blocked["is_blocked_by_copyrights"] = json!(true);
    ani_import(&db, blocked, 5).await;
    assert_eq!(object_rows(&db, 4).await.len(), 1);
    assert_eq!(object_rows(&db, 1).await, initial);
}

#[test]
fn distinguishes_announced_from_available_and_preserves_partial_details() {
    let row = normalize::normalize(&kodik()["results"][0], KODIK).unwrap();
    assert_eq!(row["episodes_count"], 12);
    assert_eq!(row["available_episodes"], 1);
    assert_eq!(row["seasons"][0]["episodes"][1]["available"], false);
    assert_eq!(row["translation"]["id"], 11);
    assert_eq!(row["ratings"][0]["votes"], 35);
    let mut old = normalize::normalize(&ani(), ANI).unwrap();
    let mut patch = ani();
    patch.as_object_mut().unwrap().remove("episodes");
    patch["description"] = json!("Новый текст");
    normalize::enrich(&mut old, &normalize::normalize(&patch, ANI).unwrap());
    assert_eq!(old["seasons"][0]["episodes"][0]["opening"]["start"], 45);
    assert_eq!(old["synopsis"], "Новый текст");
    assert_eq!(old["torrents"][0]["id"], 777);
    assert!(!old.to_string().contains("volatile.example"));
}

#[test]
fn reads_only_opaque_cursor() {
    assert_eq!(
        next_cursor(&json!({"next_page":"https://example.org/list?token=private&next=a%2Bb%3D"}))
            .unwrap(),
        "a+b="
    );
    assert!(next_cursor(&json!({"next_page":"https://example.org/list?token=private"})).is_err());
}
