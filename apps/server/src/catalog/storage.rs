use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use rand::Rng;
use serde_json::Value;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
    Sqlite, SqlitePool, Transaction,
};

use super::{identity, Result, ANI, KODIK};

// Bump when the set of fields requested upstream or their normalized semantics change.
const PROJECTION: i64 = 1;

pub(super) async fn database() -> Result<SqlitePool> {
    let dir = std::env::var("MOVEX_CATALOG_DIR").unwrap_or_else(|_| ".movex".into());
    tokio::fs::create_dir_all(&dir).await?;
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(std::path::Path::new(&dir).join("catalog.sqlite"))
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(60))
            .create_if_missing(true),
    )
    .await?;
    initialize(&db).await?;
    Ok(db)
}

pub(super) async fn initialize(db: &SqlitePool) -> Result<()> {
    sqlx::raw_sql(r#"
CREATE TABLE IF NOT EXISTS collector_state(
  source TEXT PRIMARY KEY, due INTEGER NOT NULL DEFAULT 0, full_due INTEGER NOT NULL DEFAULT 0, checked INTEGER,
  changed INTEGER, watermark TEXT, mode TEXT, cursor TEXT NOT NULL DEFAULT '', head TEXT, tail TEXT,
  projection INTEGER NOT NULL DEFAULT 0, feed TEXT NOT NULL DEFAULT '[]',stage_projection INTEGER);
CREATE TABLE IF NOT EXISTS collector_seen(source TEXT,cursor TEXT,PRIMARY KEY(source,cursor));
CREATE TABLE IF NOT EXISTS collector_stage(source TEXT,id TEXT,data TEXT NOT NULL,summary TEXT,retry_detail INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(source,id));
CREATE TABLE IF NOT EXISTS collector_material(source TEXT,id TEXT,data TEXT NOT NULL,summary TEXT,detail_due INTEGER,generation INTEGER NOT NULL DEFAULT 1,misses INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(source,id));
CREATE TABLE IF NOT EXISTS collector_identity(number INTEGER PRIMARY KEY AUTOINCREMENT);
CREATE TABLE IF NOT EXISTS collector_member(material TEXT PRIMARY KEY,title INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS collector_alias(alias TEXT PRIMARY KEY,title INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS collector_alias_title ON collector_alias(title);
CREATE TABLE IF NOT EXISTS collector_edition(seq INTEGER PRIMARY KEY AUTOINCREMENT);
CREATE TABLE IF NOT EXISTS collector_object(title INTEGER,since INTEGER NOT NULL,until INTEGER,body TEXT NOT NULL,stamp TEXT NOT NULL,signature TEXT NOT NULL,PRIMARY KEY(title,since));
CREATE UNIQUE INDEX IF NOT EXISTS collector_current ON collector_object(title) WHERE until IS NULL;
CREATE TABLE IF NOT EXISTS collector_delivered(id INTEGER PRIMARY KEY CHECK(id=1),seq INTEGER NOT NULL);
INSERT OR IGNORE INTO collector_state(source) VALUES('kodik'),('anilibria');
"#).execute(db).await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let interrupted = sqlx::query_scalar::<_, String>(
        "SELECT source FROM collector_state WHERE mode IS NOT NULL AND stage_projection IS NOT ?",
    )
    .bind(PROJECTION)
    .fetch_all(&mut *tx)
    .await?;
    for source in interrupted {
        clear_pass(&mut tx, &source).await?;
    }
    sqlx::query("UPDATE collector_state SET due=0,full_due=0 WHERE projection<>? AND mode IS NULL AND (checked IS NOT NULL OR due=0)")
        .bind(PROJECTION).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Clone, Debug)]
pub(super) struct Pass {
    pub source: &'static str,
    pub full: bool,
    pub cursor: String,
    pub watermark: Option<String>,
    pub head: Option<String>,
    pub tail: Option<String>,
}

pub(super) async fn begin_pass(db: &SqlitePool, source: &'static str, now: i64) -> Result<Pass> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (due, mode, version, cursor, watermark, head, tail) = sqlx::query_as::<_,(i64,Option<String>,i64,String,Option<String>,Option<String>,Option<String>)>(
        "SELECT full_due,mode,projection,cursor,watermark,head,tail FROM collector_state WHERE source=?")
        .bind(source).fetch_one(&mut *tx).await?;
    let full = mode
        .as_deref()
        .map(|m| m == "full")
        .unwrap_or(due <= now || version != PROJECTION);
    let cursor = if mode.is_none() && source == ANI && full {
        "1".into()
    } else {
        cursor
    };
    sqlx::query("UPDATE collector_state SET mode=?,cursor=?,stage_projection=? WHERE source=?")
        .bind(if full { "full" } else { "recent" })
        .bind(&cursor)
        .bind(PROJECTION)
        .bind(source)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Pass {
        source,
        full,
        cursor,
        watermark,
        head,
        tail,
    })
}

pub(super) async fn clear_pass(tx: &mut Transaction<'_, Sqlite>, source: &str) -> Result<()> {
    for stmt in [
        "DELETE FROM collector_stage WHERE source=?",
        "DELETE FROM collector_seen WHERE source=?",
        "UPDATE collector_state SET mode=NULL,cursor='',head=NULL,tail=NULL WHERE source=?",
    ] {
        sqlx::query(stmt).bind(source).execute(&mut **tx).await?;
    }
    Ok(())
}

pub(super) async fn postpone(
    db: &SqlitePool,
    source: &str,
    discard: bool,
    delay: i64,
) -> Result<()> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if discard {
        clear_pass(&mut tx, source).await?;
    }
    let due = Utc::now().timestamp().saturating_add(delay);
    // A provider backoff gates the release-detail queue as well as listings.
    if source == ANI {
        sqlx::query("UPDATE collector_material SET detail_due=? WHERE source=? AND detail_due<?")
            .bind(due)
            .bind(source)
            .bind(due)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE collector_state SET due=? WHERE source=?")
        .bind(due)
        .bind(source)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub(super) fn utc(value: &Value) -> Result<String> {
    let dt = DateTime::parse_from_rfc3339(value.as_str().ok_or("missing Kodik updated_at")?)
        .map_err(|_| "invalid Kodik updated_at")?;
    Ok(dt.to_utc().to_rfc3339_opts(SecondsFormat::Nanos, true))
}

pub(super) struct Material {
    pub data: Value,
    pub summary: Option<String>,
    pub retry_detail: bool,
}

impl From<Value> for Material {
    fn from(data: Value) -> Self {
        Self {
            data,
            summary: None,
            retry_detail: false,
        }
    }
}

pub(super) struct Page {
    pub rows: Vec<Material>,
    pub next: String,
    pub feed: Option<Vec<String>>,
    pub head: Option<String>,
    pub tail: Option<String>,
}

pub(super) async fn commit(db: &SqlitePool, pass: &mut Pass, page: Page, now: i64) -> Result<bool> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("INSERT INTO collector_seen VALUES(?,?)")
        .bind(pass.source)
        .bind(&pass.cursor)
        .execute(&mut *tx)
        .await?;
    if !page.next.is_empty()
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM collector_seen WHERE source=? AND cursor=?)",
        )
        .bind(pass.source)
        .bind(&page.next)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err("repeated page cursor".into());
    }
    for Material {
        data: row,
        summary,
        retry_detail,
    } in page.rows
    {
        let id = row["id"].as_str().ok_or("missing normalized material ID")?;
        // A later duplicate on a descending Kodik listing can be older.
        sqlx::query("INSERT INTO collector_stage VALUES(?,?,?,?,?) ON CONFLICT(source,id) DO UPDATE SET data=excluded.data,summary=excluded.summary,retry_detail=excluded.retry_detail
          WHERE excluded.source!='kodik' OR json_extract(excluded.data,'$.updated_at')>=json_extract(collector_stage.data,'$.updated_at')")
            .bind(pass.source).bind(id).bind(row.to_string()).bind(summary).bind(retry_detail).execute(&mut *tx).await?;
    }
    let finished = page.next.is_empty();
    if finished {
        let mut changed = false;
        if pass.full {
            let removed:i64=sqlx::query_scalar("SELECT count(*) FROM collector_material m WHERE source=? AND misses=1 AND NOT EXISTS(SELECT 1 FROM collector_stage s WHERE s.source=m.source AND s.id=m.id)")
                .bind(pass.source).fetch_one(&mut *tx).await?;
            changed = removed > 0;
            sqlx::query("UPDATE collector_material AS m SET misses=misses+1 WHERE source=? AND misses<2 AND NOT EXISTS(SELECT 1 FROM collector_stage s WHERE s.source=m.source AND s.id=m.id)")
                .bind(pass.source).execute(&mut *tx).await?;
        }
        let different:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM collector_stage s LEFT JOIN collector_material m ON m.source=s.source AND m.id=s.id WHERE s.source=? AND (m.id IS NULL OR m.misses>=2 OR s.data<>m.data))")
            .bind(pass.source).fetch_one(&mut *tx).await?;
        sqlx::query("INSERT INTO collector_material(source,id,data,summary,detail_due) SELECT source,id,data,summary,CASE WHEN retry_detail THEN ? ELSE NULL END FROM collector_stage WHERE source=?
            ON CONFLICT(source,id) DO UPDATE SET data=excluded.data,summary=excluded.summary,misses=0,generation=generation+(data<>excluded.data),detail_due=excluded.detail_due
            WHERE data<>excluded.data OR summary IS NOT excluded.summary OR misses<>0 OR detail_due IS NOT excluded.detail_due")
            .bind(now+300).bind(pass.source).execute(&mut *tx).await?;
        let due = now
            + rand::thread_rng().gen_range(if pass.source == KODIK {
                420..=780
            } else {
                600..=900
            });
        let mut next_full = pass
            .full
            .then(|| now + rand::thread_rng().gen_range(6 * 86400 + 43200..=7 * 86400 + 43200));
        if let Some(feed) = page.feed {
            let prev: String =
                sqlx::query_scalar("SELECT feed FROM collector_state WHERE source=?")
                    .bind(pass.source)
                    .fetch_one(&mut *tx)
                    .await?;
            let prev: Vec<String> = serde_json::from_str(&prev)?;
            if !prev.is_empty() && feed.iter().all(|id| !prev.contains(id)) {
                next_full = Some(now);
            }
            sqlx::query("UPDATE collector_state SET feed=? WHERE source=?")
                .bind(serde_json::to_string(&feed)?)
                .bind(pass.source)
                .execute(&mut *tx)
                .await?;
        }
        let watermark = [page.head.as_ref(), pass.watermark.as_ref()]
            .into_iter()
            .flatten()
            .max();
        sqlx::query("UPDATE collector_state SET due=min(?,coalesce(?,full_due)),full_due=coalesce(?,full_due),checked=?,watermark=?,projection=? WHERE source=?")
            .bind(due).bind(next_full).bind(next_full).bind(now).bind(watermark).bind(PROJECTION).bind(pass.source).execute(&mut *tx).await?;
        if changed || different {
            if identity::rebuild(&mut tx).await? {
                sqlx::query("UPDATE collector_state SET changed=? WHERE source=?")
                    .bind(now)
                    .bind(pass.source)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        clear_pass(&mut tx, pass.source).await?;
    } else {
        sqlx::query("UPDATE collector_state SET cursor=?,head=?,tail=? WHERE source=?")
            .bind(&page.next)
            .bind(&page.head)
            .bind(&page.tail)
            .bind(pass.source)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    pass.cursor = page.next;
    pass.head = page.head;
    pass.tail = page.tail;
    Ok(finished)
}
