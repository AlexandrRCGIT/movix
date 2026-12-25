pub mod anilibria;
pub mod kodik;

use async_trait::async_trait;
use movex_shared::{Episode, SearchFilter, StreamSource, TitleDetails, TitleSummary};

#[async_trait]
pub trait AnimeProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn search(&self, filter: SearchFilter) -> Result<Vec<TitleSummary>, String>;
    async fn get_title_details(&self, id: &str) -> Result<TitleDetails, String>;
    async fn get_episodes(&self, id: &str) -> Result<Vec<Episode>, String>;
    async fn get_stream_sources(
        &self,
        title_id: &str,
        episode_number: u32,
    ) -> Result<Vec<StreamSource>, String>;
}
