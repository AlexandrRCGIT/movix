//! Wire types for the public catalog. Revisions are scoped to a dataset.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA_VERSION: u32 = 1;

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
