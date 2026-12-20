use std::time::Duration;

use omicx_runtime::cache::{Cache, CacheHealth};
use omicx_runtime::config::{CacheConfig, DatabaseConfig};
use omicx_runtime::database;
use sqlx::postgres::PgPoolOptions;

fn database_config() -> DatabaseConfig {
    DatabaseConfig::from_env().expect(
        "DATABASE_URL must be set for runtime integration tests (see docs/development/local-development.md)",
    )
}

fn unreachable_pool() -> sqlx::PgPool {
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(250))
        .connect_lazy("postgres://omicx:unused@127.0.0.1:1/omicx")
        .expect("lazy test pool URL should be valid")
}

#[tokio::test]
async fn migrations_apply_and_foundation_metadata_table_is_usable() {
    let config = database_config();
    let pool = database::connect(&config)
        .await
        .expect("PostgreSQL must be reachable for migration integration tests");

    database::run_migrations(&pool)
        .await
        .expect("foundation migration should apply");
    database::run_migrations(&pool)
        .await
        .expect("migration runner should be idempotent");

    sqlx::query(
        "INSERT INTO app_metadata (key, value) VALUES ($1, $2) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind("foundation_integration_test")
    .bind("ok")
    .execute(&pool)
    .await
    .expect("app_metadata should accept a test row");

    let value: String = sqlx::query_scalar("SELECT value FROM app_metadata WHERE key = $1")
        .bind("foundation_integration_test")
        .fetch_one(&pool)
        .await
        .expect("app_metadata test row should be readable");
    assert_eq!(value, "ok");

    database::health_check(&pool)
        .await
        .expect("healthy PostgreSQL pool should pass health check");

    pool.close().await;
}

#[tokio::test]
async fn database_health_check_reports_unavailable_for_unreachable_database() {
    let pool = unreachable_pool();
    let result = database::health_check(&pool).await;
    assert!(
        result.is_err(),
        "unreachable PostgreSQL should fail health check"
    );
}

#[tokio::test]
async fn cache_health_check_reports_degraded_when_redis_is_unreachable() {
    let cache = Cache::new(&CacheConfig {
        url: "redis://127.0.0.1:1/0".to_owned(),
        connect_timeout_seconds: 1,
    })
    .expect("syntactically valid Redis URL should construct a client");

    assert_eq!(cache.health_check().await, CacheHealth::Degraded);
}

#[tokio::test]
async fn cache_health_check_reports_healthy_when_redis_is_available() {
    let config = CacheConfig::from_env().expect(
        "REDIS_URL must be set for Redis integration tests (see docs/development/local-development.md)",
    );
    let cache = Cache::new(&config).expect("valid Redis configuration should construct a client");

    assert_eq!(
        cache.health_check().await,
        CacheHealth::Healthy,
        "running Redis-compatible service should answer PING"
    );
}
