//! UCI diagnostic using the same exclusive engine factory as review sessions.
use crate::review::engine::{self, Cancellation, EngineFactory};

/// Acquires the engine lease, checks UCI readiness, and waits for process teardown.
///
/// The port is always shut down (and the lease released only after that
/// teardown completes), whether the handshake succeeds, fails, or is
/// cancelled.
pub async fn run(
    factory: &dyn EngineFactory,
    cancel: &Cancellation,
) -> Result<Option<String>, String> {
    let mut port = factory
        .acquire(cancel)
        .await
        .map_err(|error| error.to_string())?;
    let result = async {
        let lines = engine::ask(port.as_mut(), "uci", "uciok", 10_000, cancel).await?;
        engine::ask(port.as_mut(), "isready", "readyok", 10_000, cancel).await?;
        Ok::<_, crate::review::types::ReviewError>(
            lines
                .iter()
                .find_map(|line| line.strip_prefix("id name ").map(str::to_owned)),
        )
    }
    .await;
    port.shutdown().await;
    result.map_err(|error| error.to_string())
}
