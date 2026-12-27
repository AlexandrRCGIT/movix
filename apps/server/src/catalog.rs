use crate::routes::kodik::KodikState;
use serde_json::{json, Value};
use sqlx::{sqlite::SqliteConnectOptions, SqlitePool};
use std::time::Duration;
use tokio::time::sleep;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const ANI: &str = "https://aniliberty.top/api/v1/anime";
const KODIK: &str = "kodik";

async fn database() -> Result<SqlitePool> {
    let dir = std::env::var("MOVEX_CATALOG_DIR").unwrap_or_else(|_| ".movex".into());
    tokio::fs::create_dir_all(&dir).await?;
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(std::path::Path::new(&dir).join("catalog.sqlite"))
            .create_if_missing(true),
    )
    .await?;
    sqlx::raw_sql("CREATE TABLE IF NOT EXISTS materials(source TEXT,id TEXT,data TEXT,stamp TEXT,PRIMARY KEY(source,id));
 CREATE TABLE IF NOT EXISTS progress(source TEXT PRIMARY KEY,cursor TEXT,finished INTEGER,watermark TEXT,head TEXT);").execute(&db).await?;
    Ok(db)
}

fn ident(v: &Value) -> Option<String> {
    v.as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| v.as_u64())
        .filter(|id| *id > 0)
        .map(|i| i.to_string())
}
fn first<'a>(values: &[&'a Value]) -> Option<&'a str> {
    values
        .iter()
        .find_map(|v| v.as_str().filter(|s| !s.trim().is_empty()))
}
fn asset(s: Option<&str>) -> Option<String> {
    s.map(|s| {
        if s.starts_with('/') {
            format!("https://aniliberty.top{s}")
        } else {
            s.into()
        }
    })
}
fn normalize(v: &Value, source: &str) -> Option<Value> {
    if source == KODIK {
        let m = &v["material_data"];
        let genres = m["anime_genres"]
            .as_array()
            .or_else(|| m["all_genres"].as_array())
            .cloned()
            .unwrap_or_default();
        let kind =
            first(&[&m["anime_kind"]]).unwrap_or(if v["type"] == "anime" { "movie" } else { "tv" });
        let count = ["episodes_total", "episodes_aired"]
            .iter()
            .filter_map(|k| m[*k].as_u64())
            .chain(v["last_episode"].as_u64())
            .max()
            .filter(|n| *n > 0);
        return Some(json!({
        "id":v["id"].as_str()?,"provider":source,"shikimori_id":ident(&v["shikimori_id"]),"kinopoisk_id":ident(&v["kinopoisk_id"]),
        "title_ru":first(&[&v["title"],&m["anime_title"],&m["title"]])?,"title_en":first(&[&v["title_orig"],&m["title_en"]]),
        "year":v["year"],"format":kind.to_uppercase(),"episodes_count":count,
        "status":match m["anime_status"].as_str(){Some("ongoing")=>Some("Онгоинг"),Some("released")=>Some("Завершён"),_=>None},
        "genres":genres,"poster_url":first(&[&m["anime_poster_url"],&m["poster_url"]])
        }));
    }
    let p = &v["poster"];
    let genres: Vec<_> = v["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g["name"].as_str())
        .collect();
    let mut item = json!({"id":ident(&v["id"])?,"provider":"anilibria","shikimori_id":ident(&v["shikimori"]["id"]),
 "title_ru":v["name"]["main"].as_str()?,"title_en":v["name"]["english"],"year":v["year"],"season":v["season"]["description"],
 "format":v["type"]["value"],"episodes_count":v["episodes_total"],"status":if v["is_ongoing"]==true{"Онгоинг"}else{"Завершён"},
 "genres":genres,"poster_url":asset(first(&[&p["optimized"]["preview"],&p["preview"],&p["src"]]))});
    if source == "latest" {
        let b = &v["latest_episode"]["preview"];
        item["backdrop"] = json!(asset(first(&[&b["optimized"]["src"], &b["src"]])));
        item["synopsis"] = v["description"].clone();
    }
    Some(item)
}

async fn fetch(state: &KodikState, source: &str, cursor: &str) -> Result<Value> {
    let req = match source {
        KODIK => {
            let mut req = state
                .http
                .get(format!("{}/list", state.api_origin))
                .query(&[
                    ("token", state.token.as_deref().ok_or("missing token")?),
                    ("types", "anime,anime-serial"),
                    ("limit", "100"),
                    ("with_material_data", "true"),
                ]);
            if !cursor.is_empty() {
                req = req.query(&[("next", cursor)]);
            }
            req
        }
        "latest" => state.http.get(format!("{ANI}/releases/latest?limit=50")),
        _ => state
            .http
            .get(format!("{ANI}/catalog/releases?limit=50&page={cursor}")),
    };
    let body = req
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url())?
        .json::<Value>()
        .await
        .map_err(|e| e.without_url())?;
    Ok(body)
}
pub(crate) fn next_cursor(page: &Value) -> Result<String> {
    let Some(link) = page["next_page"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(String::new());
    };
    reqwest::Url::parse(link)?
        .query_pairs()
        .find(|(k, v)| k == "next" && !v.is_empty())
        .map(|(_, v)| v.into_owned())
        .ok_or_else(|| "invalid cursor".into())
}
async fn sync(db: &SqlitePool, state: &KodikState, source: &str) -> Result<()> {
    if source == KODIK && state.token.is_none() {
        return Ok(());
    }
    // The full AniLibria listing is not ordered by update time. Refresh it
    // weekly and use its latest feed plus Kodik deltas every six hours.
    let (mut cursor, finished, mut watermark, mut head) =
        sqlx::query_as::<_, (String, i64, String, String)>(
            "SELECT cursor,finished,watermark,head FROM progress WHERE source=?",
        )
        .bind(source)
        .fetch_optional(db)
        .await?
        .unwrap_or_default();
    if chrono::Utc::now().timestamp() - finished
        < (if source == "anilibria" { 604800 } else { 21600 })
    {
        return Ok(());
    }
    if source == "anilibria" && cursor.is_empty() {
        cursor = "1".into()
    }
    let mut seen = std::collections::HashSet::new();
    loop {
        if !seen.insert(cursor.clone()) {
            return Err("repeated page".into());
        }
        let mut tries = 0;
        let page = loop {
            match fetch(state, source, &cursor).await {
                Ok(page) => break page,
                Err(_) if tries < 2 => {
                    tries += 1;
                    sleep(Duration::from_secs(tries * 3)).await;
                }
                Err(e) => return Err(e),
            }
        };
        let rows = match source {
            KODIK => &page["results"],
            "latest" => &page,
            _ => &page["data"],
        }
        .as_array()
        .ok_or("missing results")?;
        if rows.is_empty() {
            return Err("empty page".into());
        }
        let mut next = match source {
            KODIK => next_cursor(&page)?,
            "latest" => String::new(),
            _ => {
                let n = cursor.parse::<u64>()?;
                if n < page["meta"]["pagination"]["total_pages"]
                    .as_u64()
                    .ok_or("pagination")?
                {
                    (n + 1).to_string()
                } else {
                    String::new()
                }
            }
        };
        if source == KODIK {
            if cursor.is_empty() {
                head = rows[0]["updated_at"].as_str().unwrap_or_default().into()
            }
            if let Some(last) = rows.last().and_then(|v| v["updated_at"].as_str()) {
                if !watermark.is_empty() && last < watermark.as_str() {
                    next.clear()
                }
            }
        }
        let mut tx = db.begin().await?;
        for (idx, v) in rows.iter().enumerate() {
            let Some(item) = normalize(v, source) else {
                continue;
            };
            let stamp = v["updated_at"]
                .as_str()
                .or_else(|| v["fresh_at"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{:04}", rows.len() - idx));
            sqlx::query(
                "INSERT INTO materials VALUES(?,?,?,?)
                 ON CONFLICT(source,id) DO UPDATE SET data=excluded.data,stamp=excluded.stamp
                 WHERE data!=excluded.data OR stamp!=excluded.stamp",
            )
            .bind(source)
            .bind(item["id"].as_str().ok_or("missing material id")?)
            .bind(item.to_string())
            .bind(stamp)
            .execute(&mut *tx)
            .await?;
        }
        let done = next.is_empty();
        if done {
            watermark = head.clone()
        }
        sqlx::query("INSERT OR REPLACE INTO progress VALUES(?,?,?,?,?)")
            .bind(source)
            .bind(&next)
            .bind(if done {
                chrono::Utc::now().timestamp()
            } else {
                finished
            })
            .bind(&watermark)
            .bind(&head)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        tracing::info!("{source} page {} committed, finished={done}", seen.len());
        if done {
            return Ok(());
        }
        cursor = next;
        sleep(Duration::from_millis(220)).await;
    }
}

use axum::{body::Bytes, extract::State, http::header, response::IntoResponse};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use tokio::sync::RwLock;

fn names(v: &Value) -> Vec<String> {
    let Some(year) = v["year"].as_u64() else {
        return vec![];
    };
    let format = v["format"].as_str().unwrap_or_default();
    ["title_ru", "title_en"]
        .iter()
        .filter_map(|k| v[*k].as_str())
        .map(|s| {
            let name: String = s
                .to_lowercase()
                .replace('ё', "е")
                .replace("[тв-1]", "")
                .replace("[тв-", "")
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect();
            format!("{year}/{format}/{name}")
        })
        .collect()
}

// Weak identifiers are usable only when they point to one unambiguous series.
fn index(map: &mut HashMap<String, String>, key: String, id: &str) {
    map.entry(key)
        .and_modify(|old| {
            if old != id {
                old.clear()
            }
        })
        .or_insert_with(|| id.to_owned());
}
fn combine(mut rows: Vec<Value>) -> Vec<Value> {
    // Reviewed AniLibria releases with absent or incorrect Shikimori IDs.
    // A null override separates a special from the parent TV series.
    let links: HashMap<String, Option<String>> =
        serde_json::from_str(include_str!("catalog-links.json")).expect("catalog links");
    let mut unlinked_kp = HashMap::new();
    for row in &mut rows {
        if row["provider"] == "anilibria" {
            if let Some(id) = row["id"].as_str().and_then(|k| links.get(k)) {
                row["shikimori_id"] = json!(id);
            }
        } else if row["shikimori_id"].is_null() {
            if let Some(id) = row["kinopoisk_id"].as_str() {
                for name in names(row) {
                    index(&mut unlinked_kp, name, id)
                }
            }
        }
    }
    let mut kp = HashMap::new();
    let mut titles = HashMap::new();
    let mut kodik_names = HashMap::new();
    let mut ani_ids = HashSet::new();
    let mut versions: HashMap<String, HashSet<(String, String)>> = HashMap::new();
    let mut kodik_by_id = HashMap::new();
    for v in &rows {
        if let Some(id) = v["shikimori_id"].as_str() {
            if v["provider"] == KODIK {
                for name in names(v) {
                    index(&mut kodik_names, name, id)
                }
                kodik_by_id
                    .entry(id.to_owned())
                    .or_insert_with(|| (v["year"].clone(), v["format"].clone()));
                if let Some(k) = v["kinopoisk_id"].as_str() {
                    index(&mut kp, k.to_owned(), id)
                }
            } else {
                versions
                    .entry(id.into())
                    .or_default()
                    .insert((v["year"].to_string(), v["format"].to_string()));
            }
            for name in names(v) {
                index(&mut titles, name, id)
            }
        }
    }
    let mut groups = HashMap::<String, usize>::new();
    let mut output: Vec<Value> = Vec::new();
    for mut v in rows {
        let kodik = v["provider"] == KODIK;
        if !kodik && !ani_ids.insert(v["id"].to_string()) {
            continue;
        }
        let keys = names(&v);
        let mut shiki = v["shikimori_id"].as_str().map(String::from);
        if let Some(id) = &shiki {
            if !kodik
                && versions.get(id).is_some_and(|s| s.len() > 1)
                && kodik_by_id
                    .get(id)
                    .is_some_and(|(year, format)| year != &v["year"] || format != &v["format"])
            {
                shiki = None;
                v["shikimori_id"] = Value::Null;
            }
        }
        if shiki.is_none() {
            shiki = v["kinopoisk_id"]
                .as_str()
                .and_then(|k| kp.get(k))
                .filter(|s| !s.is_empty())
                .cloned()
                .or_else(|| {
                    keys.iter()
                        .filter_map(|key| {
                            if kodik {
                                titles.get(key)
                            } else {
                                kodik_names.get(key)
                            }
                        })
                        .find(|id| {
                            !id.is_empty()
                                && (kodik
                                    || kodik_by_id
                                        .get(*id)
                                        .is_some_and(|(y, f)| y == &v["year"] && f == &v["format"]))
                        })
                        .cloned()
                });
        }
        if !kodik && shiki.is_none() {
            if let Some(id) = keys
                .iter()
                .filter_map(|k| unlinked_kp.get(k))
                .find(|id| !id.is_empty() && !kp.contains_key(*id))
            {
                v["kinopoisk_id"] = json!(id);
            }
        }
        let group = if let Some(id) = shiki {
            v["shikimori_id"] = json!(id);
            format!("s:{id}")
        } else if let Some(k) = v["kinopoisk_id"].as_str() {
            format!("k:{k}")
        } else {
            keys.first().cloned().unwrap_or_else(|| v["id"].to_string())
        };
        if kodik {
            v["kodik_id"] = v["id"].clone();
            v["id"] = json!(format!("kodik:{group}"));
        }
        if let Some(pos) = groups.get(&group) {
            let t = &mut output[*pos];
            if v["_stamp"].as_i64() > t["_stamp"].as_i64() {
                t["_stamp"] = v["_stamp"].take();
            }
            if !kodik {
                if !t["variants"].is_array() {
                    t["variants"] = json!([{"id":t["id"],"title":t["title_ru"]}]);
                }
                t["variants"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":v["id"],"title":v["title_ru"]}));
            }
            for key in [
                "poster_url",
                "title_en",
                "kodik_id",
                "kinopoisk_id",
                "status",
                "episodes_count",
            ] {
                if t[key].is_null() && !v[key].is_null() {
                    t[key] = v[key].take()
                }
            }
            if t["genres"].as_array().is_some_and(Vec::is_empty) {
                t["genres"] = v["genres"].take()
            }
            for field in ["title_ru", "title_en"] {
                if let Some(alias) = v[field].as_str().filter(|s| *s != t[field]) {
                    if !t["aliases"].is_array() {
                        t["aliases"] = json!([])
                    }
                    let aliases = t["aliases"].as_array_mut().unwrap();
                    if !aliases.iter().any(|a| a == alias) {
                        aliases.push(json!(alias))
                    }
                }
            }
        } else {
            groups.insert(group, output.len());
            output.push(v);
        }
    }
    // Kodik uses identical list titles for these distinct films. Keep the
    // original searchable and use the more specific material title for display.
    for title in &mut output {
        let label = match title["shikimori_id"].as_str() {
            Some("54791") => "Дарованный: Микс Хираги",
            Some("58222") => "Дарованный: К океану",
            Some("35086") => "Облачный смех: Гайдэн",
            Some("35425") => "Облачный смех: Гайдэн 3",
            _ => continue,
        };
        let original = title["title_ru"].take();
        title["title_ru"] = json!(label);
        if !title["aliases"].is_array() {
            title["aliases"] = json!([])
        }
        title["aliases"].as_array_mut().unwrap().push(original);
    }
    output.sort_by_key(|t| std::cmp::Reverse(t["_stamp"].as_i64()));
    for t in &mut output {
        t.as_object_mut().unwrap().remove("_stamp");
    }
    output
}

#[derive(Clone, Default)]
pub struct Catalog(Arc<RwLock<Bytes>>);
impl Catalog {
    async fn publish(&self, db: &SqlitePool, indexing: bool, failed: bool) -> Result<()> {
        // Process AniLibria first to preserve existing favorites and playback IDs.
        let raw = sqlx::query_scalar::<_, String>(
            "SELECT json_set(data, '$._stamp', unixepoch(stamp)) FROM materials
             WHERE source!='latest' OR id IN (
                SELECT id FROM materials WHERE source='latest' ORDER BY stamp DESC LIMIT 50
             )
             ORDER BY source='latest' DESC,source='anilibria' DESC,stamp DESC,id",
        )
        .fetch_all(db)
        .await?;
        let body = tokio::task::spawn_blocking(move || -> Result<_> {
            let rows = raw
                .iter()
                .map(|s| serde_json::from_str(s))
                .collect::<std::result::Result<Vec<Value>, _>>()?;
            let titles = combine(rows);
            #[derive(serde::Serialize)]
            struct Snapshot {
                titles: Vec<Value>,
                indexing: bool,
                failed: bool,
            }
            Ok(Bytes::from(serde_json::to_vec(&Snapshot {
                titles,
                indexing,
                failed,
            })?))
        })
        .await??;
        *self.0.write().await = body;
        Ok(())
    }
    pub fn start(state: KodikState) -> Self {
        let cache = Self(Arc::new(RwLock::new(Bytes::from_static(
            br#"{"titles":[],"indexing":true}"#,
        ))));
        let worker = cache.clone();
        tokio::spawn(async move {
            if let Err(e) = worker.run(state).await {
                tracing::warn!("catalog unavailable: {e}");
                *worker.0.write().await =
                    Bytes::from_static(br#"{"titles":[],"indexing":false,"failed":true}"#);
            }
        });
        cache
    }
    async fn run(&self, state: KodikState) -> Result<()> {
        let db = database().await?;
        loop {
            let work = async {
                tokio::join!(
                    sync(&db, &state, "latest"),
                    sync(&db, &state, "anilibria"),
                    sync(&db, &state, KODIK)
                )
            };
            tokio::pin!(work);
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + Duration::from_secs(1),
                Duration::from_secs(20),
            );
            let results = loop {
                tokio::select! {
                    biased;
                    results = &mut work => break results,
                    _ = interval.tick() => self.publish(&db, true, false).await?,
                }
            };
            let mut failed = false;
            for result in [results.0, results.1, results.2] {
                if let Err(e) = result {
                    failed = true;
                    tracing::warn!("catalog update: {e}")
                }
            }
            self.publish(&db, false, failed).await?;
            sleep(Duration::from_secs(if failed { 300 } else { 21600 })).await;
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
mod tests {
    use super::*;

    fn material(id: &str, shiki: Option<&str>, year: i32) -> Value {
        json!({"id":id,"provider":if id.starts_with("serial"){"kodik"}else{"anilibria"},
 "title_ru":"Название", "year":year, "format":"TV","genres":[],"shikimori_id":shiki})
    }
    #[test]
    fn merges_translations_and_preserves_ani_id() {
        let a = material("12", Some("42"), 2020);
        let mut k = material("serial-1", Some("42"), 2020);
        k["title_ru"] = json!("Другое название");
        let result = combine(vec![
            a.clone(),
            a,
            k,
            material("serial-2", Some("42"), 2020),
        ]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["id"], "12");
        assert_eq!(result[0]["kodik_id"], "serial-1");
        assert_eq!(result[0]["aliases"][0], "Другое название");
    }
    #[test]
    fn separates_remakes_and_conflicting_ids() {
        let result = combine(vec![
            material("12", Some("42"), 2016),
            material("13", Some("42"), 2017),
            material("serial-1", Some("42"), 2016),
            material("serial-2", Some("43"), 2017),
            material("serial-3", Some("44"), 2016),
        ]);
        assert_eq!(result.len(), 3);
        assert_eq!(result[1]["shikimori_id"], "43");
    }
    #[test]
    fn missing_ids_use_year_and_format() {
        let a = material("12", None, 2020);
        let mut movie = material("serial-1", Some("43"), 2020);
        movie["format"] = json!("MOVIE");
        let result = combine(vec![
            a,
            movie,
            material("serial-2", Some("42"), 2020),
            material("serial-3", None, 2019),
        ]);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0]["kodik_id"], "serial-2");
    }
    #[test]
    fn groups_using_kinopoisk_without_shiki() {
        let mut a = material("serial-1", None, 2020);
        a["kinopoisk_id"] = json!("42");
        let mut b = a.clone();
        b["id"] = json!("serial-2");
        b["title_ru"] = json!("Вариант");
        assert_eq!(combine(vec![a, b]).len(), 1);
    }
    #[test]
    fn distinguishes_identically_named_films() {
        let titles = combine(vec![
            material("serial-1", Some("54791"), 2024),
            material("serial-2", Some("58222"), 2024),
        ]);
        assert_eq!(titles.len(), 2);
        assert_ne!(titles[0]["title_ru"], titles[1]["title_ru"]);
    }

    #[test]
    fn catalog_excludes_volatile_player_links() {
        let row = normalize(
            &json!({"id":"serial-1","title":"A","link":"//old.example/serial/1",
            "seasons":{"1":{"link":"//old.example/seria/1"}}}),
            KODIK,
        )
        .unwrap();
        assert_eq!(row["id"], "serial-1");
        assert!(!row.to_string().contains("old.example"));
    }

    #[test]
    fn reads_only_opaque_cursor() {
        assert_eq!(
            next_cursor(
                &json!({"next_page":"https://example.org/list?token=private&next=a%2Bb%3D"})
            )
            .unwrap(),
            "a+b="
        );
        assert!(
            next_cursor(&json!({"next_page":"https://example.org/list?token=private"})).is_err()
        );
    }
    #[tokio::test]
    async fn warm_catalog_needs_no_network() {
        let db = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql("CREATE TABLE progress(source TEXT,cursor TEXT,finished INTEGER,watermark TEXT,head TEXT);
 INSERT INTO progress VALUES ('kodik','',unixepoch(),'',''),('anilibria','',unixepoch(),'',''),('latest','',unixepoch(),'','');").execute(&db).await.unwrap();
        let state = KodikState {
            http: reqwest::Client::builder()
                .proxy(reqwest::Proxy::all("http://127.0.0.1:1").unwrap())
                .build()
                .unwrap(),
            token: Some("test".into()),
            api_origin: "https://api.example".into(),
            player_origin: None,
        };
        for source in [KODIK, "anilibria", "latest"] {
            sync(&db, &state, source).await.unwrap()
        }
    }
}
