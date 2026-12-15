//! Background pruning of old messages.

use std::time::Duration;

use chrono::Utc;

use crate::AppState;

const INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Runs one pruning pass according to the configured policy. Returns the number of deleted messages.
pub async fn prune(state: &AppState) -> Result<u64, sqlx::Error> {
    let mut deleted = 0;
    if state.config.retention_days > 0 {
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(state.config.retention_days));
        deleted += state.db.prune_older_than(cutoff).await?;
    }
    if state.config.max_messages_per_app > 0 {
        deleted += state.db.prune_excess(i64::from(state.config.max_messages_per_app)).await?;
    }
    Ok(deleted)
}

/// Spawns the periodic pruning task if any retention policy is configured.
pub fn spawn(state: AppState) {
    if state.config.retention_days == 0 && state.config.max_messages_per_app == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(INTERVAL);
        loop {
            ticker.tick().await;
            match prune(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "pruned old messages"),
                Err(e) => tracing::error!(error = %e, "message pruning failed"),
            }
        }
    });
}
