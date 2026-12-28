use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const BACKGROUND_RETRY_SECS: i64 = 3600;
const REQUEST_RETRY_SECS: i64 = 3;

pub(super) struct Store {
    db: Connection,
    budget: i64,
}

pub(super) struct Job {
    pub id: String,
    pub url: String,
    pub widths: Vec<u32>,
}

impl Store {
    pub fn open(path: &Path, budget: i64) -> Result<Self> {
        ensure!(budget > 0, "invalid image budget");
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA auto_vacuum=FULL;
             PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS jobs (
                 id TEXT NOT NULL, width INTEGER NOT NULL, url TEXT NOT NULL,
                 hash TEXT, due INTEGER, PRIMARY KEY(id,width)
             );
             CREATE INDEX IF NOT EXISTS pending ON jobs(due) WHERE due IS NOT NULL;
             CREATE INDEX IF NOT EXISTS original ON jobs(hash,width) WHERE hash IS NOT NULL;
             CREATE TABLE IF NOT EXISTS variants (
                 hash TEXT NOT NULL, width INTEGER NOT NULL, data BLOB NOT NULL,
                 accessed INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(hash,width)
             );
             CREATE INDEX IF NOT EXISTS lru ON variants(accessed);
             CREATE TABLE IF NOT EXISTS usage (id INTEGER PRIMARY KEY, bytes INTEGER NOT NULL);
             INSERT OR IGNORE INTO usage VALUES(1,0);
             CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON variants BEGIN
                 UPDATE usage SET bytes=bytes+length(new.data);
             END;
             CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON variants BEGIN
                 UPDATE usage SET bytes=bytes-length(old.data);
             END;",
        )?;
        // Legacy imports queued every cover. Keep cached data and live requests
        // (due=0). The next import will schedule eligible covers again.
        if db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 0 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                 UPDATE jobs SET due=NULL WHERE due>0 AND hash IS NULL;
                 PRAGMA user_version=1;
                 COMMIT;",
            )?;
        }
        let mut store = Self { db, budget };
        store.trim()?;
        Ok(store)
    }

    pub fn enqueue(&mut self, batch: &[super::Registration]) -> Result<()> {
        let tx = self.db.transaction()?;
        {
            // Batch catalog pages into one commit. Full imports can contain millions of previews.
            let mut insert = tx.prepare_cached(
                "INSERT INTO jobs(id,url,width,due)
                 VALUES(?1,?2,?3,CASE WHEN ?4 THEN unixepoch() END)
                 ON CONFLICT(id,width) DO UPDATE SET due=excluded.due
                 WHERE jobs.hash IS NULL AND jobs.due IS NULL AND excluded.due IS NOT NULL",
            )?;
            for item in batch {
                for width in item.widths {
                    insert.execute(params![item.id, item.url, width, item.eager])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
    fn register(&mut self, url: &str, widths: &'static [u32]) -> Result<String> {
        let item = super::Registration::new(url.into(), widths, true);
        let id = item.id.clone();
        self.enqueue(&[item])?;
        Ok(id)
    }

    #[cfg(test)]
    pub fn next(&self) -> Result<Option<Job>> {
        self.next_excluding(&[])
    }

    // Keep jobs durable until commit. Only client requests (due=0) run in parallel.
    pub fn next_excluding(&self, active: &[String]) -> Result<Option<Job>> {
        let mut rows = self.db.prepare_cached(
            "SELECT id,url,width FROM jobs WHERE id=(
                SELECT id FROM jobs WHERE due<=CASE WHEN ?1 THEN unixepoch() ELSE 0 END
                AND id NOT IN (SELECT value FROM json_each(?2))
                ORDER BY due LIMIT 1
             ) AND due IS NOT NULL ORDER BY width",
        )?;
        let mut rows = rows.query(params![active.is_empty(), serde_json::to_string(active)?])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let mut job = Job {
            id: row.get(0)?,
            url: row.get(1)?,
            widths: vec![row.get(2)?],
        };
        while let Some(row) = rows.next()? {
            job.widths.push(row.get(2)?);
        }
        Ok(Some(job))
    }

    pub fn postpone(&self, id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE jobs SET due=unixepoch()+?2 WHERE id=?1 AND due IS NOT NULL",
            params![id, BACKGROUND_RETRY_SECS],
        )?;
        Ok(())
    }

    pub fn save(&mut self, id: &str, hash: &str, variants: Vec<(u32, Vec<u8>)>) -> Result<()> {
        let tx = self.db.transaction()?;
        for (width, data) in variants {
            ensure!(
                data.len() as i64 <= self.budget,
                "variant exceeds cache budget"
            );
            tx.execute(
                "INSERT OR IGNORE INTO variants(hash,width,data,accessed)
                 VALUES(?1,?2,?3,CASE WHEN (SELECT due FROM jobs WHERE id=?4 AND width=?2)=0
                                      THEN unixepoch() ELSE 0 END)",
                params![hash, width, data, id],
            )?;
            tx.execute(
                "UPDATE jobs SET hash=?1,due=NULL WHERE id=?2 AND width=?3",
                params![hash, id, width],
            )?;
        }
        tx.commit()?;
        self.trim()
    }

    pub fn bytes(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT bytes FROM usage WHERE id=1", [], |row| row.get(0))?)
    }

    fn trim(&mut self) -> Result<()> {
        // Never-read variants sort first. Keep jobs so evictions are recoverable on demand.
        while self.bytes()? > self.budget {
            ensure!(
                self.db.execute(
                    "DELETE FROM variants WHERE rowid=(
                     SELECT rowid FROM variants ORDER BY accessed LIMIT 1
                 )",
                    [],
                )? == 1,
                "image cache usage counter inconsistent"
            );
        }
        Ok(())
    }

    pub fn resolve(&self, id: &str, width: u32) -> Result<Option<String>> {
        let ready = self
            .db
            .query_row(
                "SELECT hash FROM jobs JOIN variants USING(hash,width) WHERE id=?1 AND width=?2",
                params![id, width],
                |row| row.get(0),
            )
            .optional()?;
        if ready.is_none() {
            // A visible image can retry within Artwork's retry window. Leave
            // unrequested failures on the hourly schedule and coalesce polls.
            self.db.execute(
                "UPDATE jobs SET due=0 WHERE id=?1 AND width=?2
                 AND (due IS NULL OR due BETWEEN 1 AND unixepoch()+?3)",
                params![id, width, BACKGROUND_RETRY_SECS - REQUEST_RETRY_SECS],
            )?;
        }
        Ok(ready)
    }

    pub fn read(&self, hash: &str, width: u32) -> Result<Option<Vec<u8>>> {
        let data = self
            .db
            .query_row(
                "SELECT data FROM variants WHERE hash=?1 AND width=?2",
                params![hash, width],
                |row| row.get(0),
            )
            .optional()?;
        if data.is_some() {
            self.db.execute(
                "UPDATE variants SET accessed=unixepoch()
                 WHERE hash=?1 AND width=?2 AND accessed<unixepoch()-60",
                params![hash, width],
            )?;
        } else {
            self.db.execute(
                "UPDATE jobs SET due=0 WHERE rowid=(
                SELECT rowid FROM jobs WHERE hash=?1 AND width=?2 AND due IS NULL LIMIT 1)",
                params![hash, width],
            )?;
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_backfill_becomes_lazy_until_promoted_or_requested() -> Result<()> {
        let path = tempfile::tempdir()?;
        let file = path.path().join("queue.db");
        let mut store = Store::open(&file, 100)?;
        let url = "https://aniliberty.top/old";
        let id = store.register(url, &[240, 480, 800])?;
        store.save(&id, "cached", vec![(240, vec![1])])?;
        store.resolve(&id, 480)?;
        store.db.execute_batch("PRAGMA user_version=0;")?;
        drop(store);

        let mut store = Store::open(&file, 100)?;
        assert_eq!(store.read("cached", 240)?, Some(vec![1]));
        assert_eq!(store.next()?.unwrap().widths, [480]);
        store.save(&id, "cached", vec![(480, vec![2])])?;
        assert!(store.next()?.is_none());
        store.register(url, &[240, 480, 800])?;
        assert_eq!(store.next()?.unwrap().widths, [800]);
        Ok(())
    }

    #[test]
    fn queue_survives_restart_and_merges_widths_without_resetting_backoff() -> Result<()> {
        let path = tempfile::tempdir()?;
        let file = path.path().join("queue.db");
        let mut store = Store::open(&file, 100)?;
        let url = "https://aniliberty.top/shared";
        let id = store.register(url, &[480])?;
        assert_eq!(id, store.register(url, &[240, 480, 800])?);
        assert!(store.resolve(&id, 480)?.is_none());
        drop(store);
        let mut store = Store::open(&file, 100)?;
        let job = store.next()?.unwrap();
        assert_eq!(job.id, id);
        assert_eq!(job.widths, [240, 480, 800]);
        store.postpone(&id)?;
        store.register(url, &[480])?;
        assert!(store.resolve(&id, 480)?.is_none());
        assert!(store.next()?.is_none());
        Ok(())
    }

    #[test]
    fn requested_poster_retries_before_background_backoff_expires() -> Result<()> {
        let mut store = Store::open(Path::new(":memory:"), 100)?;
        let id = store.register("https://shikimori.io/poster.jpg", &[240, 480, 800])?;
        store.postpone(&id)?;
        assert!(store.resolve(&id, 480)?.is_none());
        assert!(store.next()?.is_none());
        store
            .db
            .execute("UPDATE jobs SET due=due-?1", [REQUEST_RETRY_SECS + 1])?;
        assert!(store.next()?.is_none());
        assert!(store.resolve(&id, 480)?.is_none());
        let job = store.next()?.unwrap();
        assert_eq!(job.id, id);
        assert_eq!(job.widths, [240, 480, 800]);
        Ok(())
    }

    #[test]
    fn client_demand_precedes_backfill_and_never_queues_unknown_urls() -> Result<()> {
        let mut store = Store::open(Path::new(":memory:"), 100)?;
        let poster = store.register("https://aniliberty.top/backlog", &[240, 480, 800])?;
        let preview =
            super::super::Registration::new("https://i.kodikres.com/episode".into(), &[480], false);
        let id = preview.id.clone();
        store.enqueue(&[preview])?;
        assert!(store.resolve("unknown", 240)?.is_none());
        assert_eq!(store.next()?.unwrap().id, poster);
        assert!(store.resolve(&id, 480)?.is_none());
        let next = store.next()?.unwrap();
        assert_eq!(next.id, id);
        assert_eq!(next.widths, [480]);
        assert!(store.next_excluding(std::slice::from_ref(&id))?.is_none());
        store.resolve(&poster, 480)?;
        let other = store.next_excluding(&[id])?.unwrap();
        assert_eq!(other.id, poster);
        assert_eq!(other.widths, [240, 480, 800]);
        Ok(())
    }

    #[test]
    fn deduplicates_content_and_restores_only_requested_evicted_variants() -> Result<()> {
        let mut store = Store::open(Path::new(":memory:"), 6)?;
        let first = store.register("https://aniliberty.top/a", &[240, 480])?;
        let second = store.register("https://aniliberty.top/b", &[480])?;
        store.save(&first, "a", vec![(240, vec![1, 2]), (480, vec![3, 4, 5])])?;
        store.save(&second, "a", vec![(480, vec![3, 4, 5])])?;
        assert_eq!(store.bytes()?, 5);
        assert_eq!(store.resolve(&second, 480)?.as_deref(), Some("a"));
        assert_eq!(store.read("a", 480)?, Some(vec![3, 4, 5]));
        let third = store.register("https://aniliberty.top/c", &[240])?;
        store.save(&third, "c", vec![(240, vec![6, 7, 8])])?;
        assert_eq!(store.bytes()?, 6);
        assert_eq!(store.read("a", 480)?, Some(vec![3, 4, 5]));
        assert!(store.next()?.is_none());
        assert!(store.resolve(&first, 240)?.is_none());
        assert_eq!(store.next()?.unwrap().widths, [240]);
        assert!(store.save(&first, "a", vec![(240, vec![0; 7])]).is_err());
        assert_eq!(store.bytes()?, 6);
        Ok(())
    }
}
