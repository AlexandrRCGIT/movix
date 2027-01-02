use super::{import::normalize, Error, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Request {
    query: String,
    filters: Filters,
    weights: BTreeMap<String, f64>,
    offset: i64,
    limit: i64,
}

#[derive(Deserialize)]
struct Filters {
    genres: Vec<String>,
    source: u8,
    status: u8,
    era: u8,
    length: u8,
    #[serde(default)]
    rating: u8,
    sort: u8,
}

pub(super) fn summary(server: &str, data: &str) -> Result<Value> {
    let mut item: Value = serde_json::from_str(data).map_err(|_| Error::Invalid)?;
    let fields = item.as_object_mut().ok_or(Error::Invalid)?;
    let mut image = |key: &str, width: u32| {
        let id = fields.remove(key)?;
        let key = id.as_str().filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })?;
        Some(format!(
            "{}/api/v1/media/{key}/{width}",
            server.trim_end_matches('/')
        ))
    };
    let poster = image("poster", 480);
    let backdrop = image("backdrop", 1920);
    let preview = image("preview", 480);
    let screenshot = image("screenshot", 480);
    item["poster_url"] = json!(poster);
    item["backdrop"] = json!(backdrop.or(preview).or(screenshot));
    Ok(item)
}

pub(super) fn empty() -> Value {
    json!({"titles":[], "total":0, "featured":[], "genres":[],
        "counts":{"source":[0,0,0,0],"status":[0,0,0],"era":[0,0,0,0],"length":[0,0,0,0,0],"rating":[0,0,0,0,0]}})
}

fn bucket(counts: &mut [i64], mask: u8, n: i64) {
    counts[0] += n;
    for (index, value) in counts.iter_mut().skip(1).enumerate() {
        if mask & (1 << index) != 0 {
            *value += n;
        }
    }
}

pub(super) fn page(db: &Connection, server: &str, request: Value) -> Result<Value> {
    let req: Request = serde_json::from_value(request).map_err(|_| Error::Invalid)?;
    let f = req.filters;
    if !(1..=100).contains(&req.limit)
        || req.offset < 0
        || f.source > 3
        || f.status > 2
        || f.era > 3
        || f.length > 4
        || f.rating > 4
        || f.sort > 7
    {
        return Err(Error::Invalid);
    }
    // SQLite NOCASE folds ASCII only. Preserve the display spelling and merge
    // case variants from different providers, including existing databases.
    use rusqlite::functions::FunctionFlags;
    db.create_scalar_function(
        "genre_key",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get::<String>(0)?.trim().to_lowercase()),
    )?;
    let query = normalize(&req.query);
    let words = json!(query.split_whitespace().collect::<Vec<_>>()).to_string();
    let genres = json!(f.genres).to_string();
    // A row carries one bit per failed filter. Each facet ignores its own bit.
    let hits = "WITH words AS MATERIALIZED(SELECT value FROM json_each(?1)),
        selected AS MATERIALIZED(SELECT genre_key(value) AS value FROM json_each(?2)),
        hits AS (
        SELECT title_id,
           (source & ?3 != ?3) |
           ((?4 != 0 AND status != ?4) << 1) |
           ((?5 != 0 AND era != ?5) << 2) |
           ((?6 != 0 AND length & (1 << (?6-1)) = 0) << 3) |
           ((?7 != 0 AND coalesce(rating,0) < ?7+5) << 4) AS misses
        FROM titles AS t
        WHERE (?1='[]' OR NOT EXISTS (SELECT 1 FROM words WHERE instr(t.search,value)=0))
          AND (?2='[]' OR NOT EXISTS (SELECT 1 FROM selected AS g
              WHERE NOT EXISTS (SELECT 1 FROM genres WHERE title_id=t.title_id AND genre_key(genre)=g.value)))
    )";
    let args = params![words, genres, f.source, f.status, f.era, f.length, f.rating];
    let mut source = [0; 4];
    let mut status = [0; 3];
    let mut era = [0; 4];
    let mut rating = [0; 5];
    let mut length = [0; 5];
    let mut total = 0;
    let mut groups = db.prepare(&format!(
        "{hits}
        SELECT misses,source,status,era,length,count(*),
            min(4,max(0,cast(coalesce(rating,0) AS INTEGER)-5)) AS tier FROM hits JOIN titles USING(title_id)
        GROUP BY misses,source,status,era,length,tier"
    ))?;
    let mut rows = groups.query(args)?;
    while let Some(row) = rows.next()? {
        let misses: u8 = row.get(0)?;
        let providers: u8 = row.get(1)?;
        let state: u8 = row.get(2)?;
        let year: u8 = row.get(3)?;
        let n: i64 = row.get(5)?;
        if misses == 0 {
            total += n;
        }
        if misses & !1 == 0 {
            bucket(&mut source, providers | (u8::from(providers == 3) << 2), n);
        }
        if misses & !2 == 0 {
            bucket(&mut status, state, n);
        }
        if misses & !4 == 0 {
            bucket(&mut era, (1 << year) >> 1, n);
        }
        if misses & !16 == 0 {
            let tier: usize = row.get(6)?;
            for count in &mut rating[..=tier] {
                *count += n;
            }
        }
        if misses & !8 == 0 {
            bucket(&mut length, row.get(4)?, n);
        }
    }

    let mut genre_counts = db.prepare(&format!(
        "{hits}
        SELECT min(genre), count(DISTINCT CASE WHEN misses=0 THEN title_id END) FROM genres JOIN hits USING(title_id)
        GROUP BY genre_key(genre) ORDER BY count(DISTINCT title_id) DESC,min(genre)"
    ))?;
    let mut items = genre_counts
        .query_map(args, |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for selected in f.genres {
        if let Some((name, _)) = items
            .iter_mut()
            .find(|(name, _)| name.trim().to_lowercase() == selected.trim().to_lowercase())
        {
            *name = selected;
        } else {
            items.push((selected, 0));
        }
    }

    let order = match f.sort {
        1 => "year DESC,",
        2 => "year ASC NULLS LAST,",
        3 => "name,",
        4 => "episodes DESC,",
        5 => "coalesce(weight,0)*genre_factor DESC,",
        6 => "rating DESC NULLS LAST,",
        7 => "rating ASC NULLS LAST,",
        _ => "",
    };
    let scores = if f.sort == 5 {
        ", weights AS MATERIALIZED(SELECT key,value FROM json_each(?8)),
           scores AS (SELECT title_id,sum(value) AS weight FROM weights JOIN genres ON genre=key GROUP BY title_id)"
    } else {
        ""
    };
    let join_scores = if f.sort == 5 {
        "LEFT JOIN scores USING(title_id)"
    } else {
        ""
    };
    let mut listing = db.prepare(&format!(
        "{hits}{scores}
        SELECT (SELECT summary FROM summaries s WHERE s.title_id=t.title_id)
        FROM titles t JOIN hits USING(title_id) {join_scores}
        WHERE misses=0 ORDER BY {order} stamp DESC,title_id LIMIT ?9 OFFSET ?10"
    ))?;
    let results = listing.query(params![
        words,
        genres,
        f.source,
        f.status,
        f.era,
        f.length,
        f.rating,
        json!(req.weights).to_string(),
        req.limit,
        req.offset
    ])?;
    let titles = read_cards(server, results)?;
    let mut heroes = db.prepare(
        "SELECT summary FROM titles JOIN summaries USING(title_id) WHERE featured=1 ORDER BY stamp DESC,title_id LIMIT 5",
    )?;
    let featured = read_cards(server, heroes.query([])?)?;
    Ok(
        json!({"titles":titles, "total":total,"featured":featured,"genres":items,
        "counts":{"source":source,"status":status,"era":era,"length":length,"rating":rating}}),
    )
}

fn read_cards(server: &str, mut rows: rusqlite::Rows<'_>) -> Result<Vec<Value>> {
    let mut titles = Vec::new();
    while let Some(row) = rows.next()? {
        titles.push(summary(
            server,
            row.get_ref(0)?.as_str().map_err(|_| Error::Invalid)?,
        )?);
    }
    Ok(titles)
}
