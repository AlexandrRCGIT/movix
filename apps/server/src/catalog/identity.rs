use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};
use sqlx::{Sqlite, Transaction};

use super::{Result, ANI, KODIK};

fn names(row: &Value) -> Vec<String> {
    let (Some(year), Some(format)) = (row["year"].as_u64(), row["format"].as_str()) else {
        return Vec::new();
    };
    ["title_ru", "title_en"]
        .iter()
        .filter_map(|k| row[*k].as_str())
        .map(|title| {
            let name: String = title
                .to_lowercase()
                .replace('ё', "е")
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect();
            format!("{year}/{format}/{name}")
        })
        .collect()
}

fn material_key(row: &Value) -> String {
    format!(
        "{}:{}",
        row["provider"].as_str().unwrap(),
        row["id"].as_str().unwrap()
    )
}

fn key(row: &Value, field: &str, prefix: &str) -> Option<String> {
    row[field].as_str().map(|s| format!("{prefix}:{s}"))
}

pub(super) fn groups(mut rows: Vec<Value>) -> BTreeMap<String, Vec<Value>> {
    let links: BTreeMap<String, Option<String>> =
        serde_json::from_str(include_str!("../catalog-links.json")).expect("catalog links");
    let mut kp_shiki: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut name_index: HashMap<String, BTreeSet<(String, Option<String>)>> = HashMap::new();
    let mut kodik_versions: HashMap<String, BTreeSet<(String, String)>> = HashMap::new();
    for row in &mut rows {
        if row["provider"] == ANI {
            if let Some(shiki) = links.get(row["id"].as_str().unwrap()) {
                row["shikimori_id"] = json!(shiki);
            }
        } else if let Some(shiki) = key(row, "shikimori_id", "s") {
            kodik_versions
                .entry(shiki.clone())
                .or_default()
                .insert((row["year"].to_string(), row["format"].to_string()));
            if let Some(kp) = key(row, "kinopoisk_id", "k") {
                kp_shiki.entry(kp).or_default().insert(shiki);
            }
        }
    }
    let mut strong = Vec::with_capacity(rows.len());
    for row in &rows {
        let shiki = key(row, "shikimori_id", "s").filter(|s| {
            row["provider"] != ANI
                || !kodik_versions.get(s).is_some_and(|versions| {
                    !row["year"].is_null()
                        && !row["format"].is_null()
                        && !versions.contains(&(row["year"].to_string(), row["format"].to_string()))
                })
        });
        let kp = key(row, "kinopoisk_id", "k");
        let primary = shiki.or_else(|| {
            kp.map(|kp| {
                kp_shiki
                    .get(&kp)
                    .filter(|s| s.len() == 1)
                    .and_then(|s| s.first())
                    .cloned()
                    .unwrap_or(kp)
            })
        });
        if row["provider"] == KODIK {
            if let Some(primary) = &primary {
                for name in names(row) {
                    name_index.entry(name).or_default().insert((
                        primary.clone(),
                        row["season"].as_str().map(str::to_lowercase),
                    ));
                }
            }
        }
        strong.push(primary);
    }
    let mut result = BTreeMap::new();
    for (mut row, primary) in rows.into_iter().zip(strong) {
        let reviewed_separate = row["provider"] == ANI
            && links
                .get(row["id"].as_str().unwrap())
                .is_some_and(Option::is_none);
        let id = (if reviewed_separate { None } else { primary })
            .or_else(|| {
                if reviewed_separate || row["provider"] != ANI {
                    return None;
                }
                let candidates: BTreeSet<_> = names(&row)
                    .iter()
                    .filter_map(|n| name_index.get(n))
                    .flatten()
                    .filter(|(_, season)| {
                        season
                            .as_deref()
                            .zip(row["season"].as_str())
                            .is_none_or(|(a, b)| a == b.to_lowercase())
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                (candidates.len() == 1).then(|| candidates.into_iter().next().unwrap())
            })
            .unwrap_or_else(|| material_key(&row));
        row["shikimori_id"] = json!(id.strip_prefix("s:"));
        result.entry(id).or_insert_with(Vec::new).push(row);
    }
    result
}

fn legacy_id(row: &Value, group: &str) -> String {
    if row["provider"] == ANI {
        row["id"].as_str().unwrap().into()
    } else if group.starts_with("s:") || group.starts_with("k:") {
        format!("kodik:{group}")
    } else {
        format!(
            "kodik:{}",
            names(row)
                .first()
                .cloned()
                .unwrap_or_else(|| row["id"].as_str().unwrap().to_string())
        )
    }
}

fn public_title(
    mut rows: Vec<Value>,
    title_id: &str,
    group: &str,
    legacy: BTreeSet<String>,
) -> Value {
    // Listing IDs on the legacy endpoint must continue to launch the provider.
    let first = &rows[0];
    let mut title = json!({"title_id":title_id,"provider":first["provider"],"id":legacy_id(first,group),
         "legacy_ids":legacy,
        "kodik_id":rows.iter().find(|r|r["provider"]==KODIK).map(|r| &r["id"]),
        "variants":rows.iter().filter(|r|r["provider"]==ANI).map(|r|json!({"id":r["id"],"title":r["title_ru"]})).collect::<Vec<_>>()});
    for field in [
        "title_ru",
        "title_en",
        "title_orig",
        "year",
        "season",
        "format",
        "synopsis",
        "status",
        "duration",
        "age",
        "next_episode",
        "shikimori_id",
        "kinopoisk_id",
        "imdb_id",
        "episodes_count",
        "poster",
        "preview",
        "dates",
        "descriptions",
        "genres",
        "backdrops",
        "ratings",
        "franchise",
        "related",
        "studios",
        "countries",
        "screenshots",
    ] {
        title[field] = rows
            .iter()
            .map(|r| &r[field])
            .find(|v| {
                !v.is_null()
                    && !v.as_array().is_some_and(Vec::is_empty)
                    && !v.as_object().is_some_and(|o| o.is_empty())
            })
            .cloned()
            .unwrap_or(Value::Null);
    }
    title["genres"] = json!(rows
        .iter()
        .flat_map(|r| r["genres"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>());
    let mut aliases = BTreeSet::new();
    for r in &rows {
        aliases.extend(
            r["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
        for k in ["title_ru", "title_en", "title_orig"] {
            if let Some(v) = r[k].as_str().filter(|v| v != &title[k]) {
                aliases.insert(v.to_owned());
            }
        }
    }
    if let Some(label) = match title["shikimori_id"].as_str() {
        Some("54791") => Some("Дарованный: Микс Хираги"),
        Some("58222") => Some("Дарованный: К океану"),
        Some("35086") => Some("Облачный смех: Гайдэн"),
        Some("35425") => Some("Облачный смех: Гайдэн 3"),
        _ => None,
    } {
        if let Some(original) = title["title_ru"].as_str() {
            aliases.insert(original.into());
        }
        title["title_ru"] = json!(label);
    }
    title["aliases"] = json!(aliases);
    movex_shared::catalog::normalize_title_names(&mut title);
    let mut available = BTreeSet::new();
    for row in &rows {
        for season in row["seasons"].as_array().into_iter().flatten() {
            for episode in season["episodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| e["available"] == true)
            {
                if let (Some(s), Some(e)) = (season["label"].as_str(), episode["label"].as_str()) {
                    available.insert((s, e));
                }
            }
        }
    }
    title["available_episodes"] = json!(available.len());
    title["updated_at"] = json!(rows.iter().filter_map(|r| r["updated_at"].as_str()).max());
    for row in &mut rows {
        row.as_object_mut().unwrap().remove("id");
    }
    title["sources"] = Value::Array(rows);
    title
}

// Identity assignments survive disappearance. When previously separate groups
// meet, the earliest allocated active identity wins and the old IDs redirect.
pub(super) async fn rebuild(tx: &mut Transaction<'_, Sqlite>) -> Result<bool> {
    // Match using compact summaries. Only changed groups need their episodes
    // loaded; serialize a single group at a time even on the first full import.
    let keys = sqlx::query_scalar::<_,String>(
        "SELECT json_object('id',id,'provider',source,'generation',generation,
          'shikimori_id',json_extract(data,'$.shikimori_id'),'kinopoisk_id',json_extract(data,'$.kinopoisk_id'),
          'year',json_extract(data,'$.year'),'format',json_extract(data,'$.format'),'season',json_extract(data,'$.season'),
          'title_ru',json_extract(data,'$.title_ru'),'title_en',json_extract(data,'$.title_en')) FROM collector_material
          WHERE misses<2 ORDER BY source,id").fetch_all(&mut **tx).await?.into_iter()
        .map(|s|serde_json::from_str(&s)).collect::<serde_json::Result<_>>()?;
    let mut stamps: HashMap<i64, String> = sqlx::query_as::<_, (i64, String)>(
        "SELECT title,signature FROM collector_object WHERE until IS NULL",
    )
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let seq: i64 = sqlx::query_scalar("SELECT coalesce(max(seq),0)+1 FROM collector_edition")
        .fetch_one(&mut **tx)
        .await?;
    let mut changed = false;
    let previous: HashMap<String, i64> =
        sqlx::query_as::<_, (String, i64)>("SELECT material,title FROM collector_member")
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();
    let mut aliases: HashMap<i64, BTreeSet<String>> = HashMap::new();
    let mut alias_owner: HashMap<String, i64> =
        sqlx::query_as::<_, (String, i64)>("SELECT alias,title FROM collector_alias")
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();
    for (alias, owner) in &alias_owner {
        aliases.entry(*owner).or_default().insert(alias.to_owned());
    }
    let mut used = BTreeSet::new();

    for (group, rows) in groups(keys) {
        let prior: BTreeSet<_> = rows
            .iter()
            .filter_map(|r| previous.get(&material_key(r)).copied())
            .filter(|n| !used.contains(n))
            .collect();
        let number = if let Some(number) = prior.first() {
            *number
        } else {
            sqlx::query("INSERT INTO collector_identity DEFAULT VALUES")
                .execute(&mut **tx)
                .await?
                .last_insert_rowid()
        };
        used.insert(number);
        for old in prior.iter().copied().skip(1) {
            sqlx::query("UPDATE collector_member SET title=? WHERE title=?")
                .bind(number)
                .bind(old)
                .execute(&mut **tx)
                .await?;
            sqlx::query("UPDATE collector_alias SET title=? WHERE title=?")
                .bind(number)
                .bind(old)
                .execute(&mut **tx)
                .await?;
            for alias in aliases.remove(&old).unwrap_or_default() {
                alias_owner.insert(alias.clone(), number);
                aliases.entry(number).or_default().insert(alias);
            }
            used.insert(old);
        }
        let title_id = format!("mx:{number}");
        let mut visible = Vec::new();
        for row in &rows {
            let member = material_key(row);
            if previous.get(&member) != Some(&number) {
                sqlx::query("INSERT INTO collector_member VALUES (?,?) ON CONFLICT(material) DO UPDATE SET title=excluded.title")
                    .bind(&member).bind(number).execute(&mut **tx).await?;
            }
            let old = legacy_id(row, &group);
            for alias in [&member, &old, &title_id] {
                if !alias_owner.contains_key(alias) {
                    sqlx::query("INSERT INTO collector_alias VALUES (?,?)")
                        .bind(alias)
                        .bind(number)
                        .execute(&mut **tx)
                        .await?;
                    alias_owner.insert(alias.clone(), number);
                    aliases.entry(number).or_default().insert(alias.clone());
                }
            }
        }
        let mut legacy = aliases.get(&number).cloned().unwrap_or_default();
        legacy.remove(&title_id);
        let signature = serde_json::to_string(&(
            &group,
            &legacy,
            rows.iter()
                .map(|r| (material_key(r), &r["generation"], &r["shikimori_id"]))
                .collect::<Vec<_>>(),
        ))?;
        let old = stamps.remove(&number);
        if old.as_deref() == Some(&signature) {
            continue;
        }
        for row in rows {
            let raw: String =
                sqlx::query_scalar("SELECT data FROM collector_material WHERE source=? AND id=?")
                    .bind(row["provider"].as_str())
                    .bind(row["id"].as_str())
                    .fetch_one(&mut **tx)
                    .await?;
            let mut item: Value = serde_json::from_str(&raw)?;
            item["shikimori_id"] = row["shikimori_id"].clone();
            if item["available"] != false {
                visible.push(item);
            }
        }
        if visible.is_empty() && old.is_none() {
            continue;
        }
        let next = if visible.is_empty() {
            None
        } else {
            let value = public_title(visible, &title_id, &group, legacy);
            Some((
                value["updated_at"].as_str().unwrap_or_default().to_owned(),
                serde_json::to_string(&value)?,
            ))
        };
        if let Some((_, body)) = next.as_ref() {
            if old.is_some() && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM collector_object WHERE title=? AND until IS NULL AND body=?)")
                .bind(number).bind(body).fetch_one(&mut **tx).await? {
                sqlx::query("UPDATE collector_object SET signature=? WHERE title=? AND until IS NULL").bind(signature).bind(number).execute(&mut **tx).await?;
                continue;
            }
        }
        changed = true;
        if old.is_some() {
            close_object(tx, number, seq).await?;
        }
        if let Some((stamp, body)) = next {
            sqlx::query(
                "INSERT INTO collector_object(title,since,body,stamp,signature) VALUES (?,?,?,?,?)",
            )
            .bind(number)
            .bind(seq)
            .bind(body)
            .bind(stamp)
            .bind(signature)
            .execute(&mut **tx)
            .await?;
        }
    }
    for number in stamps.into_keys() {
        changed = true;
        close_object(tx, number, seq).await?;
    }
    if changed || seq == 1 {
        sqlx::query("INSERT INTO collector_edition(seq) VALUES(?)")
            .bind(seq)
            .execute(&mut **tx)
            .await?;
    }
    Ok(changed)
}

async fn close_object(tx: &mut Transaction<'_, Sqlite>, number: i64, seq: i64) -> Result<()> {
    sqlx::query("UPDATE collector_object SET until=? WHERE title=? AND until IS NULL")
        .bind(seq)
        .bind(number)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
