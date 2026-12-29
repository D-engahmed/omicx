use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use omicx_api::auth::SecurityConfig;
use omicx_api::channels::credentials::ChannelCredentialCipher;
use omicx_api::email::{EmailSender, SmtpEmailSender};
use omicx_api::identity::password::PasswordService;
use omicx_api::outbox::OutboxCipher;
use omicx_api::realtime::{RealtimeConfig, RealtimeState};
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

    let password_service = PasswordService::new()
        .map_err(|_| RuntimeError::Startup("password hashing initialization failed"))?;
    let email_sender: Arc<dyn EmailSender> = Arc::new(
        SmtpEmailSender::new(&config.email, &config.public_url)
            .map_err(|_| RuntimeError::Startup("email sender configuration is invalid"))?,
    );
    let security = Arc::new(SecurityConfig::new(
        config.public_url.clone(),
        config.cors_allowed_origins.clone(),
        config.session_idle_timeout_seconds,
        config.session_absolute_timeout_seconds,
    ));
    let outbox_cipher = Arc::new(OutboxCipher::from_config(&config.email_payload_key));
    let channel_credential_cipher = Arc::new(ChannelCredentialCipher::from_config(
        &config.channel_credential_key,
    ));

    let realtime = Arc::new(RealtimeState::new(RealtimeConfig {
        heartbeat_interval: Duration::from_secs(config.realtime_heartbeat_seconds),
        idle_timeout: Duration::from_secs(config.realtime_idle_timeout_seconds),
        reconcile_interval: Duration::from_secs(config.realtime_reconcile_interval_seconds),
        handshake_timeout: Duration::from_secs(10),
        max_connections: usize::try_from(config.realtime_max_connections).unwrap_or(1024),
        max_connections_per_membership: usize::try_from(
            config.realtime_max_connections_per_membership,
        )
        .unwrap_or(5),
        max_visitor_connections_per_visitor: 3,
    }));

    let state = AppState {
        database: pool.clone(),
        cache,
        request_timeout: Duration::from_secs(config.request_timeout_seconds),
        security,
        email_sender,
        outbox_cipher,
        channel_credential_cipher,
        whatsapp_config: Arc::new(config.whatsapp.clone()),
        password_service,
        realtime,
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
