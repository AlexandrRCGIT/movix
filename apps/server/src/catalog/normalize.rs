use std::collections::BTreeSet;

use chrono::{Datelike, Utc};
use serde_json::{json, Value};

use super::{Result, ANI, KODIK};
use crate::media::Artwork;

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn scalar(v: &Value) -> &Value {
    if v.is_array() || v.is_object() {
        &Value::Null
    } else {
        v
    }
}

fn first<'a>(values: &[&'a Value]) -> Option<&'a str> {
    values.iter().find_map(|v| text(v))
}

fn id(v: &Value) -> Option<String> {
    text(v)
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn external_id(v: &Value) -> Option<String> {
    id(v)?
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n.to_string())
}

fn named(v: &Value) -> &Value {
    if v.is_object() {
        ["name", "title", "label", "description", "value"]
            .iter()
            .find_map(|k| v.get(k).filter(|n| n.is_string()))
            .unwrap_or(&Value::Null)
    } else {
        v
    }
}

fn strings(values: &[&Value]) -> Vec<String> {
    let mut result = BTreeSet::new();
    for v in values {
        if let Some(items) = v.as_array() {
            result.extend(
                items
                    .iter()
                    .filter_map(|item| text(named(item)))
                    .map(str::to_owned),
            );
        } else if let Some(s) = text(named(v)) {
            result.insert(s.into());
        }
    }
    result.into_iter().collect()
}

// Never allow arbitrary JSON objects through from a provider. Their shapes may
// contain stream URLs, credentials or other session data even in a detail response.
fn fields(v: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|k| {
                let v = v.get(k)?;
                (v.is_number() || v.is_boolean() || v.is_string()).then(|| ((*k).into(), v.clone()))
            })
            .collect(),
    )
}

pub(crate) fn player_path(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.contains('\\') || raw.chars().any(char::is_control) {
        return None;
    }
    let url = if raw.starts_with("//") {
        reqwest::Url::parse(&format!("https:{raw}")).ok()?
    } else if raw.starts_with('/')
        || ["video/", "seria/", "serial/"]
            .iter()
            .any(|p| raw.starts_with(p))
    {
        reqwest::Url::parse("https://relative.invalid/")
            .ok()?
            .join(raw)
            .ok()?
    } else {
        reqwest::Url::parse(raw).ok()?
    };
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path = url.path();
    if !["/serial/", "/seria/", "/video/"]
        .iter()
        .any(|p| path.strip_prefix(p).is_some_and(|s| !s.is_empty()))
        || path.contains("//")
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
    {
        return None;
    }
    // Reject traversal before URL normalization too.
    let before_query = raw.split(['?', '#']).next()?;
    if before_query.split('/').any(|p| matches!(p, "." | "..")) || before_query.contains('%') {
        return None;
    }
    let mut pairs: Vec<_> = url
        .query_pairs()
        .filter(|(k, v)| {
            matches!(k.as_ref(), "season" | "episode" | "translation")
                && !v.is_empty()
                && v.bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    pairs.sort();
    let mut path = path.to_owned();
    for (i, (k, v)) in pairs.iter().enumerate() {
        path.push(if i == 0 { '?' } else { '&' });
        path.push_str(k);
        path.push('=');
        path.push_str(v);
    }
    if let Some(fragment) = url.fragment().filter(|s| {
        s.strip_prefix("t=")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }) {
        path.push('#');
        path.push_str(fragment);
    }
    Some(path)
}

fn player(v: &Value) -> Value {
    json!(text(v)
        .and_then(player_path)
        .map(|path| json!({"origin_key":"kodik_player","path":path})))
}

fn prefetch_artwork(year: &Value, ongoing: bool, ratings: &[Value]) -> bool {
    const POPULAR_VOTES: u64 = 10_000;
    let year = year.as_i64().or_else(|| text(year)?.parse().ok());
    ongoing
        || year == Some(i64::from(Utc::now().year()))
        || ratings
            .iter()
            .any(|r| r["votes"].as_u64().unwrap_or_default() >= POPULAR_VOTES)
}

#[test]
fn artwork_prefetch_is_selective() {
    let old = json!(1999);
    assert!(!prefetch_artwork(&old, false, &[json!({"votes":9999})]));
    assert!(!prefetch_artwork(&Value::Null, false, &[]));
    assert!(prefetch_artwork(&old, true, &[]));
    assert!(prefetch_artwork(
        &json!(Utc::now().year().to_string()),
        false,
        &[]
    ));
    assert!(prefetch_artwork(&old, false, &[json!({"votes":10000})]));
}

fn resource(v: &Value, kind: Artwork, ani: bool) -> Option<String> {
    let value = if v.is_object() {
        first(&[
            &v["optimized"]["preview"],
            &v["optimized"]["src"],
            &v["preview"],
            &v["src"],
        ])?
    } else {
        text(v)?
    };
    let url = if value.starts_with("//") {
        format!("https:{value}")
    } else if ani && value.starts_with('/') {
        format!("https://aniliberty.top{value}")
    } else {
        value.into()
    };
    crate::media::register(&url, kind)
}

fn images(v: &Value, kind: Artwork, ani: bool) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| resource(p, kind, ani))
        .collect()
}

fn restricted(v: &Value) -> bool {
    v["is_blocked_by_geo"] == true
        || v["is_blocked_by_copyrights"] == true
        || v["is_blocked"] == true
        || v["blocked"] == true
        || v["available"] == false
        || v["is_available"] == false
}

fn label(v: &Value) -> Option<String> {
    text(v)
        .map(str::to_owned)
        .or_else(|| v.is_number().then(|| v.to_string()))
}

fn kodik_seasons(v: &Value, material_available: bool) -> Vec<Value> {
    let mut seasons = Vec::new();
    for (s, season) in v["seasons"].as_object().into_iter().flatten() {
        let block = &v["blocked_seasons"][s];
        let available = material_available && !restricted(season) && block != "all";
        let mut episodes = Vec::new();
        for (e, ep) in season["episodes"].as_object().into_iter().flatten() {
            let blocked = block
                .as_array()
                .is_some_and(|ids| ids.iter().any(|n| label(n).as_deref() == Some(e)));
            let link = player(if ep.is_string() { ep } else { &ep["link"] });
            episodes.push(json!({"id":id(&ep["id"]).unwrap_or_else(|| format!("{s}/{e}")),
                "label":e, "title":scalar(&ep["title"]), "date":first(&[&ep["aired_at"],&ep["released_at"]]),
                "duration":scalar(&ep["duration"]), "available":available && !blocked && !restricted(ep) && !link.is_null(),
                "player":link, "screenshots":images(&ep["screenshots"],Artwork::Still,false),
                "preview":resource(&ep["preview"],Artwork::Still,false),
                "opening":fields(&ep["opening"], &["start","stop","end"]), "ending":fields(&ep["ending"], &["start","stop","end"])
            }));
        }
        let playable =
            available && (episodes.is_empty() || episodes.iter().any(|ep| ep["available"] == true));
        seasons.push(json!({"label":s, "available":playable, "player":player(&season["link"]),"episodes":episodes}));
    }
    seasons
}

fn kodik(v: &Value) -> Result<Value> {
    let m = &v["material_data"];
    let mid = id(&v["id"]).ok_or("missing Kodik material ID")?;
    let title =
        first(&[&v["title"], &m["anime_title"], &m["title"]]).ok_or("missing Kodik title")?;
    let source_available = !restricted(v) && v["blocked_seasons"] != "all";
    let seasons = kodik_seasons(v, source_available);
    let available =
        source_available && (seasons.is_empty() || seasons.iter().any(|s| s["available"] == true));
    let ratings: Vec<_> = ["shikimori", "kinopoisk", "imdb", "mydramalist"].into_iter().filter_map(|kind| {
        let score = m.get(format!("{kind}_rating"))?;
        (!score.is_null()).then(||json!({"source":kind,"score":scalar(score),"votes":([format!("{kind}_votes"),format!("{kind}_rating_votes"),format!("{kind}_rating_count")]).iter().find_map(|k|m[k].as_u64())}))
    }).collect();
    let eager = prefetch_artwork(
        &v["year"],
        first(&[&m["anime_status"], &m["all_status"]]) == Some("ongoing"),
        &ratings,
    );
    let mut data = json!({
        "id":mid,"material_id":mid,"provider":KODIK,"shikimori_id":external_id(&v["shikimori_id"]),
        "kinopoisk_id":external_id(&v["kinopoisk_id"]),"imdb_id":scalar(&v["imdb_id"]),"mdl_id":external_id(&v["mdl_id"]),
        "title_ru":title, "title_orig":scalar(&v["title_orig"]),"title_en":first(&[&m["title_en"],&m["anime_title_eng"],&v["title_orig"]]),
        "aliases":strings(&[&m["title_en"],&m["title_jp"],&m["anime_title_eng"],&v["other_title"],&m["other_titles"],&m["other_titles_en"],&m["other_titles_jp"],&m["anime_title"],&m["title"]]),
        "year":scalar(&v["year"]),"format":first(&[&m["anime_kind"]]).unwrap_or(if v["type"]=="anime" {"movie"} else {"tv"}).to_uppercase(),
        "season":scalar(&m["season"]),"genres":strings(&[&m["genres"],&m["anime_genres"],&m["all_genres"]]),
        "synopsis":first(&[&m["description"],&m["anime_description"]]),"descriptions":fields(m,&["description","anime_description"]),
        "status":match first(&[&m["anime_status"],&m["all_status"]]) {Some("ongoing")=>Some("Онгоинг"),Some("released")=>Some("Завершён"),s=>s},
        "dates":fields(m,&["premiere_world","premiere_ru","premiere_digital","aired_at","released_at","anime_aired_at","anime_released_at"]),
        "next_episode":first(&[&m["next_episode_at"],&m["anime_next_episode_at"]]),"duration":scalar(&m["duration"]),"studios":strings(&[&m["anime_studios"]]),"countries":strings(&[&m["countries"]]),
        "age":fields(m,&["minimal_age","rating_mpaa","rating_mpaa_kinopoisk"]),"ratings":ratings,
        "franchise":strings(&[&m["franchise"],&m["franchises"]]),"related":relations(&m["related"]),
        "episodes_count":scalar(&m["episodes_total"]),"episodes_aired":scalar(&m["episodes_aired"]),"poster":resource(m.get("anime_poster_url").filter(|p|p.is_string()).unwrap_or(&m["poster_url"]),Artwork::Poster { eager },false),
        "screenshots":images(&v["screenshots"],Artwork::Still,false),"backdrops":images(&m["screenshots"],Artwork::Background { eager },false),
        "translation":fields(&v["translation"], &["id","title","type"]),"quality":scalar(&v["quality"]),"player":player(&v["link"]),
        "seasons":seasons,"available":available,"blocked_countries":strings(&[&v["blocked_countries"]]),"created_at":scalar(&v["created_at"])
    });
    data["available_episodes"] = json!(episode_count(&data));
    Ok(data)
}

fn relations(v: &Value) -> Vec<Value> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            fields(
                r,
                &[
                    "id",
                    "title",
                    "name",
                    "relation",
                    "type",
                    "season",
                    "year",
                    "shikimori_id",
                ],
            )
        })
        .collect()
}

fn episode_count(v: &Value) -> usize {
    v["seasons"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["episodes"].as_array().into_iter().flatten())
        .filter(|e| e["available"] == true)
        .count()
}

fn ani(v: &Value) -> Result<Value> {
    let eager = prefetch_artwork(&v["year"], v["is_ongoing"] == true, &[]);
    let mid = external_id(&v["id"]).ok_or("missing AniLibria release ID")?;
    let mut data = json!({
        "id":mid,"material_id":mid,"provider":ANI,"shikimori_id":external_id(&v["shikimori"]["id"]), "kinopoisk_id":external_id(&v["kinopoisk_id"]),"imdb_id":scalar(&v["imdb_id"]),
        "title_ru":scalar(&v["name"]["main"]),"title_en":scalar(&v["name"]["english"]),"title_orig":scalar(&v["name"]["original"]),
        "aliases":strings(&[&v["name"]["alternative"],&v["name"]["original"],&v["names"]]),
        "year":scalar(&v["year"]),"format":text(&v["type"]["value"]).map(str::to_uppercase),"season":scalar(&v["season"]["description"]),
        "genres":strings(&[&v["genres"]]),"synopsis":scalar(&v["description"]),"episodes_count":scalar(&v["episodes_total"]),
        "dates":fields(v,&["publish_day","fresh_at","aired_at","released_at","created_at"]),"next_episode":scalar(&v["next_episode_at"]),
        "status":v["is_ongoing"].as_bool().map(|b| if b {"Онгоинг"}else{"Завершён"}),
        "duration":scalar(&v["average_duration_of_episode"]),"age":fields(&v["age_rating"],&["value","label","description"]),
        "studios":strings(&[&v["studios"]]),"countries":strings(&[&v["countries"]]),"franchise":strings(&[&v["franchises"],&v["franchise"]]),"related":relations(&v["related"]),
        "poster":resource(&v["poster"],Artwork::Poster { eager },true),"backdrops":images(&v["background_covers"],Artwork::Background { eager },true),
        "latest_episode":fields(&v["latest_episode"],&["id","ordinal","name","aired_at","updated_at"]),"preview":resource(&v["latest_episode"]["preview"],Artwork::Still,true),"release_id":mid,
        "available":!restricted(v),"blocked_countries":strings(&[&v["blocked_countries"]]),"updated_at":first(&[&v["updated_at"], &v["fresh_at"]])
    });
    if let Some(torrents) = v["torrents"].as_array() {
        data["torrents"] = json!(torrents
            .iter()
            .map(|t| {
                let mut torrent = fields(
                    t,
                    &["id", "label", "size", "description", "episodes", "filename"],
                );
                torrent["quality"] = named(&t["quality"]).clone();
                torrent["codec"] = named(&t["codec"]).clone();
                torrent
            })
            .collect::<Vec<_>>());
    }
    if let Some(episodes) = v["episodes"].as_array() {
        let mut seasons = std::collections::BTreeMap::<String, Vec<Value>>::new();
        for ep in episodes {
            let eid = id(&ep["id"]).ok_or("missing AniLibria episode ID")?;
            let s = label(&ep["season"]).unwrap_or_else(|| "1".into());
            let playable = !restricted(v)
                && !restricted(ep)
                && ["hls_480", "hls_720", "hls_1080"]
                    .iter()
                    .any(|key| text(&ep[*key]).is_some());
            let known_availability = restricted(v)
                || restricted(ep)
                || ["hls_480", "hls_720", "hls_1080"]
                    .iter()
                    .any(|key| ep.get(*key).is_some());
            seasons.entry(s).or_default().push(json!({
                "id":eid,"label":label(&ep["ordinal"]).or_else(||label(&ep["name"])),"title":scalar(&ep["name"]),
                "date":first(&[&ep["aired_at"],&ep["created_at"],&ep["updated_at"]]),"duration":scalar(&ep["duration"]),"available":known_availability.then_some(playable),
                "preview":resource(&ep["preview"],Artwork::Still,true),"opening":fields(&ep["opening"],&["start","stop","end"]),
                "ending":fields(&ep["ending"],&["start","stop","end"]),"qualities":(["480","720","1080"]).into_iter().filter(|q|text(&ep[format!("hls_{q}")]).is_some()).collect::<Vec<_>>()
            }));
        }
        data["seasons"] = json!(seasons.into_iter().map(|(label,episodes)|json!({"label":label,"available":episodes.iter().any(|ep|ep["available"]==true),"episodes":episodes})).collect::<Vec<_>>());
        data["available_episodes"] = json!(episode_count(&data));
    }
    Ok(data)
}

// Discard embedded hyperlinks in free text and unexpected structured values in
// scalar fields before they reach staging, identities or publication hashes.
fn sanitize(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(sanitize),
        Value::Object(o) => o.values_mut().for_each(sanitize),
        Value::String(s) if s.contains("://") || s.contains("//") || s.contains("magnet:?") => {
            *s = s
                .split_whitespace()
                .filter(|w| !w.contains("//") && !w.contains("magnet:?"))
                .collect::<Vec<_>>()
                .join(" ");
        }
        _ => {}
    }
}

pub(super) fn episode_availability(row: &mut Value) {
    if let Some(seasons) = row["seasons"].as_array_mut() {
        for season in seasons {
            if let Some(eps) = season["episodes"].as_array_mut() {
                for ep in eps.iter_mut() {
                    if ep["available"].is_null() {
                        ep["available"] = json!(false);
                    }
                }
                season["available"] = json!(eps.iter().any(|ep| ep["available"] == true));
            }
        }
        row["available_episodes"] = json!(episode_count(row));
    }
}

pub(super) fn normalize(v: &Value, source: &str) -> Result<Value> {
    let mut data = if source == KODIK { kodik(v)? } else { ani(v)? };
    sanitize(&mut data);
    Ok(data)
}

// A detail fetch can be partial. Explicit empty episode/torrent lists replace
// their predecessors. Within returned episodes retain missing optional fields by ID.
pub(super) fn enrich(base: &mut Value, patch: &Value) {
    if let (Some(a), Some(b)) = (base.as_object_mut(), patch.as_object()) {
        for (key, value) in b {
            if value.is_null() || value.as_str() == Some("") {
                continue;
            }
            if value.as_array().is_some_and(Vec::is_empty)
                && !matches!(
                    key.as_str(),
                    "seasons" | "episodes" | "torrents" | "blocked_countries"
                )
            {
                continue;
            }
            let old = a.entry(key).or_insert(Value::Null);
            if matches!(key.as_str(), "episodes" | "seasons" | "torrents") {
                if let (Some(previous), Some(current)) = (old.as_array(), value.as_array()) {
                    let field = if key == "seasons" { "label" } else { "id" };
                    let mut merged = Vec::new();
                    for entry in current {
                        let mut item = previous
                            .iter()
                            .find(|p| p[field] == entry[field])
                            .cloned()
                            .unwrap_or_default();
                        enrich(&mut item, entry);
                        merged.push(item);
                    }
                    *old = Value::Array(merged);
                    continue;
                }
            }
            enrich(old, value);
        }
    } else if !patch.is_null() {
        *base = patch.clone();
    }
}
