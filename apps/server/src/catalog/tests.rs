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

fn synthetic(
    id: &str,
    title: &str,
    shiki: Option<&str>,
    kp: Option<&str>,
    year: i64,
    format: &str,
) -> Value {
    json!({"id":id,"provider":if id.starts_with("serial") {KODIK} else {ANI},"shikimori_id":shiki,"kinopoisk_id":kp,
        "year":year,"title_ru":title,"format":format,"genres":[],"available":true})
}

#[test]
fn separates_remakes_and_conflicting_ids_and_preserves_reviewed_links() {
    let a = synthetic("12", "Название", Some("42"), None, 2016, "TV");
    let mut other = a.clone();
    other["id"] = json!("13");
    other["year"] = json!(2017);
    let mut k1 = a.clone();
    k1["provider"] = json!(KODIK);
    k1["id"] = json!("serial-1");
    let mut k2 = k1.clone();
    k2["id"] = json!("serial-2");
    k2["year"] = json!(2017);
    k2["shikimori_id"] = json!("43");
    let mut remake = k1.clone();
    remake["id"] = json!("serial-3");
    remake["shikimori_id"] = json!("44");
    let reviewed = synthetic("8753", "Название", Some("42"), None, 2016, "TV");
    let grouped = super::identity::groups(vec![a, other, k1, k2, remake, reviewed]);
    assert_eq!(grouped.len(), 4);
    assert_eq!(grouped["s:43"].len(), 2);
    assert_eq!(grouped["s:43"][0]["shikimori_id"], "43");
    assert!(grouped.contains_key("anilibria:8753"));
}

#[test]
fn missing_ids_require_compatible_year_format_and_season_or_explicit_kinopoisk() {
    let mut a = synthetic("12", "Название", None, None, 2020, "TV");
    a["season"] = json!("Winter");
    let movie = synthetic("serial-1", "Название", Some("43"), None, 2020, "MOVIE");
    let mut tv = synthetic("serial-2", "Название", Some("42"), None, 2020, "TV");
    tv["season"] = json!("Summer");
    let k1 = synthetic("serial-3", "Другое", None, Some("55"), 2019, "TV");
    let k2 = synthetic("serial-4", "Вариант", None, Some("55"), 2019, "TV");
    let grouped = super::identity::groups(vec![a, movie, tv, k1, k2]);
    assert_eq!(grouped.len(), 4);
    assert_eq!(grouped["k:55"].len(), 2);
    assert_eq!(grouped["s:42"].len(), 1);
}

#[tokio::test]
async fn exposes_both_ids_when_preexisting_groups_merge() {
    let db = db().await;
    let mut ani_row = ani();
    ani_row["shikimori"] = Value::Null;
    ani_row["name"]["main"] = json!("Другой релиз");
    ani_import(&db, ani_row, 1).await;
    kodik_import(&db, kodik(), 2).await;
    let separate = object_rows(&db, 2).await;
    let early = &separate.iter().find(|t| t["id"] == "701").unwrap()["title_id"];
    let later = &separate
        .iter()
        .find(|t| t["shikimori_id"] == "901")
        .unwrap()["title_id"];
    ani_import(&db, ani(), 3).await;
    let merged = object_rows(&db, 3).await;
    let title = merged.iter().find(|t| &t["title_id"] == early).unwrap();
    assert!(title["legacy_ids"].as_array().unwrap().contains(later));
    assert!(!merged.iter().any(|t| &t["title_id"] == later));
}

#[tokio::test]
async fn expired_initial_cursor_restarts_full_and_warm_database_preserves_schedule() {
    let db = db().await;
    let mut page = kodik();
    page["next_page"] = json!("https://example.test/?next=oldcursor");
    kodik_import(&db, page, 1).await;
    storage::postpone(&db, KODIK, true, 0).await.unwrap();
    let restarted = begin_pass(&db, KODIK, 2).await.unwrap();
    assert!(restarted.full && restarted.cursor.is_empty() && restarted.watermark.is_none());
    kodik_import(&db, kodik(), 3).await;
    let due = sqlx::query_scalar::<_, i64>("SELECT due FROM collector_state WHERE source='kodik'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!((423..=783).contains(&due));
    storage::initialize(&db).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT due FROM collector_state WHERE source='kodik'")
            .fetch_one(&db)
            .await
            .unwrap(),
        due
    );
    assert_eq!(object_rows(&db, 1).await.len(), 2);
}

#[tokio::test]
async fn provider_backoff_includes_pending_detail_queue() {
    let db = db().await;
    ani_import(&db, ani(), 1).await;
    sqlx::query("UPDATE collector_material SET detail_due=1 WHERE source='anilibria'")
        .execute(&db)
        .await
        .unwrap();
    storage::postpone(&db, ANI, false, 1200).await.unwrap();
    let (due,details)=sqlx::query_as::<_,(i64,i64)>("SELECT due,detail_due FROM collector_state JOIN collector_material USING(source) WHERE source='anilibria'").fetch_one(&db).await.unwrap();
    assert_eq!(details, due);
    assert!(due >= Utc::now().timestamp() + 1199);
}

#[tokio::test]
async fn completeness_report_matches_fixture_materials_and_episodes() {
    let db = db().await;
    kodik_import(&db, kodik(), 1).await;
    ani_import(&db, ani(), 2).await;
    let counts = sqlx::query_as::<_, (String, i64, i64, i64, i64, i64, i64, i64)>(include_str!(
        "report.sql"
    ))
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        counts,
        vec![
            ("anilibria".into(), 1, 0, 2, 2, 1, 0, 0),
            ("kodik".into(), 3, 2, 3, 2, 3, 2, 0)
        ]
    );
}
