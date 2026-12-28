//! Each account has its own SQLite file. The outbox survives an ambiguous HTTP result:
//! replay exactly the same request before pulling or preparing another operation.
use movex_shared::{validate_library_patch, LibraryChanges, LibraryOperation, LibraryRecord};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};

type Fields = Map<String, Value>;
type DbResult<T> = rusqlite::Result<T>;

#[derive(Default, Debug, Serialize, Deserialize)]
struct Entry {
    server: LibraryRecord,
    edits: Fields,
    conflicts: BTreeSet<String>,
    // Guest imports are a separate choice so rejecting one preserves pending account edits.
    guest: Fields,
}

impl Entry {
    fn effective(&self) -> Fields {
        let mut fields = self.server.fields.clone();
        for (k, v) in &self.edits {
            if v.is_null() {
                fields.remove(k);
            } else {
                fields.insert(k.clone(), v.clone());
            }
        }
        fields
    }

    fn set(&mut self, field: String, value: Value, in_flight: bool) {
        if self.server.fields.get(&field).unwrap_or(&Value::Null) == &value && !in_flight {
            self.edits.remove(&field);
            self.conflicts.remove(&field);
        } else {
            self.edits.insert(field, value);
        }
    }

    fn receive(&mut self, record: LibraryRecord, acknowledged: Option<&Fields>) {
        if record.revision < self.server.revision {
            return;
        }
        self.edits.retain(|field, local| {
            let remote = record.fields.get(field).unwrap_or(&Value::Null);
            if local == remote {
                self.conflicts.remove(field);
                return false;
            }
            let own_write = acknowledged.is_some_and(|p| p.get(field) == Some(remote));
            if !own_write && self.server.fields.get(field).unwrap_or(&Value::Null) != remote {
                self.conflicts.insert(field.clone());
            }
            true
        });
        self.server = record;
    }
}

fn db(dir: &Path) -> Result<Connection, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("library.sqlite")).map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_secs(8))
        .map_err(|e| e.to_string())?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY, entry TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS sync_state(singleton INTEGER PRIMARY KEY CHECK(singleton=1),cursor INTEGER NOT NULL, flight TEXT, guest_merged INTEGER NOT NULL DEFAULT 0);
        INSERT OR IGNORE INTO sync_state(singleton,cursor) VALUES(1,0);").map_err(|e| e.to_string())?;
    Ok(conn)
}

fn transaction<T>(dir: &Path, f: impl FnOnce(&Connection) -> DbResult<T>) -> Result<T, String> {
    let mut conn = db(dir)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let value = f(&tx).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(value)
}

fn decode<T: serde::de::DeserializeOwned>(data: String) -> DbResult<T> {
    serde_json::from_str(&data).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn encode<T: Serialize>(v: &T) -> DbResult<String> {
    serde_json::to_string(v).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn entry(conn: &Connection, id: &str) -> DbResult<Entry> {
    let data: Option<String> = conn
        .query_row("SELECT entry FROM records WHERE id=?1", [id], |r| r.get(0))
        .optional()?;
    match data {
        Some(data) => decode(data),
        None => Ok(Entry {
            server: LibraryRecord {
                title_id: id.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    }
}

fn save(conn: &Connection, e: &Entry) -> DbResult<()> {
    conn.execute("INSERT INTO records(id,entry) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET entry=excluded.entry",
        params![e.server.title_id,encode(e)?])?;
    Ok(())
}

fn entries(conn: &Connection) -> DbResult<Vec<Entry>> {
    let mut stmt = conn.prepare("SELECT entry FROM records ORDER BY id")?;
    let rows = stmt.query_map([], |r| decode(r.get(0)?))?;
    rows.collect()
}

fn flight(conn: &Connection) -> DbResult<Option<LibraryOperation>> {
    let data: Option<String> = conn.query_row("SELECT flight FROM sync_state", [], |r| r.get(0))?;
    data.map(decode).transpose()
}

fn cursor(conn: &Connection) -> DbResult<i64> {
    conn.query_row("SELECT cursor FROM sync_state", [], |r| r.get(0))
}

fn view(conn: &Connection) -> DbResult<Value> {
    let mut records = Vec::new();
    let mut conflicts = Vec::new();
    let mut pending = 0;
    for e in entries(conn)? {
        let mut fields = e.effective();
        pending += e.edits.len();
        for field in &e.conflicts {
            conflicts.push(json!({"title_id":e.server.title_id,"field":field,"local":e.edits.get(field),"remote":e.server.fields.get(field)}));
        }
        for (field, v) in &e.guest {
            if !e.conflicts.contains(field) {
                conflicts.push(json!({"title_id":e.server.title_id,"field":field,"local":v,"remote":fields.get(field)}));
            }
        }
        if fields.keys().any(|k| k != "summary" && k != "legacy") {
            fields.insert("title_id".into(), json!(e.server.title_id));
            records.push(fields);
        }
    }
    Ok(json!({"records":records,"conflicts":conflicts,"pending":pending,"revision":cursor(conn)?}))
}

pub fn snapshot(dir: &Path) -> Result<Value, String> {
    transaction(dir, view)
}

/// Import once, including the completion marker in the same SQLite transaction.
/// A failed import must leave both the old WebView data and guest library intact.
pub fn import_guest(dir: &Path, records: Vec<Value>) -> Result<(), String> {
    transaction(dir, |conn| {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS imports(source TEXT PRIMARY KEY)")?;
        if conn.execute("INSERT OR IGNORE INTO imports VALUES('webview')", [])? == 0 {
            return Ok(());
        }
        for item in records {
            let Value::Object(mut fields) = item else {
                return Err(rusqlite::Error::InvalidQuery);
            };
            let Some(Value::String(id)) = fields.remove("title_id") else {
                return Err(rusqlite::Error::InvalidQuery);
            };
            if id.trim().is_empty() || id.len() > 512 || !validate_library_patch(&fields) {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let mut e = entry(conn, &id)?;
            let existing = e.effective();
            for (key, value) in fields {
                if !existing.contains_key(&key) {
                    e.set(key, value, false);
                }
            }
            save(conn, &e)?;
        }
        Ok(())
    })
}

pub fn change(dir: &Path, id: &str, patch: Value) -> Result<Value, String> {
    if id.trim().is_empty()
        || id.len() > 512
        || !(patch.is_null() || patch.as_object().is_some_and(validate_library_patch))
    {
        return Err("invalid library change".into());
    }
    transaction(dir, |conn| {
        let mut e = entry(conn, id)?;
        let sending = flight(conn)?.filter(|op| op.title_id == id);
        let patch = match patch {
            Value::Object(p) => p,
            _ => e
                .effective()
                .into_iter()
                .map(|(key, _)| key)
                .chain(e.edits.keys().cloned())
                .map(|k| (k, Value::Null))
                .collect(),
        };
        for (k, v) in patch {
            let in_flight = sending.as_ref().is_some_and(|op| op.patch.contains_key(&k));
            e.set(k, v, in_flight);
        }
        save(conn, &e)?;
        view(conn)
    })
}

pub fn resolve(dir: &Path, id: &str, field: &str, use_local: bool) -> Result<Value, String> {
    transaction(dir, |conn| {
        let mut e = entry(conn, id)?;
        if e.conflicts.remove(field) {
            if !use_local {
                e.edits.remove(field);
            }
        } else if let Some(guest) = e.guest.remove(field) {
            if use_local {
                let sending = flight(conn)?
                    .is_some_and(|op| op.title_id == id && op.patch.contains_key(field));
                e.set(field.into(), guest, sending);
            }
        }
        save(conn, &e)?;
        view(conn)
    })
}

pub fn merge_guest(dir: &Path, guest: &Path) -> Result<Value, String> {
    let guests = transaction(guest, entries)?;
    transaction(dir, |conn| {
        if !conn.query_row("SELECT guest_merged FROM sync_state", [], |r| {
            r.get::<_, bool>(0)
        })? {
            for source in guests {
                let mut e = entry(conn, &source.server.title_id)?;
                let existing = e.effective();
                for (field, value) in source.effective() {
                    match existing.get(&field) {
                        None if !e.edits.contains_key(&field) => e.set(field, value, false),
                        Some(other) if other == &value => (),
                        _ => {
                            e.guest.insert(field, value);
                        }
                    }
                }
                save(conn, &e)?;
            }
            conn.execute("UPDATE sync_state SET guest_merged=1", [])?;
        }
        view(conn)
    })
}

/// Migrate legacy provider keys after the catalog has identified their canonical title.
/// Keep a source with unresolved choices until the user resolves them. Both writes and
/// the source tombstone are committed together before the network queue can see them.
pub fn rekey(dir: &Path, aliases: &[(String, String)]) -> Result<(), String> {
    transaction(dir, |conn| {
        let flight = flight(conn)?;
        for (old, new) in aliases {
            if old == new
                || new.is_empty()
                || flight
                    .as_ref()
                    .is_some_and(|op| &op.title_id == old || &op.title_id == new)
            {
                continue;
            }
            let mut source = entry(conn, old)?;
            let fields = source.effective();
            if fields.is_empty() || !source.conflicts.is_empty() || !source.guest.is_empty() {
                continue;
            }
            let mut target = entry(conn, new)?;
            let existing = target.effective();
            // Only stage one incoming choice per field at a time.
            if fields
                .iter()
                .any(|(k, v)| target.guest.get(k).is_some_and(|already| already != v))
            {
                continue;
            }
            for (field, value) in fields {
                if existing.get(&field).is_some_and(|v| v != &value)
                    || target.edits.get(&field) == Some(&Value::Null)
                {
                    target.guest.insert(field.clone(), value);
                } else {
                    target.set(field.clone(), value, false);
                }
                source.set(field, Value::Null, false);
            }
            save(conn, &target)?;
            save(conn, &source)?;
        }
        Ok(())
    })
}

fn next_operation(conn: &Connection) -> DbResult<Option<LibraryOperation>> {
    if let Some(op) = flight(conn)? {
        return Ok(Some(op));
    }
    let mut stmt = conn.prepare(
        "SELECT entry FROM records WHERE json_extract(entry,'$.edits') != '{}' ORDER BY id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let e: Entry = decode(row.get(0)?)?;
        let patch: Fields = e
            .edits
            .into_iter()
            .filter(|(k, _)| !e.conflicts.contains(k))
            .collect();
        if !patch.is_empty() {
            let op = LibraryOperation::new(e.server.title_id, e.server.revision, patch);
            conn.execute("UPDATE sync_state SET flight=?1", [encode(&op)?])?;
            return Ok(Some(op));
        }
    }
    Ok(None)
}

fn finish(
    conn: &Connection,
    op: &LibraryOperation,
    record: LibraryRecord,
    success: bool,
) -> DbResult<()> {
    let mut e = entry(conn, &op.title_id)?;
    e.receive(record, success.then_some(&op.patch));
    save(conn, &e)?;
    conn.execute("UPDATE sync_state SET flight=NULL", [])?;
    Ok(())
}

fn checked(response: reqwest::Response, conflict_ok: bool) -> Result<reqwest::Response, String> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("unauthorized".into());
    }
    if status.is_success() || conflict_ok && status == reqwest::StatusCode::CONFLICT {
        return Ok(response);
    }
    Err(format!("library HTTP {}", status.as_u16()))
}

async fn send(
    dir: &Path,
    http: &reqwest::Client,
    server: &str,
    token: &str,
    op: &LibraryOperation,
) -> Result<(), String> {
    let response = http
        .post(format!("{server}/api/library/operations"))
        .bearer_auth(token)
        .json(op)
        .send()
        .await
        .map_err(|_| "library network error")?;
    let response = checked(response, true)?;
    let success = response.status().is_success();
    let record: LibraryRecord = response
        .json()
        .await
        .map_err(|_| "invalid library operation response")?;
    if record.title_id != op.title_id
        || record.revision < op.base_revision
        || success && record.revision == op.base_revision
    {
        return Err("invalid library revision".into());
    }
    transaction(dir, |conn| finish(conn, op, record, success))
}

async fn pull(dir: &Path, http: &reqwest::Client, server: &str, token: &str) -> Result<(), String> {
    // A transient intermediate server value can match an unsent local change. Only
    // reconcile against the last known state, even when revisions span several pages.
    let mut after = transaction(dir, cursor)?;
    let mut latest = BTreeMap::new();
    loop {
        let response = http
            .get(format!("{server}/api/library/changes"))
            .query(&[("after", after)])
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| "library network error")?;
        let page: LibraryChanges = checked(response, false)?
            .json()
            .await
            .map_err(|_| "invalid library changes response")?;
        let mut last = after;
        for r in page.records {
            if last.checked_add(1) != Some(r.revision) {
                return Err("invalid library change sequence".into());
            }
            last = r.revision;
            latest.insert(r.title_id.clone(), r);
        }
        if page.has_more && after == last {
            return Err("empty library change page".into());
        }
        after = last;
        if !page.has_more {
            break;
        }
    }
    transaction(dir, |conn| {
        for (_, record) in latest {
            let mut e = entry(conn, &record.title_id)?;
            e.receive(record, None);
            save(conn, &e)?;
        }
        conn.execute("UPDATE sync_state SET cursor=?1", [after])?;
        Ok(())
    })
}

pub async fn sync(
    dir: &Path,
    http: &reqwest::Client,
    server: &str,
    access_token: &str,
) -> Result<Value, String> {
    static SYNC: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = SYNC.lock().await;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("library-sync.lock"))
        .map_err(|e| e.to_string())?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return snapshot(dir),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.to_string()),
    }
    let server = server.trim_end_matches('/');
    if let Some(op) = transaction(dir, flight)? {
        send(dir, http, server, access_token, &op).await?;
    }
    pull(dir, http, server, access_token).await?;
    let mut pushed = false;
    while let Some(op) = transaction(dir, next_operation)? {
        send(dir, http, server, access_token, &op).await?;
        pushed = true;
    }
    if pushed {
        pull(dir, http, server, access_token).await?;
    }
    snapshot(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    fn record(r: i64, v: Value) -> LibraryRecord {
        LibraryRecord {
            title_id: "mx:1".into(),
            revision: r,
            fields: v.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn ambiguous_ack_replays_identical_operation_and_preserves_newer_edit() {
        let dir = tempdir().unwrap();
        let p = dir.path();
        change(p, "mx:1", json!({"progress":{"position_sec":90}})).unwrap();
        let first = transaction(p, next_operation).unwrap().unwrap();
        change(p, "mx:1", json!({"progress":null,"favorite":true})).unwrap();
        let replay = transaction(p, next_operation).unwrap().unwrap();
        assert_eq!(json!(first), json!(replay));
        transaction(p, |c| {
            finish(
                c,
                &first,
                record(1, json!({"progress":{"position_sec":90}})),
                true,
            )
        })
        .unwrap();
        let next = transaction(p, next_operation).unwrap().unwrap();
        assert_eq!(next.base_revision, 1);
        assert_eq!(json!(next.patch), json!({"favorite":true,"progress":null}));
    }

    #[test]
    fn independent_fields_rebase_but_seek_preserves_both_choices() {
        let dir = tempdir().unwrap();
        let p = dir.path();
        change(
            p,
            "mx:1",
            json!({"favorite":true,"progress":{"position_sec":10}}),
        )
        .unwrap();
        let first = transaction(p, next_operation).unwrap().unwrap();
        transaction(p, |c| {
            finish(
                c,
                &first,
                record(
                    2,
                    json!({"status":"planned","progress":{"position_sec":90}}),
                ),
                false,
            )
        })
        .unwrap();
        let view = snapshot(p).unwrap();
        assert_eq!(
            view["conflicts"][0],
            json!({"title_id":"mx:1","field":"progress","local":{"position_sec":10},"remote":{"position_sec":90}})
        );
        let next = transaction(p, next_operation).unwrap().unwrap();
        assert_eq!(json!(next.patch), json!({"favorite":true}));
        transaction(p, |c| {
            finish(
                c,
                &next,
                record(
                    3,
                    json!({"status":"planned","favorite":true,"progress":{"position_sec":90}}),
                ),
                true,
            )
        })
        .unwrap();
        resolve(p, "mx:1", "progress", true).unwrap();
        let rewind = transaction(p, next_operation).unwrap().unwrap();
        assert_eq!(rewind.patch["progress"]["position_sec"], 10);
        assert_eq!(rewind.base_revision, 3);
    }

    #[test]
    fn guest_import_and_alias_move_keep_disagreements() {
        let guest = tempdir().unwrap();
        let account = tempdir().unwrap();
        let p = account.path();
        change(
            guest.path(),
            "old",
            json!({"status":"planned","favorite":true}),
        )
        .unwrap();
        change(p, "old", json!({"status":"on_hold"})).unwrap();
        let merged = merge_guest(p, guest.path()).unwrap();
        assert_eq!(merged["conflicts"].as_array().unwrap().len(), 1);
        resolve(p, "old", "status", false).unwrap();
        assert_eq!(
            merge_guest(p, guest.path()).unwrap()["conflicts"],
            json!([])
        );
        change(p, "mx:1", json!({"status":"watching"})).unwrap();
        rekey(p, &[("old".into(), "mx:1".into())]).unwrap();
        let v = snapshot(p).unwrap();
        assert_eq!(
            v["records"],
            json!([{"title_id":"mx:1","status":"watching","favorite":true}])
        );
        assert_eq!(v["conflicts"][0]["local"], "on_hold");
        assert_eq!(
            resolve(p, "mx:1", "status", true).unwrap()["records"][0]["status"],
            "on_hold"
        );
        assert_eq!(
            change(p, "mx:1", Value::Null).unwrap()["records"],
            json!([])
        );
    }

    /// Run against a disposable migrated PostgreSQL-backed MoveX server.
    #[tokio::test]
    #[ignore = "set MOVEX_ACCOUNT_TEST_SERVER to an isolated local server"]
    async fn two_devices_merge_offline_changes_and_logout_revokes_only_one_session() {
        let url = std::env::var("MOVEX_ACCOUNT_TEST_SERVER").unwrap();
        let http = reqwest::Client::new();
        let creds =
            json!({"username":format!("test-{}",rand::random::<u64>()),"password":"test-password"});
        async fn auth(http: &reqwest::Client, url: &str, route: &str, creds: &Value) -> Value {
            http.post(format!("{url}/api/auth/{route}"))
                .json(creds)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap()
        }
        let first = auth(&http, &url, "register", &creds).await;
        let second = auth(&http, &url, "login", &creds).await;
        let a = first["access_token"].as_str().unwrap();
        let b = second["access_token"].as_str().unwrap();
        let devices = [tempdir().unwrap(), tempdir().unwrap()];
        let (one, two) = (devices[0].path(), devices[1].path());
        change(
            one,
            "mx:1",
            json!({"status":"watching","progress":{"position_sec":30}}),
        )
        .unwrap();
        sync(one, &http, &url, a).await.unwrap();
        sync(two, &http, &url, b).await.unwrap();
        change(
            one,
            "mx:1",
            json!({"favorite":true,"progress":{"position_sec":90}}),
        )
        .unwrap();
        change(
            two,
            "mx:1",
            json!({"status":"completed","progress":{"position_sec":10}}),
        )
        .unwrap();

        // Simulate process exit between a committed HTTP request and the local acknowledgement.
        let op = transaction(one, next_operation).unwrap().unwrap();
        let operations = format!("{url}/api/library/operations");
        let applied = http
            .post(&operations)
            .bearer_auth(a)
            .json(&op)
            .send()
            .await
            .unwrap();
        assert_eq!(applied.status(), 200);
        let replayed = sync(one, &http, &url, a).await.unwrap();
        assert_eq!(replayed["revision"], 2);
        let stale = LibraryOperation::new(
            "mx:1".into(),
            1,
            json!({"watched":true}).as_object().unwrap().clone(),
        );
        let conflict = http
            .post(&operations)
            .bearer_auth(b)
            .json(&stale)
            .send()
            .await
            .unwrap();
        assert_eq!(conflict.status(), 409);
        assert_eq!(conflict.json::<Value>().await.unwrap()["revision"], 2);

        let now = sync(two, &http, &url, b).await.unwrap();
        assert_eq!(now["conflicts"][0]["remote"]["position_sec"], 90);
        assert_eq!(now["conflicts"][0]["local"]["position_sec"], 10);
        assert_eq!(now["records"][0]["favorite"], true);
        resolve(two, "mx:1", "progress", true).unwrap();
        sync(two, &http, &url, b).await.unwrap();
        assert_eq!(
            sync(one, &http, &url, a).await.unwrap()["records"][0]["progress"]["position_sec"],
            10
        );

        // A stored revision matching an unsent change must not consume it when a
        // later revision from the same pull contains a different remote value.
        change(one, "mx:1", json!({"status":"on_hold"})).unwrap();
        change(two, "mx:1", json!({"status":"on_hold"})).unwrap();
        sync(two, &http, &url, b).await.unwrap();
        change(two, "mx:1", json!({"status":"planned"})).unwrap();
        sync(two, &http, &url, b).await.unwrap();
        let latest = sync(one, &http, &url, a).await.unwrap();
        assert_eq!(latest["conflicts"][0]["local"], "on_hold");
        assert_eq!(latest["conflicts"][0]["remote"], "planned");
        resolve(one, "mx:1", "status", false).unwrap();
        let other_creds =
            json!({"username":format!("test-{}",rand::random::<u64>()),"password":"test-password"});
        let other = auth(&http, &url, "register", &other_creds).await;
        let other_dir = tempdir().unwrap();
        assert_eq!(
            sync(
                other_dir.path(),
                &http,
                &url,
                other["access_token"].as_str().unwrap()
            )
            .await
            .unwrap()["records"],
            json!([])
        );
        change(two, "mx:1", Value::Null).unwrap();
        sync(two, &http, &url, b).await.unwrap();
        assert_eq!(
            sync(one, &http, &url, a).await.unwrap()["records"],
            json!([])
        );

        let old = json!({"anime_id":"123","provider":"legacy","episode_number":4,"position_sec":90,"duration_sec":100});
        http.put(format!("{url}/api/history"))
            .bearer_auth(b)
            .json(&old)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let migrated = sync(two, &http, &url, b).await.unwrap();
        assert_eq!(migrated["records"][0]["episode:1:4"]["watched"], true);
        rekey(two, &[("legacy:123".into(), "mx:1".into())]).unwrap();
        sync(two, &http, &url, b).await.unwrap();
        let history: Value = http
            .get(format!("{url}/api/history"))
            .bearer_auth(b)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["anime_id"], "123");

        assert_eq!(
            http.post(format!("{url}/api/auth/logout"))
                .bearer_auth(a)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
        change(one, "mx:2", json!({"favorite":true})).unwrap();
        assert_eq!(sync(one, &http, &url, a).await.unwrap_err(), "unauthorized");
        assert_eq!(snapshot(one).unwrap()["pending"], 1);
        let denied = http
            .post(format!("{url}/api/auth/refresh"))
            .json(&json!({"refresh_token":first["refresh_token"]}))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), 401);
        let renewed = auth(
            &http,
            &url,
            "refresh",
            &json!({"refresh_token":second["refresh_token"]}),
        )
        .await;
        sync(one, &http, &url, renewed["access_token"].as_str().unwrap())
            .await
            .unwrap();
    }
}
