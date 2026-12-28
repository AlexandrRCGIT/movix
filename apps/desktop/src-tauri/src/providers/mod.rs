pub mod anilibria;
pub mod kodik;

use async_trait::async_trait;
use movex_shared::{Episode, SearchFilter, StreamSource, TitleDetails, TitleSummary};

#[async_trait]
pub trait AnimeProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn search(&self, filter: SearchFilter) -> Result<Vec<TitleSummary>, String>;
    async fn title_bundle(&self, id: &str) -> Result<(TitleDetails, Vec<Episode>), String>;
    async fn get_stream_sources(
        &self,
        title_id: &str,
        episode_number: u32,
        episode_id: Option<&str>,
    ) -> Result<Vec<StreamSource>, String>;
}
