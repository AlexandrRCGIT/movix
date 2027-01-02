use super::{revision, Error, Result, ACTIVE, DB, WRITER};
use movex_shared::catalog::{Header, Manifest, Operation, SCHEMA_VERSION};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 3 * 1024 * 1024 * 1024;
const MAX_LINE: u64 = 64 * 1024 * 1024;

// Decode only a bounded prefix. Never persist or publish this as a verified revision.
pub(super) fn preview(input: File, manifest: &Manifest) -> Result<super::Preview> {
    let mut decoder = zstd::Decoder::new(input.take(8 << 20))?;
    decoder.window_log_max(25)?;
    let mut lines = BufReader::new(decoder.take(16 << 20));
    let mut buf = Vec::new();
    let header: Header = line(&mut lines, &mut buf)?;
    if header.schema_version != SCHEMA_VERSION
        || header.from.is_some()
        || header.dataset_id != manifest.dataset_id
        || header.to != manifest.revision
        || header.count == 0
    {
        return Err(Error::Invalid);
    }
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!("schema.sql"))?;
    db.set_prepared_statement_cache_capacity(32);
    for _ in 0..header.count.min(24) {
        let Operation::Upsert { title_id, title } = line(&mut lines, &mut buf)? else {
            return Err(Error::Invalid);
        };
        if title_id.trim().is_empty() {
            return Err(Error::Invalid);
        }
        insert(&db, &title_id, title)?;
    }
    Ok(super::Preview {
        db,
        total: header.count,
    })
}

pub(super) fn apply(
    dir: &Path,
    file: &Path,
    manifest: &Manifest,
    from: Option<u64>,
    progress: impl Fn(u8),
) -> Result<()> {
    let _writer = WRITER.lock().map_err(|_| Error::Lock)?;
    let input = File::open(file)?;
    let mut decoder = zstd::Decoder::new(input).map_err(|_| Error::Invalid)?;
    decoder.window_log_max(27).map_err(|_| Error::Invalid)?;
    let mut lines = BufReader::new(decoder.take(MAX_BYTES + 1));
    let mut buf = Vec::new();
    let header: Header = line(&mut lines, &mut buf)?;
    if manifest.schema_version != SCHEMA_VERSION
        || header.schema_version != SCHEMA_VERSION
        || header.dataset_id != manifest.dataset_id
        || header.dataset_id.is_empty()
        || header.from != from
        || header.to != manifest.revision
        || header.to > i64::MAX as u64
        || from.is_some_and(|v| v < manifest.min_from || v >= header.to)
    {
        return Err(Error::Invalid);
    }

    std::fs::create_dir_all(dir)?;
    let active = dir.join(DB);
    if from.is_some() && !active.try_exists()? {
        return Err(Error::Invalid);
    }
    let staging = if from.is_none() {
        Some(NamedTempFile::new_in(dir)?)
    } else {
        None
    };
    let path = staging
        .as_ref()
        .map_or(active.as_path(), NamedTempFile::path);
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
    )?;
    db.set_prepared_statement_cache_capacity(32);
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(base) = from {
        upgrade(&tx)?;
        let (dataset, current, _) = revision(&tx)?;
        if dataset != manifest.dataset_id || current != base {
            return Err(Error::Invalid);
        }
    } else {
        tx.execute_batch(include_str!("schema.sql"))?;
    }

    let mut seen = HashSet::new();
    let mut percent = 0;
    for n in 0..header.count {
        let operation: Operation = line(&mut lines, &mut buf)?;
        let id = match &operation {
            Operation::Upsert { title_id, .. } => title_id,
            Operation::Delete { title_id } if from.is_some() => title_id,
            _ => return Err(Error::Invalid),
        };
        if id.trim().is_empty() || !seen.insert(id.clone()) {
            return Err(Error::Invalid);
        }
        if from.is_some() {
            tx.prepare_cached("DELETE FROM titles WHERE title_id=?")?
                .execute([id])?;
        }
        if let Operation::Upsert { title_id, title } = operation {
            if let Err(error) = insert(&tx, &title_id, title) {
                if matches!(&error, Error::Database(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation))
                {
                    return Err(Error::Invalid);
                }
                return Err(error);
            }
        }
        let next = ((n + 1) * 99 / header.count) as u8;
        if next > percent {
            percent = next;
            progress(percent);
        }
    }
    // Read through the frame trailer to catch truncated Zstd streams and extra records.
    if !lines.fill_buf().map_err(|_| Error::Invalid)?.is_empty() || lines.get_ref().limit() == 0 {
        return Err(Error::Invalid);
    }
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM aliases GROUP BY alias HAVING count(*)>1)
          OR EXISTS(SELECT 1 FROM sources GROUP BY provider,material_id HAVING count(*)>1)
          OR EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::Invalid);
    }
    if staging.is_some()
        && tx.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? != "ok"
    {
        return Err(Error::Invalid);
    }
    tx.execute("DELETE FROM publication", [])?;
    tx.execute(
        "INSERT INTO publication VALUES (?,?,unixepoch())",
        params![manifest.dataset_id, manifest.revision],
    )?;
    tx.commit()?;
    db.close().map_err(|(_, e)| e)?;
    if let Some(file) = staging {
        let _guard = ACTIVE.write().map_err(|_| Error::Lock)?;
        file.persist(active).map_err(|e| e.error)?;
    }
    progress(100);
    Ok(())
}

fn line<T: DeserializeOwned>(input: &mut impl BufRead, buf: &mut Vec<u8>) -> Result<T> {
    buf.clear();
    let size = input
        .take(MAX_LINE + 1)
        .read_until(b'\n', buf)
        .map_err(|_| Error::Invalid)?;
    if size as u64 > MAX_LINE || size == 0 {
        return Err(Error::Invalid);
    }
    serde_json::from_slice(buf).map_err(|_| Error::Invalid)
}

pub(super) fn normalize(input: &str) -> String {
    input
        .to_lowercase()
        .chars()
        .map(|ch| match ch {
            'ё' => 'е',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid)
}

fn list(v: &Value) -> Result<&[Value]> {
    if v.is_null() {
        return Ok(&[]);
    }
    v.as_array().map(Vec::as_slice).ok_or(Error::Invalid)
}

fn integer(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

fn primary_rating(ratings: &Value) -> Option<f64> {
    ratings.as_array()?.iter().find_map(|r| {
        let v = &r["score"];
        v.as_f64()
            .or_else(|| v.as_str()?.trim().parse().ok())
            .filter(|score| *score > 0.0 && *score <= 10.0)
    })
}

// Older offline catalogs already contain ratings in the full documents.
pub(super) fn upgrade(db: &Connection) -> Result<()> {
    if db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? >= 1 {
        return Ok(());
    }
    db.execute_batch("ALTER TABLE titles ADD COLUMN rating REAL")?;
    let mut docs = db.prepare("SELECT title_id, document -> '$.ratings' FROM details WHERE json_type(document,'$.ratings')='array'")?;
    let mut rows = docs.query([])?;
    let mut update = db.prepare("UPDATE titles SET rating=? WHERE title_id=?")?;
    let mut summary = db.prepare(
        "UPDATE summaries SET summary=json_set(summary,'$.ratings',json(?)) WHERE title_id=?",
    )?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let raw: String = row.get(1)?;
        let ratings = serde_json::from_str(&raw).map_err(|_| Error::Invalid)?;
        if let Some(score) = primary_rating(&ratings) {
            update.execute((score, &id))?;
            summary.execute((&raw, &id))?;
        }
    }
    db.execute_batch("PRAGMA user_version=1")?;
    Ok(())
}

fn insert(db: &Connection, id: &str, mut title: Value) -> Result<()> {
    if title["title_id"] != id || !title["sources"].is_array() {
        return Err(Error::Invalid);
    }
    movex_shared::catalog::normalize_title_names(&mut title);
    let sources = list(&title["sources"])?;
    if sources.is_empty() {
        return Err(Error::Invalid);
    }
    let mut lookup = HashSet::from([id.to_owned()]);
    for old in list(&title["legacy_ids"])? {
        lookup.insert(text(old)?.to_owned());
    }
    // The same legacy listing ID may appear on both sides of a split.
    // Only the assigned owner publishes that ID in legacy_ids.
    if let Some(old) = title["id"]
        .as_str()
        .filter(|_| title["legacy_ids"].is_null())
    {
        lookup.insert(old.to_owned());
    }
    let mut provider = 0;
    let mut kodik = None;
    for source in sources {
        let material = text(&source["material_id"])?;
        let name = text(&source["provider"])?;
        // After a split the server may keep this alias on the original title.
        // Only older packages without explicit ownership need inferred aliases.
        if title["legacy_ids"].is_null() {
            lookup.insert(format!("{name}:{material}"));
        }
        match name {
            "anilibria" => provider |= 1,
            "kodik" => {
                provider |= 2;
                kodik.get_or_insert(material);
            }
            _ => return Err(Error::Invalid),
        }
    }

    let genres = list(&title["genres"])?;
    let aliases = list(&title["aliases"])?;
    let name = text(&title["title_ru"])?;
    let mut names = vec![name];
    names.extend(title["title_en"].as_str());
    names.extend(title["title_orig"].as_str());
    for alias in aliases {
        names.push(text(alias)?);
    }
    let count = integer(&title["available_episodes"]).unwrap_or(0);
    let year = integer(&title["year"]);
    let mut summary = json!({
        "id":id, "provider":if provider & 1 != 0 {"anilibria"} else {"kodik"},
        "episodes_count":count, "year":year, "aliases":aliases, "genres":genres,
        "poster":title["poster"], "backdrop":title["backdrops"][0],
        "preview":title["preview"], "screenshot":title["screenshots"][0]
    });
    if let Some(material) = title["kodik_id"].as_str().or(kodik) {
        summary["kodik_id"] = json!(material);
    }
    for key in [
        "title_ru",
        "title_en",
        "synopsis",
        "format",
        "season",
        "status",
        "shikimori_id",
        "kinopoisk_id",
        "ratings",
        "variants",
    ] {
        summary[key] = title[key].clone();
    }
    let featured = title["synopsis"].as_str().is_some_and(|v| !v.is_empty())
        && ["backdrop", "preview", "screenshot"]
            .iter()
            .any(|k| summary[*k].is_string());
    let status = match title["status"].as_str() {
        Some("Онгоинг") => 1,
        Some("Завершён") => 2,
        _ => 0,
    };
    let era = match year {
        Some(2020..) => 1,
        Some(2010..=2019) => 2,
        Some(1..=2009) => 3,
        _ => 0,
    };
    // A movie with multiple episodes can match both length buttons.
    let length = i32::from(title["format"] == "MOVIE")
        | match count {
            2..=13 => 2,
            14..=26 => 4,
            27.. => 8,
            _ => 0,
        };
    db.prepare_cached("INSERT INTO titles VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")?
        .execute(params![
            id,
            normalize(&names.join(" ")),
            normalize(name),
            title["updated_at"].as_str().unwrap_or_default(),
            year,
            count,
            featured,
            provider,
            status,
            era,
            length,
            1.0 / (genres.len().max(1) as f64).sqrt(),
            primary_rating(&title["ratings"])
        ])?;
    db.prepare_cached("INSERT INTO summaries VALUES(?,?)")?
        .execute((id, summary.to_string()))?;
    db.prepare_cached("INSERT INTO details VALUES(?,?)")?
        .execute((id, title.to_string()))?;
    for genre in genres {
        db.prepare_cached("INSERT OR IGNORE INTO genres VALUES(?,?)")?
            .execute((id, text(genre)?))?;
    }
    for alias in lookup {
        db.prepare_cached("INSERT INTO aliases VALUES(?,?)")?
            .execute((id, alias))?;
    }
    for source in sources {
        insert_source(db, id, source)?;
    }
    Ok(())
}

fn player(item: &Value) -> Result<Option<&str>> {
    let link = &item["player"];
    if link.is_null() {
        return Ok(None);
    }
    let path = text(&link["path"])?;
    if link["origin_key"] != "kodik_player"
        || !["/seria/", "/serial/", "/video/"]
            .iter()
            .any(|p| path.starts_with(p))
        || path.contains('\\')
        || path.contains("://")
        || path.split(['/', '?', '#']).any(|s| s == ".." || s == ".")
    {
        return Err(Error::Invalid);
    }
    Ok(Some(path))
}

fn insert_source(db: &Connection, id: &str, source: &Value) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO sources(title_id,provider,material_id,available,player) VALUES(?,?,?,?,?)",
    )?
    .execute(params![
        id,
        text(&source["provider"])?,
        text(&source["material_id"])?,
        source["available"].as_bool(),
        player(source)?
    ])?;
    let material = db.last_insert_rowid();
    let translation = &source["translation"];
    if !translation.is_null() {
        if !translation.is_object() {
            return Err(Error::Invalid);
        }
        db.prepare_cached("INSERT INTO translations VALUES(?,?,?,?,?)")?
            .execute(params![
                material,
                translation["id"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| integer(&translation["id"]).map(|n| n.to_string())),
                translation["title"].as_str(),
                translation["type"].as_str(),
                source["quality"].as_str()
            ])?;
    }
    for season in list(&source["seasons"])? {
        db.prepare_cached("INSERT INTO seasons(source,label,available,player) VALUES(?,?,?,?)")?
            .execute(params![
                material,
                text(&season["label"])?,
                season["available"].as_bool(),
                player(season)?
            ])?;
        let season_key = db.last_insert_rowid();
        for episode in list(&season["episodes"])? {
            let episode_id = episode["id"]
                .as_str()
                .or_else(|| episode["label"].as_str())
                .ok_or(Error::Invalid)?;
            db.prepare_cached("INSERT INTO episodes VALUES(?,?,?,?,?)")?
                .execute(params![
                    season_key,
                    episode_id,
                    episode["label"].as_str(),
                    episode["available"].as_bool(),
                    player(episode)?
                ])?;
        }
    }
    Ok(())
}
