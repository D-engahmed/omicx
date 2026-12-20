use std::future::Future;
use std::time::Duration;

use omicx_runtime::cache::{Cache, CacheHealth};
use omicx_runtime::config::RuntimeConfig;
use omicx_runtime::database;
use omicx_runtime::errors::RuntimeError;
use sqlx::PgPool;

/// Startup dependency status reported by the Worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupStatus {
    pub database_ok: bool,
    pub cache: CacheHealth,
}

/// Minimal Step 01 Worker: validates dependencies, reports health, and waits
/// for shutdown. It intentionally runs no business jobs or busy loop.
pub struct Worker {
    pool: PgPool,
    cache: Cache,
    shutdown_grace_seconds: u64,
}

impl Worker {
    pub async fn start(config: &RuntimeConfig) -> Result<(Self, StartupStatus), RuntimeError> {
        let pool = database::connect(&config.database).await?;
        database::health_check(&pool).await?;

        let cache = Cache::new(&config.cache)?;
        let cache_status = cache.health_check().await;

        Ok((
            Self {
                pool,
                cache,
                shutdown_grace_seconds: config.shutdown_grace_seconds,
            },
            StartupStatus {
                database_ok: true,
                cache: cache_status,
            },
        ))
    }

    pub async fn health_check(&self) -> (bool, CacheHealth) {
        let database_ok = database::health_check(&self.pool).await.is_ok();
        let cache = self.cache.health_check().await;
        (database_ok, cache)
    }

    pub async fn shutdown(self) {
        let grace = Duration::from_secs(self.shutdown_grace_seconds);
        if tokio::time::timeout(grace, self.pool.close())
            .await
            .is_err()
        {
            tracing::warn!(
                grace_seconds = self.shutdown_grace_seconds,
                "PostgreSQL pool close exceeded shutdown grace period"
            );
        }
    }
}

/// Runs the Worker until the supplied shutdown future resolves.
pub async fn run_with_shutdown(
    config: RuntimeConfig,
    shutdown: impl Future<Output = ()>,
) -> Result<(), RuntimeError> {
    let (worker, status) = Worker::start(&config).await?;

    tracing::info!(
        database = if status.database_ok {
            "ok"
        } else {
            "unavailable"
        },
        cache = status.cache.as_str(),
        "worker dependency health"
    );
    tracing::info!("worker ready; waiting for shutdown signal");

    shutdown.await;

    tracing::info!("worker shutting down");
    worker.shutdown().await;
    tracing::info!("worker stopped");
    Ok(())
}
