//! Native SQLite adapter for review persistence and tracked blocking operations.
use super::{Repository, normalize, shape};
use crate::db::{
    cache::{Cache, CachedPositionPut},
    evidence::{EvidenceCache, EvidencePut},
    games::{NewGame, Store, StoredGame},
    mode::Mode,
    pool::ConnectionPool,
};
use engineroom_application::db::history::GamePreview;
use engineroom_application::review::repository::ContextualEvaluation;
use engineroom_application::review::{core, engine::Task, types::*};
use shakmaty::Position;
use std::path::PathBuf;

pub struct SqliteRepository {
    pool: std::sync::Arc<ConnectionPool>,
    active: std::sync::Arc<tokio::sync::watch::Sender<usize>>,
}
#[cfg(test)]
#[path = "operation_tests.rs"]
mod operation_tests;

struct Operation(std::sync::Arc<tokio::sync::watch::Sender<usize>>);

impl Drop for Operation {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}
impl SqliteRepository {
    pub fn new(path: PathBuf) -> Self {
        let (active, _) = tokio::sync::watch::channel(0);
        Self {
            pool: std::sync::Arc::new(ConnectionPool::new(path)),
            active: std::sync::Arc::new(active),
        }
    }
    /// Lists saved games in descending creation order.
    pub async fn list_games(
        &self,
        limit: usize,
        cursor: Option<crate::db::games::GameCursor>,
        filter: crate::db::games::GameFilter,
    ) -> Result<crate::db::games::GamePage> {
        self.db("games.list", ReviewErrorCode::Persistence, move |c| {
            Store::new(c).list_page(limit, cursor.as_ref(), &filter)
        })
        .await
    }
    /// Reads a saved game, if present.
    pub async fn get_game(&self, id: i64) -> Result<Option<StoredGame>> {
        self.db("games.get", ReviewErrorCode::Persistence, move |c| {
            Store::new(c).get(id)
        })
        .await
    }
    /// Removes a saved game.
    pub async fn delete_game(&self, id: i64) -> Result<()> {
        self.db("games.delete", ReviewErrorCode::Persistence, move |c| {
            Store::new(c).remove(id)
        })
        .await
    }
    /// Removes all saved games.
    pub async fn clear_games(&self) -> Result<()> {
        self.db("games.clear", ReviewErrorCode::Persistence, move |c| {
            Store::new(c).clear()
        })
        .await
    }
    /// Reconstructs a saved review and its configuration.
    pub async fn review_config(&self, id: i64) -> Result<Option<ReviewConfig>> {
        let Some(stored) = self.get_game(id).await? else {
            return Ok(None);
        };
        self.blocking("games.decode", ReviewErrorCode::InvalidPayload, move || {
            review_config(stored).map(Some)
        })
        .await
    }
    /// Final positions and lesson counts for cards; see [`GamePreview`].
    pub async fn game_previews(&self, ids: Vec<i64>) -> Result<Vec<GamePreview>> {
        self.db("games.previews", ReviewErrorCode::Persistence, move |c| {
            let store = Store::new(c);
            let mut previews = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(game) = store.get(id)? {
                    previews.push(GamePreview {
                        id,
                        lessons: lessons(&game.review_json),
                        pgn: game.pgn,
                    });
                }
            }
            Ok(previews)
        })
        .await
    }
    /// Clears all cached evaluations.
    pub async fn clear_cache(&self) -> Result<()> {
        self.db("cache.clear", ReviewErrorCode::Cache, move |c| {
            let tx = c.unchecked_transaction()?;
            Cache::new(&tx).clear()?;
            EvidenceCache::new(&tx).clear()?;
            tx.commit()
        })
        .await
    }
    /// Computes stored data sizes.
    pub async fn storage_stats(&self) -> Result<crate::db::stats::StorageStats> {
        let pool = self.pool.clone();
        self.db("storage.stats", ReviewErrorCode::Persistence, move |c| {
            let mut stats = crate::db::stats::Stats::new(c).compute()?;
            // Preserve the desktop fallback when file metadata is unavailable.
            stats.db_bytes = crate::db::stats::file_bytes(pool.path());
            Ok(stats)
        })
        .await
    }
    async fn db<T: Send + 'static>(
        &self,
        operation: &'static str,
        code: ReviewErrorCode,
        run: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T> {
        let pool = self.pool.clone();
        self.blocking(operation, code, move || {
            let error = move |e| ReviewError::with_source(code, operation, e);
            pool.with(error, |conn| run(conn).map_err(error))
        })
        .await
    }
    async fn blocking<T: Send + 'static>(
        &self,
        operation: &'static str,
        code: ReviewErrorCode,
        run: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.active.send_modify(|n| *n += 1);
        let operation_guard = Operation(self.active.clone());
        tokio::task::spawn_blocking(move || {
            let _operation = operation_guard;
            run()
        })
        .await
        .map_err(|e| ReviewError::with_source(code, operation, e))?
    }
}
impl Repository for SqliteRepository {
    fn drain(&self) -> Task<'_, ()> {
        Box::pin(async move {
            let mut active = self.active.subscribe();
            let _ = active.wait_for(|n| *n == 0).await;
        })
    }
    fn lookup<'a>(
        &'a self,
        fens: &'a [String],
        mode: Mode,
        value: u32,
        multipv: u32,
    ) -> Task<'a, Result<Vec<Option<RawPosition>>>> {
        Box::pin(async move {
            let owned = fens.to_vec();
            let hits = self
                .db("cache.lookup", ReviewErrorCode::Cache, move |c| {
                    Cache::new(c).lookup_bulk(&owned, mode, value, multipv)
                })
                .await?;
            Ok(hits
                .into_iter()
                .zip(fens)
                .map(|(hit, f)| {
                    hit.and_then(|h| shape(h, f, multipv)).filter(|raw| {
                        mode != Mode::Depth
                            || raw
                                .lines
                                .iter()
                                .all(|line| line.depth.unwrap_or(raw.depth) >= value)
                    })
                })
                .collect())
        })
    }
    fn put<'a>(
        &'a self,
        entries: &'a [RawPosition],
        mode: Mode,
        value: u32,
        multipv: u32,
    ) -> Task<'a, Result<()>> {
        Box::pin(async move {
            // A short search may not publish every requested PV. Store only
            // contiguous, scored lines, at the minimum depth they all reached.
            let mut writes = Vec::with_capacity(entries.len());
            for position in entries {
                let legal = core::position(&position.fen)?.legal_moves().len();
                let mut lines: Vec<_> = position.lines.iter().collect();
                lines.sort_by_key(|line| line.multipv);
                let coverage = lines
                    .iter()
                    .enumerate()
                    .take_while(|(i, line)| line.multipv == *i as u32 + 1)
                    .count()
                    .min(multipv as usize);
                if coverage == 0 {
                    continue;
                }
                lines.truncate(coverage);
                let Some(first) = lines.first() else { continue };
                let reached_depth = lines
                    .iter()
                    .skip(1)
                    .fold(first.depth.unwrap_or(position.depth), |depth, line| {
                        depth.min(line.depth.unwrap_or(position.depth))
                    });
                // MultiPV beyond the legal move count is fully covered once
                // every legal move has a line.
                let advertised = if coverage >= legal {
                    multipv
                } else {
                    coverage as u32
                };
                writes.push((
                    CachedPositionPut {
                        fen: position.fen.clone(),
                        reached_depth,
                        cp: first.cp,
                        lines_json: serde_json::to_string(&lines).map_err(|e| {
                            ReviewError::with_source(ReviewErrorCode::Cache, "cache.encode", e)
                        })?,
                    },
                    advertised,
                ));
            }
            self.db("cache.put", ReviewErrorCode::Cache, move |c| {
                Cache::new(c).store_many_covered(&writes, mode, value)
            })
            .await
        })
    }
    fn lookup_context<'a>(
        &'a self,
        keys: &'a [String],
        mode: Mode,
        value: u32,
        multipv: u32,
    ) -> Task<'a, Result<Vec<Option<ContextualEvaluation>>>> {
        Box::pin(async move {
            let keys = keys.to_vec();
            self.db("cache.context.lookup", ReviewErrorCode::Cache, move |c| {
                let rows = EvidenceCache::new(c).lookup_bulk(&keys, mode, value, multipv)?;
                Ok(rows
                    .into_iter()
                    .zip(keys)
                    .map(|(row, key)| {
                        let row = row?;
                        let mut entry: ContextualEvaluation =
                            serde_json::from_str(&row.payload_json).ok()?;
                        if entry.key != key {
                            return None;
                        }
                        let (depth, coverage, lines) = contextual_coverage(&entry.raw, multipv)?;
                        let requested = entry.evidence.requested?;
                        if coverage < multipv
                            || match mode {
                                Mode::Depth => depth < value,
                                Mode::Time => {
                                    requested.mode != Mode::Time.into() || requested.value < value
                                }
                            }
                        {
                            return None;
                        }
                        entry.raw.lines.truncate(lines);
                        entry.evidence.reached_depth = depth;
                        entry.evidence.observed_lines = entry.raw.lines.len();
                        Some(entry)
                    })
                    .collect())
            })
            .await
        })
    }

    fn put_context<'a>(
        &'a self,
        entries: &'a [ContextualEvaluation],
        mode: Mode,
        value: u32,
    ) -> Task<'a, Result<()>> {
        Box::pin(async move {
            let mut writes = Vec::with_capacity(entries.len());
            for entry in entries {
                let Some(budget) = entry.evidence.requested else {
                    continue;
                };
                if budget.mode != mode.into() || budget.value != value {
                    continue;
                }
                let Some((reached_depth, multipv, _)) =
                    contextual_coverage(&entry.raw, budget.multipv)
                else {
                    continue;
                };
                let encode = |error| {
                    ReviewError::with_source(ReviewErrorCode::Cache, "cache.context.encode", error)
                };
                writes.push((
                    EvidencePut {
                        context_key: entry.key.clone(),
                        reached_depth,
                        cp: entry.raw.cp,
                        lines_json: serde_json::to_string(&entry.raw.lines).map_err(encode)?,
                        payload_json: serde_json::to_string(entry).map_err(encode)?,
                    },
                    multipv,
                ));
            }
            self.db("cache.context.put", ReviewErrorCode::Cache, move |c| {
                EvidenceCache::new(c).store_many_covered(&writes, mode, value)
            })
            .await
        })
    }
    fn save<'a>(
        &'a self,
        config: &'a ReviewConfig,
        review: &'a ReviewResult,
    ) -> Task<'a, Result<()>> {
        Box::pin(async move {
            let game = core::extract(&config.pgn)?;
            let profile = engineroom_application::review::adaptive::profile(config.analysis_kind)?;
            let value = profile.map(|p| p.high_ms).unwrap_or_else(|| {
                if config.mode == Mode::Time {
                    config.movetime_ms.unwrap_or(DEFAULT_MOVETIME_MS)
                } else {
                    config.engine.depth
                }
            });
            let entry = NewGame {
                pgn: config.pgn.clone(),
                white: game.meta.white,
                black: game.meta.black,
                result: game.meta.result,
                plies: game.moves.len() as u32,
                engine_tier: if config.analysis_kind == AnalysisKind::Manual {
                    config.engine.id.clone()
                } else {
                    config.analysis_kind.as_str().into()
                },
                mode: config.mode,
                analysis_kind: config.analysis_kind.as_str().into(),
                depth: value,
                multipv: config.lines,
                accuracy_white: review.accuracy.white,
                accuracy_black: review.accuracy.black,
                review_json: serde_json::to_string(review).map_err(|e| {
                    ReviewError::with_source(ReviewErrorCode::Persistence, "games.encode", e)
                })?,
            };
            self.db("games.save", ReviewErrorCode::Persistence, move |c| {
                Store::new(c).save(&entry).map(|_| ())
            })
            .await
        })
    }
}
/// Lessons of each player, as the training of the review would pick them.
fn lessons(review_json: &str) -> Option<[usize; 2]> {
    use engineroom_application::review::training::{MAX_LESSONS, select};
    let review = normalize(serde_json::from_str(review_json).ok()?).ok()?;
    Some(["w", "b"].map(|side| select(&review, Some(side), MAX_LESSONS).len()))
}

fn review_config(stored: StoredGame) -> Result<ReviewConfig> {
    let review = normalize(serde_json::from_str(&stored.review_json).map_err(|e| {
        ReviewError::with_source(ReviewErrorCode::InvalidPayload, "games.decode", e)
    })?)?;
    let kind = match stored.summary.analysis_kind.as_str() {
        "auto-fast" => AnalysisKind::Fast,
        "auto-deep" => AnalysisKind::Deep,
        _ => AnalysisKind::Manual,
    };
    let game = core::extract(&stored.pgn);
    let meta = game.map(|g| g.meta).unwrap_or(PgnMeta {
        white: stored.summary.white,
        black: stored.summary.black,
        white_elo: None,
        black_elo: None,
        event: None,
        result: stored.summary.result,
        plies: stored.summary.plies as usize,
    });
    let depth = if stored.summary.mode == Mode::Depth {
        stored.summary.depth.clamp(15, 25)
    } else {
        20
    };
    let (tier, label, hint) = match depth {
        15 => (
            "fast",
            "Rápido",
            "Pré-visualização rápida dos lances críticos.",
        ),
        20 => (
            "balanced",
            "Equilibrado",
            "Bom equilíbrio entre qualidade e tempo.",
        ),
        25 => (
            "deep",
            "Profundo",
            "Análise profunda, mais lenta por lance.",
        ),
        _ => ("custom", "Personalizado", ""),
    };
    Ok(ReviewConfig {
        pgn: stored.pgn,
        meta,
        engine: EngineTier {
            id: tier.into(),
            depth,
            label: label.into(),
            hint: if tier == "custom" {
                format!("Profundidade fixa em d{depth}.")
            } else {
                hint.into()
            },
        },
        mode: stored.summary.mode,
        analysis_kind: kind,
        movetime_ms: if stored.summary.mode == Mode::Time && kind == AnalysisKind::Manual {
            // Legacy saves recorded 0 for an unspecified budget; map that
            // sentinel back to None so session validation accepts the config.
            (stored.summary.depth != 0).then_some(stored.summary.depth)
        } else {
            None
        },
        lines: stored.summary.multipv,
        initial_result: Some(review),
    })
}

// A reusable set must have contiguous ranks and distinct legal roots.
fn contextual_coverage(raw: &RawPosition, requested: u32) -> Option<(u32, u32, usize)> {
    let (lines, depth, legal) = core::observed_coverage(raw, requested as usize)?;
    let coverage = if lines == legal {
        requested
    } else {
        lines as u32
    };
    Some((depth, coverage, lines))
}
