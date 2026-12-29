use super::SqliteRepository;
use engineroom_application::{
    db::history::{
        GameCursor, GameFilter, GameHistory, GamePage, GamePreview, StorageManagement, StorageStats,
    },
    review::{
        engine::Task,
        types::{Result, ReviewConfig},
    },
};

impl GameHistory for SqliteRepository {
    fn list_games(
        &self,
        limit: usize,
        cursor: Option<GameCursor>,
        filter: GameFilter,
    ) -> Task<'_, Result<GamePage>> {
        Box::pin(self.list_games(limit, cursor, filter))
    }

    fn review_config(&self, id: i64) -> Task<'_, Result<Option<ReviewConfig>>> {
        Box::pin(self.review_config(id))
    }

    fn game_previews(&self, ids: Vec<i64>) -> Task<'_, Result<Vec<GamePreview>>> {
        Box::pin(self.game_previews(ids))
    }

    fn delete_game(&self, id: i64) -> Task<'_, Result<()>> {
        Box::pin(self.delete_game(id))
    }

    fn clear_games(&self) -> Task<'_, Result<()>> {
        Box::pin(self.clear_games())
    }
}

impl StorageManagement for SqliteRepository {
    fn storage_stats(&self) -> Task<'_, Result<StorageStats>> {
        Box::pin(self.storage_stats())
    }

    fn clear_cache(&self) -> Task<'_, Result<()>> {
        Box::pin(self.clear_cache())
    }
}
