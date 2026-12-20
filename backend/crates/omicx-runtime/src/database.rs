use std::time::Duration;

use sqlx::{PgPool, postgres::PgPoolOptions};
use thiserror::Error;

use crate::config::DatabaseConfig;

const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DatabaseError {
    #[error("PostgreSQL connection unavailable")]
    Unavailable,
    #[error("PostgreSQL migrations failed")]
    MigrationFailed,
}

/// Connects to PostgreSQL with the configured pool settings.
///
/// Errors intentionally omit driver details and connection URLs so credentials
/// are never exposed through startup or health error output.
pub async fn connect(config: &DatabaseConfig) -> Result<PgPool, DatabaseError> {
    PgPoolOptions::new()
        .max_connections(config.max_connections)
        .acquire_timeout(Duration::from_secs(config.connect_timeout_seconds))
        .connect(&config.url)
        .await
        .map_err(|_| DatabaseError::Unavailable)
}

/// Performs a bounded PostgreSQL connectivity check.
pub async fn health_check(pool: &PgPool) -> Result<(), DatabaseError> {
    let query = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(pool);
    match tokio::time::timeout(HEALTH_CHECK_TIMEOUT, query).await {
        Ok(Ok(1)) => Ok(()),
        _ => Err(DatabaseError::Unavailable),
    }
}

/// Applies embedded SQLx migrations explicitly.
///
/// This function is only called by the dedicated `omicx-migrate` binary and by
/// tests. API and Worker startup never calls it.
pub async fn run_migrations(pool: &PgPool) -> Result<(), DatabaseError> {
    sqlx::migrate!("../../migrations")
        .run(pool)
        .await
        .map(|_| ())
        .map_err(|_| DatabaseError::MigrationFailed)
}
