use super::artifact::{fingerprint, Lines, MAX_LINE, MAX_PLAIN};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use movex_shared::catalog::{Header, Manifest, SCHEMA_VERSION};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::RwLock,
};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, Semaphore};
use uuid::Uuid;

const HISTORY_SECONDS: i64 = 30 * 24 * 3600;

pub(super) struct Store {
    pub dir: PathBuf,
    pub view: RwLock<Vec<Manifest>>, // newest first, followed by the previous snapshot
    pub writer: Mutex<()>,
    pub delta_slots: std::sync::Arc<Semaphore>,
}

#[derive(Deserialize)]
struct Identity<'a> {
    title_id: &'a str,
}

pub(super) fn latest(db: &Connection) -> Result<Vec<Manifest>> {
    let mut stmt = db.prepare("SELECT manifest FROM edition ORDER BY revision DESC LIMIT 2")?;
    let mut rows = stmt.query([])?;
    let mut latest = Vec::new();
    while let Some(row) = rows.next()? {
        latest.push(serde_json::from_str(row.get_ref(0)?.as_str()?)?);
    }
    Ok(latest)
}

pub(super) fn snapshot_path(dir: &Path, m: &Manifest) -> PathBuf {
    dir.join(format!(
        "snapshot-{}-{}.jsonl.zst",
        m.dataset_id, m.revision
    ))
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<Self> {
        let marker = std::env::var("MOVEX_CATALOG_RESTORE_ID").ok();
        Self::open_after_restore(dir, marker.as_deref())
    }

    pub(super) fn open_after_restore(dir: PathBuf, marker: Option<&str>) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let store = Self {
            dir,
            view: RwLock::default(),
            writer: Mutex::default(),
            delta_slots: std::sync::Arc::new(Semaphore::new(4)),
        };
        let mut db = store.connect()?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS dataset(id INTEGER PRIMARY KEY CHECK(id=1), uuid TEXT NOT NULL, restore_id TEXT);
             CREATE TABLE IF NOT EXISTS edition(revision INTEGER PRIMARY KEY, published INTEGER NOT NULL, manifest TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS journal(title_id TEXT NOT NULL, revision INTEGER NOT NULL, body TEXT,
                PRIMARY KEY(title_id,revision)) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS journal_revision ON journal(revision,title_id);
             CREATE TABLE IF NOT EXISTS head(title_id TEXT PRIMARY KEY, revision INTEGER NOT NULL, hash BLOB NOT NULL, ordinal INTEGER NOT NULL) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS head_order ON head(ordinal);",
        )?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO dataset(id,uuid) VALUES(1,?)",
            [Uuid::new_v4().to_string()],
        )?;
        // A restore from an older backup must not reuse revision numbers seen by clients.
        // Set a fresh restore ID per such restore. Keeping the same value is restart-safe.
        if let Some(marker) = marker.filter(|s| !s.is_empty()) {
            if tx.execute(
                "UPDATE dataset SET uuid=?,restore_id=? WHERE restore_id IS NOT ?",
                params![Uuid::new_v4().to_string(), marker, marker],
            )? > 0
            {
                tx.execute_batch("DELETE FROM head; DELETE FROM journal; DELETE FROM edition;")?;
            }
        }
        let mut view = latest(&tx)?;
        if let Some(current) = view.first_mut() {
            store.prune(&tx, current, Utc::now().timestamp())?;
            if !store.valid_snapshot(current)? {
                store.repair_snapshot(&tx, current)?;
            }
        }
        if view.get(1).map(|p| store.valid_snapshot(p)).transpose()? == Some(false) {
            view.truncate(1);
        }
        tx.commit()?;
        store.install(view);
        Ok(store)
    }

    pub fn connect(&self) -> Result<Connection> {
        let db = Connection::open(self.dir.join("journal.sqlite"))?;
        db.execute_batch("PRAGMA synchronous=FULL; PRAGMA temp_store=FILE;")?;
        Ok(db)
    }

    fn valid_snapshot(&self, m: &Manifest) -> Result<bool> {
        let mut f = match File::open(snapshot_path(&self.dir, m)) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        Ok(f.metadata()?.len() == m.snapshot_bytes && fingerprint(&mut f)?.1 == m.snapshot_sha256)
    }

    fn repair_snapshot(&self, db: &Connection, m: &Manifest) -> Result<()> {
        let count = db.query_row("SELECT COUNT(*) FROM head", [], |r| r.get(0))?;
        let mut tmp = self.temporary()?;
        let header = Header {
            dataset_id: m.dataset_id.clone(),
            schema_version: SCHEMA_VERSION,
            from: None,
            to: m.revision,
            count,
        };
        let mut lines = Lines::new(tmp.as_file_mut(), &header)?;
        let mut stmt = db.prepare("SELECT h.title_id,j.body FROM head h JOIN journal j USING(title_id,revision) ORDER BY h.ordinal")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            lines.write(r.get_ref(0)?.as_str()?, Some(r.get_ref(1)?.as_str()?))?;
        }
        lines.finish()?;
        let (bytes, hash) = fingerprint(tmp.as_file_mut())?;
        ensure!(
            bytes == m.snapshot_bytes && hash == m.snapshot_sha256,
            "cannot restore immutable snapshot from journal"
        );
        self.persist(tmp, m)
    }

    fn temporary(&self) -> Result<NamedTempFile> {
        Ok(tempfile::Builder::new()
            .prefix("staging-")
            .tempfile_in(&self.dir)?)
    }

    fn persist(&self, tmp: NamedTempFile, m: &Manifest) -> Result<()> {
        tmp.as_file().sync_all()?;
        tmp.persist(snapshot_path(&self.dir, m))?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    fn install(&self, view: Vec<Manifest>) {
        let keep: Vec<_> = view.iter().map(|m| snapshot_path(&self.dir, m)).collect();
        *self.view.write().unwrap() = view;
        // Already-open downloads have their own handles. Cleanup can be retried on restart.
        let cleanup = || -> io::Result<()> {
            for entry in fs::read_dir(&self.dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if (name.starts_with("snapshot-") && name.ends_with(".jsonl.zst")
                    || name.starts_with("staging-"))
                    && !keep.contains(&entry.path())
                {
                    fs::remove_file(entry.path())?;
                }
            }
            Ok(())
        };
        if let Err(e) = cleanup() {
            tracing::warn!(error=%e, "catalog artifact cleanup deferred");
        }
    }

    fn prune(&self, db: &Connection, m: &mut Manifest, now: i64) -> Result<()> {
        let expired: Option<u64> = db.query_row(
            "SELECT max(revision) FROM edition WHERE published<=?",
            [now - HISTORY_SECONDS],
            |r| r.get(0),
        )?;
        if let Some(floor) = expired.filter(|rev| *rev > m.min_from) {
            // Keep the latest full object of unchanged titles for snapshot repair.
            db.execute("DELETE FROM journal WHERE revision<=? AND NOT EXISTS
                (SELECT 1 FROM head WHERE head.title_id=journal.title_id AND head.revision=journal.revision)", [floor])?;
            db.execute(
                "DELETE FROM edition WHERE revision<=? AND revision<?",
                params![floor, m.revision.saturating_sub(1)],
            )?;
            m.min_from = floor;
            db.execute(
                "UPDATE edition SET manifest=? WHERE revision=?",
                params![serde_json::to_string(m)?, m.revision],
            )?;
        }
        Ok(())
    }

    pub fn expire_history(&self) -> Result<()> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut view = latest(&tx)?;
        if let Some(current) = view.first_mut() {
            self.prune(&tx, current, Utc::now().timestamp())?;
        }
        tx.commit()?;
        *self.view.write().unwrap() = view;
        Ok(())
    }

    pub fn publish(&self, titles: &[String], now: DateTime<Utc>) -> Result<()> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = latest(&tx)?.into_iter().next();
        let revision = previous.as_ref().map_or(1, |m| m.revision + 1);
        let dataset_id: String = tx.query_row("SELECT uuid FROM dataset", [], |r| r.get(0))?;
        let mut heads: HashMap<String, Vec<u8>> = tx
            .prepare("SELECT title_id,hash FROM head")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut ordered = Vec::with_capacity(titles.len());
        let mut seen = HashSet::with_capacity(titles.len());
        let mut changed = false;
        let mut plain_bytes = 0u64;
        {
            let mut add =
                tx.prepare("INSERT INTO journal(title_id,revision,body) VALUES(?,?,?)")?;
            let mut head = tx.prepare("INSERT INTO head VALUES(?,?,?,?) ON CONFLICT(title_id) DO UPDATE SET revision=excluded.revision, hash=excluded.hash, ordinal=excluded.ordinal")?;
            for (ordinal, title) in titles.iter().enumerate() {
                plain_bytes += title.len() as u64;
                ensure!(
                    title.len() <= MAX_LINE && plain_bytes <= MAX_PLAIN,
                    "public catalog exceeds size limit"
                );
                let id = serde_json::from_str::<Identity>(title)?.title_id;
                ensure!(
                    !id.is_empty() && seen.insert(id),
                    "duplicate or empty title ID"
                );
                ensure!(
                    !title.contains(['\n', '\r']),
                    "expected one canonical JSON object per line"
                );
                ordered.push(id);
                let hash = Sha256::digest(title.as_bytes());
                if heads.remove(id).as_deref() == Some(&hash[..]) {
                    continue;
                }
                add.execute(params![id, revision, title])?;
                head.execute(params![id, revision, &hash[..], ordinal])?;
                changed = true;
            }
            for id in heads.keys() {
                changed = true;
                add.execute(params![id, revision, None::<String>])?;
                tx.execute("DELETE FROM head WHERE title_id=?", [id])?;
            }
        }

        let mut manifest = if previous.is_none() || changed {
            // Record the exact snapshot ordering so recovery reproduces the same byte stream.
            let mut rank =
                tx.prepare("UPDATE head SET ordinal=? WHERE title_id=? AND ordinal<>?")?;
            for (n, id) in ordered.iter().enumerate() {
                rank.execute(params![n, id, n])?;
            }
            let mut tmp = self.temporary()?;
            let header = Header {
                dataset_id: dataset_id.clone(),
                schema_version: SCHEMA_VERSION,
                from: None,
                to: revision,
                count: titles.len() as u64,
            };
            let mut lines = Lines::new(tmp.as_file_mut(), &header)?;
            for (id, body) in ordered.iter().zip(titles) {
                lines.write(id, Some(body))?;
            }
            lines.finish()?;
            let (snapshot_bytes, snapshot_sha256) = fingerprint(tmp.as_file_mut())?;
            let m = Manifest {
                dataset_id,
                schema_version: SCHEMA_VERSION,
                revision,
                min_from: previous.as_ref().map_or(0, |m| m.min_from),
                published_at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                snapshot_bytes,
                snapshot_sha256,
            };
            self.persist(tmp, &m)
                .context("persisting new catalog snapshot")?;
            tx.execute(
                "INSERT INTO edition VALUES(?,?,?)",
                params![revision, now.timestamp(), serde_json::to_string(&m)?],
            )?;
            m
        } else {
            previous.context("missing previous catalog edition")?
        };
        self.prune(&tx, &mut manifest, now.timestamp())?;
        let view = latest(&tx)?;
        tx.commit()?;
        self.install(view);
        Ok(())
    }
}
