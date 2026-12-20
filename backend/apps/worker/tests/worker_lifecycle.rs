use std::time::Duration;

use omicx_runtime::cache::CacheHealth;
use omicx_runtime::config::RuntimeConfig;
use omicx_worker::{Worker, run_with_shutdown};

fn runtime_config() -> RuntimeConfig {
    RuntimeConfig::from_env().expect(
        "DATABASE_URL and REDIS_URL must be set for Worker integration tests (see docs/development/local-development.md)",
    )
}

#[tokio::test]
async fn worker_starts_reports_health_and_shuts_down() {
    let config = runtime_config();

    let (worker, status) = Worker::start(&config)
        .await
        .expect("Worker should start when PostgreSQL is available");

    assert!(status.database_ok);
    assert!(matches!(
        status.cache,
        CacheHealth::Healthy | CacheHealth::Degraded
    ));

    let (database_ok, cache) = worker.health_check().await;
    assert!(database_ok, "PostgreSQL readiness should remain mandatory");
    assert!(matches!(
        cache,
        CacheHealth::Healthy | CacheHealth::Degraded
    ));

    tokio::time::timeout(Duration::from_secs(5), worker.shutdown())
        .await
        .expect("Worker shutdown should complete within the grace period");
}

#[tokio::test]
async fn worker_runs_until_shutdown_future_resolves() {
    let config = runtime_config();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();

    let handle = tokio::spawn(async move {
        run_with_shutdown(config, async move {
            let _ = rx.await;
        })
        .await
    });

    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = tx.send(());

    let result = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("Worker should shut down after the shutdown signal")
        .expect("Worker task should not panic");

    result.expect("Worker should shut down cleanly");
}
