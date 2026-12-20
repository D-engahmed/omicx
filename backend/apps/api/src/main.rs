use std::process::ExitCode;
use std::time::Duration;

use omicx_api::{AppState, build_router, serve_with_shutdown};
use omicx_runtime::cache::{Cache, CacheHealth};
use omicx_runtime::config::ApiConfig;
use omicx_runtime::database;
use omicx_runtime::errors::RuntimeError;
use omicx_runtime::shutdown;
use omicx_runtime::telemetry;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("omicx-api failed: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), RuntimeError> {
    dotenvy::dotenv().ok();

    let config = ApiConfig::from_env()?;
    telemetry::init(config.runtime.logging.format)?;

    tracing::info!(
        environment = config.runtime.logging.environment.as_str(),
        bind_addr = %config.bind_addr,
        "starting omicx-api"
    );

    let pool = database::connect(&config.runtime.database).await?;
    tracing::info!("PostgreSQL connection ready");

    let cache = Cache::new(&config.runtime.cache)?;
    let cache_health = cache.health_check().await;
    if cache_health == CacheHealth::Healthy {
        tracing::info!("Redis-compatible cache connectivity ready");
    } else {
        tracing::warn!("Redis-compatible cache unavailable; continuing with degraded cache");
    }

    let state = AppState {
        database: pool.clone(),
        cache,
        request_timeout: Duration::from_secs(config.request_timeout_seconds),
    };
    let app = build_router(state, &config.cors_allowed_origins);

    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(bind_addr = %config.bind_addr, "OMICX API listening");

    let grace = Duration::from_secs(config.runtime.shutdown_grace_seconds);
    serve_with_shutdown(listener, app, shutdown::shutdown_signal(), grace).await?;

    if tokio::time::timeout(grace, pool.close()).await.is_err() {
        tracing::warn!("PostgreSQL pool close exceeded shutdown grace period");
    }

    tracing::info!("omicx-api stopped");
    Ok(())
}
