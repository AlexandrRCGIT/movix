//! Wire types for the public catalog. Revisions are scoped to a dataset.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA_VERSION: u32 = 1;

/// Keep older snapshots readable when providers supply blank display names.
pub fn normalize_title_names(title: &mut Value) {
    if let Some(aliases) = title.get_mut("aliases").and_then(Value::as_array_mut) {
        aliases.retain(|v| !v.as_str().is_some_and(|s| s.trim().is_empty()));
    }
    if title["title_ru"].is_null()
        || title["title_ru"]
            .as_str()
            .is_some_and(|s| s.trim().is_empty())
    {
        let name = ["title_en", "title_orig"]
            .iter()
            .map(|key| &title[*key])
            .chain(title["aliases"].as_array().into_iter().flatten())
            .chain(std::iter::once(&title["title_id"]))
            .find_map(|v| v.as_str().filter(|s| !s.trim().is_empty()));
        if let Some(name) = name {
            title["title_ru"] = Value::String(name.to_owned());
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub dataset_id: String,
    pub schema_version: u32,
    pub revision: u64,
    pub min_from: u64,
    pub published_at: String,
    pub snapshot_bytes: u64,
    pub snapshot_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Header {
    pub dataset_id: String,
    pub schema_version: u32,
    pub from: Option<u64>,
    pub to: u64,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Operation {
    Upsert { title_id: String, title: Value },
    Delete { title_id: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderConfig {
    pub version: u64,
    pub origins: Origins,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Origins {
    pub kodik_player: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_wire_format_round_trips() {
        let v: Value = serde_json::from_str(include_str!("../fixtures/catalog.json")).unwrap();
        fn check<T: serde::de::DeserializeOwned + Serialize>(v: &Value) {
            let item = serde_json::from_value::<T>(v.clone()).unwrap();
            assert_eq!(serde_json::to_value(item).unwrap(), *v);
        }
        check::<Manifest>(&v["manifest"]);
        check::<ProviderConfig>(&v["config"]);
        check::<Header>(&v["header"]);
        let ops = v["operations"].as_array().unwrap();
        assert_eq!(ops.len() as u64, v["header"]["count"]);
        for op in ops {
            check::<Operation>(op);
        }
    }
}
