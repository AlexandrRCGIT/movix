use super::*;
use movex_shared::catalog::{Header, SCHEMA_VERSION};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../shared/fixtures/catalog.json")).unwrap()
}

fn package(
    dir: &Path,
    dataset: &str,
    from: Option<u64>,
    to: u64,
    operations: &[Value],
) -> (std::path::PathBuf, Manifest) {
    let mut manifest: Manifest = serde_json::from_value(fixture()["manifest"].clone()).unwrap();
    manifest.dataset_id = dataset.into();
    manifest.min_from = 0;
    manifest.revision = to;
    let header = Header {
        dataset_id: dataset.into(),
        schema_version: SCHEMA_VERSION,
        from,
        to,
        count: operations.len() as u64,
    };
    let mut body = serde_json::to_string(&header).unwrap();
    body.push('\n');
    for operation in operations {
        body.push_str(&operation.to_string());
        body.push('\n');
    }
    let file = dir.join("package.zst");
    fs::write(&file, zstd::encode_all(body.as_bytes(), 1).unwrap()).unwrap();
    (file, manifest)
}

fn load(dir: &Path, from: Option<u64>, to: u64, operations: &[Value]) {
    let (path, manifest) = package(dir, "example", from, to, operations);
    let progress = std::cell::Cell::new(0);
    apply(dir, &path, &manifest, from, |n| {
        assert!(n >= progress.get());
        progress.set(n);
    })
    .unwrap();
    assert_eq!(progress.get(), 100);
}

fn upsert(id: &str, title_ru: &str) -> Value {
    json!({"op":"upsert","title_id":id,"title":{"title_id":id,"title_ru":title_ru,"provider":"anilibria",
        "genres":["Драма"], "aliases":["Лёд"], "year":2015, "status":"Завершён","available_episodes":13,
        "episodes_count":80,"poster":"portrait","backdrops":["landscape"],"synopsis":"Текст",
        "sources":[{"provider":"anilibria","material_id":id}]}})
}

fn request() -> Value {
    json!({"query":"","filters":{"genres":[],"source":0,"status":0,"era":0,"length":0,"sort":0},
        "weights":{},"offset":0,"limit":100})
}

#[test]
fn blank_provider_names_are_repaired_in_snapshots_and_deltas() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut op = upsert("mx:1", "  ");
    op["title"]["aliases"] = json!(["", " ", "Лёд"]);
    op["title"]["title_en"] = json!("Ice");
    load(dir, None, 1, &[op.clone()]);
    let detail = title(dir, "mx:1").unwrap();
    assert_eq!(detail["title_ru"], "Ice");
    assert_eq!(detail["aliases"], json!(["Лёд"]));
    assert_eq!(
        page(dir, "", request()).unwrap()["titles"][0]["title_ru"],
        "Ice"
    );

    op["title"]["title_en"] = json!("");
    load(dir, Some(1), 2, &[op.clone()]);
    assert_eq!(title(dir, "mx:1").unwrap()["title_ru"], "Лёд");
    op["title"]["aliases"] = json!([]);
    load(dir, Some(2), 3, &[op]);
    assert_eq!(title(dir, "mx:1").unwrap()["title_ru"], "mx:1");
}

#[test]
fn shared_wire_delta_requires_current_base_and_removes_deleted_details() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    assert_eq!(state(dir), Ok(None));
    assert_eq!(page(dir, "", request()).unwrap(), query::empty());
    assert_eq!(resolve(dir, "", vec!["42".into()]).unwrap(), json!({}));
    let wire = fixture();
    let (path, manifest) = package(
        dir,
        "example",
        Some(41),
        43,
        wire["operations"].as_array().unwrap(),
    );
    assert!(apply(dir, &path, &manifest, Some(41), |_| {}).is_err());
    assert_eq!(state(dir), Ok(None));
    load(dir, None, 41, &[upsert("42", "Старый")]);
    let (path, manifest) = package(
        dir,
        "example",
        Some(41),
        43,
        wire["operations"].as_array().unwrap(),
    );
    apply(dir, &path, &manifest, Some(41), |_| {}).unwrap();
    assert_eq!(state(dir).unwrap().unwrap().1, 43);
    assert_eq!(title(dir, "17").unwrap(), wire["operations"][0]["title"]);
    assert_eq!(title(dir, "42").unwrap(), Value::Null);
    assert_eq!(
        apply(dir, &path, &manifest, Some(41), |_| {}),
        Err("invalid".into())
    );
}

#[test]
fn aliases_and_materials_move_atomically_and_resolve_for_each_server() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut old = upsert("mx:1", "Объединённый");
    let source = json!({"provider":"kodik","material_id":"a","translation":{"id":17,"title":"Русский"},
        "seasons":[{"label":"особый","episodes":[{"id":"ep","available":true,
            "player":{"origin_key":"kodik_player","path":"/seria/123/abc/720p"}}]}]});
    let mut removed = upsert("mx:2", "Перевод");
    removed["title"]["sources"] = json!([source]);
    load(dir, None, 1, &[old.clone(), removed]);
    old["title"]["legacy_ids"] = json!(["mx:2", "old", "kodik:a"]);
    old["title"]["sources"].as_array_mut().unwrap().push(source);
    load(
        dir,
        Some(1),
        2,
        &[old.clone(), json!({"op":"delete","title_id":"mx:2"})],
    );
    assert_eq!(title(dir, "old").unwrap(), old["title"]);
    let refs = resolve(
        dir,
        "https://a.example/",
        vec!["mx:2".into(), "kodik:a".into(), "missing".into()],
    )
    .unwrap();
    assert_eq!(refs["mx:2"]["id"], "mx:1");
    assert_eq!(
        refs["kodik:a"]["poster_url"],
        "https://a.example/api/v1/media/portrait/480"
    );
    assert!(refs.get("missing").is_none());
    let result = page(dir, "https://b.example", request()).unwrap();
    assert_eq!(
        result["titles"][0]["backdrop"],
        "https://b.example/api/v1/media/landscape/1920"
    );
    assert_eq!(result["titles"][0]["episodes_count"], 13);
    read(dir, |db| {
        assert_eq!(
            db.query_row(
                "SELECT translation_id FROM translations JOIN seasons USING(source)
            JOIN episodes ON episodes.season=seasons.id WHERE episode_id='ep'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "17"
        );
        Ok(())
    })
    .unwrap();
    load(dir, Some(2), 3, &[json!({"op":"delete","title_id":"mx:1"})]);
    assert!(title(dir, "kodik:a").unwrap().is_null());
    assert_eq!(page(dir, "", request()).unwrap(), query::empty());
}

#[test]
fn invalid_full_and_delta_leave_the_previous_publication_readable() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    load(dir, None, 1, &[upsert("old", "Начало")]);
    let previous = state(dir).unwrap();
    let mut broken = upsert("x", "Ошибка");
    broken["title"]["sources"][0]["player"] =
        json!({"origin_key":"kodik_player","path":"https://external.invalid/video/x"});
    for from in [Some(1), None] {
        let (file, manifest) = package(
            dir,
            "example",
            from,
            2,
            &[upsert("old", "Другое"), broken.clone()],
        );
        assert_eq!(
            apply(dir, &file, &manifest, from, |_| {}),
            Err("invalid".into())
        );
        let (file, manifest) = package(dir, "example", from, 2, &[upsert("old", "Другое")]);
        let mut data = fs::read(&file).unwrap();
        data.pop();
        fs::write(&file, data).unwrap();
        assert_eq!(
            apply(dir, &file, &manifest, from, |_| {}),
            Err("invalid".into())
        );
        assert_eq!(state(dir).unwrap(), previous);
        assert_eq!(title(dir, "old").unwrap()["title_ru"], "Начало");
    }
    let (file, manifest) = package(dir, "new", Some(1), 2, &[]);
    assert_eq!(
        apply(dir, &file, &manifest, Some(1), |_| {}),
        Err("invalid".into())
    );
    fs::write(dir.join(DB), b"broken sqlite").unwrap();
    assert_eq!(state(dir), Err("storage".into()));
    let (file, manifest) = package(dir, "new", None, 2, &[upsert("new", "Готово")]);
    apply(dir, &file, &manifest, None, |_| {}).unwrap();
    assert_eq!(state(dir).unwrap().unwrap().0, "new");
    assert!(title(dir, "old").unwrap().is_null());
}

#[test]
fn filters_counts_search_sort_and_tied_pages() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let a = upsert("a", "Север");
    let mut b = upsert("b", "Юг");
    b["title"]["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"provider":"kodik","material_id":"m"}));
    b["title"]["genres"] = json!(["Драма", "Комедия"]);
    b["title"]["year"] = json!(2022);
    b["title"]["status"] = json!("Онгоинг");
    b["title"]["available_episodes"] = json!(27);
    let mut c = upsert("c", "Запад");
    c["title"]["sources"] = json!([{"provider":"kodik","material_id":"x"}]);
    c["title"]["format"] = json!("MOVIE");
    c["title"]["year"] = json!(null);
    load(dir, None, 1, &[a, b, c]);
    let mut req = request();
    let all = page(dir, "", req.clone()).unwrap();
    assert_eq!(
        all["counts"],
        json!({"source":[3,2,2,1],"status":[3,1,2],"era":[3,1,1,0],"length":[3,1,2,0,1],"rating":[3,0,0,0,0]})
    );
    req["limit"] = json!(1);
    req["offset"] = json!(1);
    assert_eq!(page(dir, "", req.clone()).unwrap()["titles"][0]["id"], "b");
    req["offset"] = json!(0);
    req["filters"]["sort"] = json!(5);
    req["weights"] = json!({"Комедия":2});
    assert_eq!(page(dir, "", req.clone()).unwrap()["titles"][0]["id"], "b");
    req["filters"]["source"] = json!(2);
    req["filters"]["status"] = json!(2);
    let filtered = page(dir, "", req.clone()).unwrap();
    assert_eq!(filtered["counts"]["source"], json!([2, 1, 1, 0]));
    assert_eq!(filtered["counts"]["status"], json!([2, 1, 1]));
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["featured"].as_array().unwrap().len(), 3);
    req = request();
    req["query"] = json!("ЛЕД - Сев");
    assert_eq!(page(dir, "", req.clone()).unwrap()["total"], 1);
    req["query"] = json!("");
    req["filters"]["genres"] = json!(["Драма", "Комедия"]);
    assert_eq!(page(dir, "", req.clone()).unwrap()["total"], 1);
    req["limit"] = json!(101);
    assert_eq!(page(dir, "", req), Err("invalid".into()));
}

#[test]
fn assigned_legacy_owner_survives_a_split_and_extra_records_abort_a_snapshot() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut left = upsert("mx:1", "Первый");
    let mut right = upsert("mx:2", "Второй");
    left["title"]["id"] = json!("legacy");
    right["title"]["id"] = json!("legacy");
    left["title"]["legacy_ids"] = json!(["legacy", "anilibria:8720"]);
    right["title"]["sources"][0]["material_id"] = json!("8720");
    right["title"]["legacy_ids"] = json!([]);
    load(dir, None, 1, &[left.clone(), right.clone()]);
    assert_eq!(title(dir, "legacy").unwrap()["title_id"], "mx:1");
    assert_eq!(title(dir, "anilibria:8720").unwrap()["title_id"], "mx:1");
    let (path, manifest) = package(dir, "example", None, 2, &[right.clone()]);
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend(zstd::encode_all(left.to_string().as_bytes(), 1).unwrap());
    fs::write(&path, bytes).unwrap();
    assert_eq!(
        apply(dir, &path, &manifest, None, |_| {}),
        Err("invalid".into())
    );
    assert_eq!(state(dir).unwrap().unwrap().1, 1);
    load(dir, None, 2, &[right]);
    assert!(title(dir, "legacy").unwrap().is_null());
}

#[test]
fn ratings_survive_upgrade_and_filter_before_pagination() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let mut a = upsert("a", "A");
    let mut b = upsert("b", "B");
    a["title"]["ratings"] = json!([{"source":"imdb","score":"7.9"}]);
    b["title"]["ratings"] = json!([{"source":"shikimori","score":8},{"source":"imdb","score":7}]);
    load(dir, None, 1, &[a, b, upsert("c", "C")]);
    let db = Connection::open(dir.join(DB)).unwrap();
    db.execute_batch(
        "ALTER TABLE titles DROP COLUMN rating;
        UPDATE summaries SET summary=json_remove(summary,'$.ratings');
        PRAGMA user_version=0;",
    )
    .unwrap();
    drop(db);
    let mut req = request();
    req["filters"]["sort"] = json!(6);
    req["limit"] = json!(1);
    let first = page(dir, "", req.clone()).unwrap();
    assert_eq!(first["titles"][0]["id"], "b");
    assert_eq!(first["titles"][0]["ratings"][0]["score"], 8);
    assert_eq!(first["counts"]["rating"], json!([3, 2, 2, 1, 0]));
    req["filters"]["sort"] = json!(7);
    assert_eq!(page(dir, "", req.clone()).unwrap()["titles"][0]["id"], "a");
    req["filters"]["rating"] = json!(3);
    let filtered = page(dir, "", req).unwrap();
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["titles"][0]["id"], "b");
}

#[test]
fn genres_merge_case_variants_and_count_each_title_once() {
    let dir = tempdir().unwrap();
    let mut a = upsert("a", "Север");
    a["title"]["genres"] = json!(["драма", "Драма"]);
    let mut b = upsert("b", "Юг");
    b["title"]["genres"] = json!(["драма"]);
    load(dir.path(), None, 1, &[a, b]);
    let mut req = request();
    let all = page(dir.path(), "", req.clone()).unwrap();
    assert_eq!(all["genres"], json!([["Драма", 2]]));
    req["filters"]["genres"] = json!(["драма"]);
    let selected = page(dir.path(), "", req).unwrap();
    assert_eq!(selected["total"], 2);
    assert_eq!(selected["genres"], json!([["драма", 2]]));
}

#[test]
fn preview_is_bounded_searchable_and_never_committed() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let ops: Vec<_> = (0..27)
        .map(|i| upsert(&format!("mx:{i}"), &format!("Title {i}")))
        .collect();
    let (path, mut manifest) = package(dir, "example", None, 1, &ops);
    let load = |m: &Manifest| Preview::load(fs::File::open(&path).unwrap(), m);
    let preview = load(&manifest).unwrap();
    assert_eq!(preview.total, 27);
    assert_eq!(preview.page("", request()).unwrap()["total"], 24);
    assert_eq!(preview.title("mx:23").unwrap()["title_ru"], "Title 23");
    assert!(preview.title("mx:24").unwrap().is_null());
    let mut search = request();
    search["query"] = json!("Title 17");
    assert_eq!(preview.page("", search).unwrap()["total"], 1);
    assert!(state(dir).unwrap().is_none());
    manifest.revision += 1;
    assert!(load(&manifest).is_none());
}
