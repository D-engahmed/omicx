use std::time::Duration;

use omicx_runtime::cache::{Cache, CacheError, CacheHealth};
use omicx_runtime::config::{CacheConfig, DatabaseConfig};
use omicx_runtime::database;
use sqlx::postgres::PgPoolOptions;

fn database_config() -> DatabaseConfig {
    DatabaseConfig::from_env().expect(
        "DATABASE_URL must be set for runtime integration tests (see docs/development/local-development.md)",
    )
}

fn migration_database_config() -> DatabaseConfig {
    let key = if std::env::var_os("MIGRATION_DATABASE_URL").is_some() {
        "MIGRATION_DATABASE_URL"
    } else {
        "DATABASE_URL"
    };
    DatabaseConfig::from_env_named(key).expect(
        "MIGRATION_DATABASE_URL (or a migration-capable DATABASE_URL) must be set for runtime integration tests",
    )
}

async fn small_pool(config: &DatabaseConfig) -> sqlx::PgPool {
    PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(30))
        .connect(&config.url)
        .await
        .expect("PostgreSQL must be reachable for runtime integration tests")
}

fn redis_config() -> CacheConfig {
    CacheConfig::from_env().expect(
        "REDIS_URL must be set for Redis integration tests (see docs/development/local-development.md)",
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
    let config = migration_database_config();
    let pool = small_pool(&config).await;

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
async fn runtime_database_role_can_connect_and_pass_health_check() {
    let config = database_config();
    let pool = small_pool(&config).await;
    database::health_check(&pool)
        .await
        .expect("healthy runtime PostgreSQL pool should pass health check");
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
    let config = redis_config();
    let cache = Cache::new(&config).expect("valid Redis configuration should construct a client");

    assert_eq!(
        cache.health_check().await,
        CacheHealth::Healthy,
        "running Redis-compatible service should answer PING"
    );
}

#[tokio::test]
async fn cache_rate_limit_counter_is_atomic_expires_and_fails_when_unavailable() {
    let config = redis_config();
    let cache = Cache::new(&config).expect("valid Redis configuration should construct a client");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let key = format!("omicx:test:rate-limit:{nonce}");

    assert_eq!(cache.increment_with_expiry(&key, 60).await.unwrap(), 1);
    assert_eq!(cache.increment_with_expiry(&key, 60).await.unwrap(), 2);

    let expiring_key = format!("omicx:test:rate-limit-expire:{nonce}");
    assert_eq!(
        cache.increment_with_expiry(&expiring_key, 1).await.unwrap(),
        1
    );
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(
        cache.increment_with_expiry(&expiring_key, 1).await.unwrap(),
        1
    );

    let unavailable = Cache::new(&CacheConfig {
        url: "redis://127.0.0.1:1/0".to_owned(),
        connect_timeout_seconds: 1,
    })
    .unwrap();
    assert_eq!(
        unavailable
            .increment_with_expiry(&key, 60)
            .await
            .unwrap_err(),
        CacheError::Unavailable
    );
}
