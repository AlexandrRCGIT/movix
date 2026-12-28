//! The SQLite commit publishes the manifest and journal together. Snapshot files
//! are complete and durable before that commit can make them visible to readers.
mod artifact;
mod http;
mod store;
#[cfg(test)]
mod tests;

use anyhow::Result;
use axum::Router;
use std::{path::PathBuf, sync::Arc};
use store::Store;
use tokio::sync::OnceCell;

static STORE: OnceCell<Arc<Store>> = OnceCell::const_new();

async fn store() -> Result<&'static Arc<Store>> {
    STORE
        .get_or_try_init(|| async {
            let root = PathBuf::from(
                std::env::var_os("MOVEX_CATALOG_DIR").unwrap_or_else(|| ".movex".into()),
            );
            let store = Arc::new(
                tokio::task::spawn_blocking(move || Store::open(root.join("publication")))
                    .await??,
            );
            let worker = store.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                    let _writer = worker.writer.lock().await;
                    let store = worker.clone();
                    match tokio::task::spawn_blocking(move || store.expire_history()).await {
                        Ok(Ok(())) => (),
                        Ok(Err(e)) => tracing::warn!(error=%e, "catalog history cleanup deferred"),
                        Err(e) => tracing::error!(error=%e, "catalog history cleanup interrupted"),
                    }
                }
            });
            Ok(store)
        })
        .await
}

pub async fn router() -> Result<Router> {
    Ok(http::routes(store().await?.clone()))
}

pub fn ready() -> bool {
    STORE
        .get()
        .is_some_and(|s| !s.view.read().unwrap().is_empty())
}

pub async fn publish(titles: &[String]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let store = store().await?;
    let _writer = store.writer.lock().await;
    // Borrow the collector's edition. Cloning it for spawn_blocking doubles peak RAM.
    let write = || store.publish(titles, chrono::Utc::now());
    match tokio::runtime::Handle::current().runtime_flavor() {
        tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(write),
        _ => write(),
    }?;
    Ok(())
}
