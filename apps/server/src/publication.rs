use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
struct Identity<'a> {
    title_id: &'a str,
}

/// Reject duplicate identities before the legacy catalog can switch editions.
pub async fn publish(titles: &[String]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut ids = HashSet::with_capacity(titles.len());
    for title in titles {
        let id = serde_json::from_str::<Identity>(title)?.title_id;
        if id.is_empty() || !ids.insert(id) {
            return Err("duplicate or empty title ID".into());
        }
    }
    Ok(())
}
