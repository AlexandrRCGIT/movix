//! One independent SQLite database per normalized server directory.
mod import;
mod query;

use movex_shared::catalog::Manifest;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::path::Path;
use std::sync::RwLock;

const DB: &str = "catalog.sqlite";

// A reader holds the same file for the entire request, including all its counts.
// Build snapshots outside this lock. Windows requires closed files at replacement.
static ACTIVE: RwLock<()> = RwLock::new(());
static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid")]
    Invalid,
    #[error("storage")]
    Database(#[from] rusqlite::Error),
    #[error("storage")]
    File(#[from] std::io::Error),
    #[error("storage")]
    Lock,
}

type Result<T> = std::result::Result<T, Error>;
type Revision = (String, u64, i64);

fn read<T>(dir: &Path, f: impl FnOnce(&Connection) -> Result<T>) -> Result<Option<T>> {
    let _guard = ACTIVE.read().map_err(|_| Error::Lock)?;
    let path = dir.join(DB);
    if !path.try_exists()? {
        return Ok(None);
    }
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 0 {
        let mut writer = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        import::upgrade(&tx)?;
        tx.commit()?;
    }
    // Consistent data across all statements, even during a delta import.
    let tx = db.unchecked_transaction()?;
    f(&tx).map(Some)
}

fn revision(db: &Connection) -> Result<Revision> {
    Ok(db.query_row(
        "SELECT dataset, revision, applied_at FROM publication",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?)
}

pub fn state(dir: &Path) -> std::result::Result<Option<Revision>, String> {
    read(dir, revision).map_err(|e| e.to_string())
}

pub fn apply(
    dir: &Path,
    file: &Path,
    manifest: &Manifest,
    from: Option<u64>,
    progress: impl Fn(u8),
) -> std::result::Result<(), String> {
    import::apply(dir, file, manifest, from, progress).map_err(|e| e.to_string())
}

pub fn page(dir: &Path, server: &str, request: Value) -> std::result::Result<Value, String> {
    read(dir, |db| query::page(db, server, request))
        .map(|v| v.unwrap_or_else(query::empty))
        .map_err(|e| e.to_string())
}

pub(crate) struct Preview {
    db: Connection,
    pub total: u64,
}
impl Preview {
    pub fn load(file: std::fs::File, manifest: &Manifest) -> Option<Self> {
        import::preview(file, manifest).ok()
    }
    pub fn page(&self, server: &str, request: Value) -> std::result::Result<Value, String> {
        query::page(&self.db, server, request).map_err(|e| e.to_string())
    }
    pub fn title(&self, id: &str) -> std::result::Result<Value, String> {
        read_title(&self.db, id)
            .map(|v| v.unwrap_or(Value::Null))
            .map_err(|e| e.to_string())
    }
}
fn read_title(db: &Connection, id: &str) -> Result<Option<Value>> {
    let body: Option<String> = db
        .query_row(
            "SELECT document FROM aliases JOIN details USING(title_id) WHERE alias=?",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    body.map(|v| serde_json::from_str(&v).map_err(|_| Error::Invalid))
        .transpose()
}
pub fn title(dir: &Path, id: &str) -> std::result::Result<Value, String> {
    read(dir, |db| read_title(db, id))
        .map(|v| v.flatten().unwrap_or(Value::Null))
        .map_err(|e| e.to_string())
}

pub fn resolve(dir: &Path, server: &str, ids: Vec<String>) -> std::result::Result<Value, String> {
    read(dir, |db| {
        let mut statement =
            db.prepare("SELECT summary FROM aliases JOIN summaries USING(title_id) WHERE alias=?")?;
        let mut result = serde_json::Map::new();
        for id in ids {
            let item: Option<String> = statement.query_row([&id], |r| r.get(0)).optional()?;
            if let Some(item) = item {
                result.insert(id, query::summary(server, &item)?);
            }
        }
        Ok(Value::Object(result))
    })
    .map(|v| v.unwrap_or_else(|| serde_json::json!({})))
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
