use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omicx_api::channels::credentials::ChannelCredentialCipher;
use omicx_api::channels::meta::{MetaCloudProvider, SimulatedWhatsAppProvider, WhatsAppProvider};
use omicx_api::channels::worker::{
    fail_ineligible_queued_outbound, process_whatsapp_outbound_batch, purge_expired_test_content,
    reap_expired_outbound_leases,
};
use omicx_api::email::{EmailSender, SmtpEmailSender};
use omicx_api::outbox::{
    OutboxCipher, outbox_counts_by_status, process_outbox_batch, run_outbox_maintenance,
};
use omicx_api::realtime::{publish_pending_wakeups_best_effort, run_realtime_maintenance};
use omicx_runtime::cache::{Cache, CacheHealth};
use omicx_runtime::config::{RuntimeConfig, WhatsAppProviderMode, WorkerConfig};
use omicx_runtime::database;
use omicx_runtime::errors::RuntimeError;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Startup dependency status reported by the Worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupStatus {
    pub database_ok: bool,
    pub cache: CacheHealth,
}

/// Worker process: verifies dependencies, dispatches the encrypted transactional
/// email outbox, expires invitations, and cleans terminal outbox rows.
pub struct Worker {
    pool: PgPool,
    cache: Cache,
    shutdown_grace_seconds: u64,
    shutdown_tx: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

impl Worker {
    pub async fn start(config: &RuntimeConfig) -> Result<(Self, StartupStatus), RuntimeError> {
        let worker_config = WorkerConfig::from_runtime(config.clone())?;
        Self::start_with_config(&worker_config).await
    }

    pub async fn start_with_config(
        config: &WorkerConfig,
    ) -> Result<(Self, StartupStatus), RuntimeError> {
        let pool = database::connect(&config.runtime.database).await?;
        database::health_check(&pool).await?;

        let cache = Cache::new(&config.runtime.cache)?;
        let cache_status = cache.health_check().await;

        let sender: Arc<dyn EmailSender> = Arc::new(
            SmtpEmailSender::new(&config.email, &config.public_url)
                .map_err(|_| RuntimeError::Startup("email sender configuration is invalid"))?,
        );
        let cipher = Arc::new(OutboxCipher::from_config(&config.email_payload_key));
        let channel_cipher = Arc::new(ChannelCredentialCipher::from_config(
            &config.channel_credential_key,
        ));
        let whatsapp_provider: Arc<dyn WhatsAppProvider> = match config.whatsapp_provider_mode {
            WhatsAppProviderMode::Simulated => Arc::new(SimulatedWhatsAppProvider),
            WhatsAppProviderMode::Meta => Arc::new(
                MetaCloudProvider::new(
                    &config.whatsapp.graph_api_version,
                    Duration::from_secs(config.whatsapp_request_timeout_seconds),
                )
                .map_err(RuntimeError::Startup)?,
            ),
        };
        let whatsapp_batch_size = i32::try_from(config.whatsapp_outbound_batch_size).unwrap_or(10);
        let whatsapp_lease_seconds =
            i32::try_from(config.whatsapp_outbound_lease_seconds).unwrap_or(60);
        let worker_id = format!(
            "worker-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        );
        let poll_interval = Duration::from_millis(config.poll_interval_milliseconds);
        let batch_size = i32::try_from(config.outbox_batch_size).unwrap_or(10);
        let lease_seconds = i32::try_from(config.outbox_lease_seconds).unwrap_or(60);
        let retention_days = i32::try_from(config.outbox_retention_days).unwrap_or(7);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let task_pool = pool.clone();
        let wake_cache = cache.clone();

        let task = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(poll_interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut tick: u64 = 0;
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        match process_outbox_batch(
                            &task_pool,
                            sender.as_ref(),
                            &cipher,
                            &worker_id,
                            batch_size,
                            lease_seconds,
                        )
                        .await
                        {
                            Ok(stats) if stats.claimed > 0 => {
                                tracing::info!(
                                    claimed = stats.claimed,
                                    delivered = stats.delivered,
                                    retry_scheduled = stats.retry_scheduled,
                                    terminal_failed = stats.terminal_failed,
                                    "outbox batch processed"
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                tracing::warn!(error = %error, "outbox batch failed");
                            }
                        }

                        match reap_expired_outbound_leases(&task_pool).await {
                            Ok(reaped) if reaped > 0 => {
                                tracing::warn!(
                                    reaped,
                                    "expired outbound leases marked Delivery Unknown"
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                tracing::warn!(error = %error, "outbound lease reaping failed");
                            }
                        }
                        match fail_ineligible_queued_outbound(&task_pool).await {
                            Ok(failed) if failed > 0 => {
                                tracing::info!(
                                    failed,
                                    "ineligible queued outbound messages marked failed"
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                tracing::warn!(error = %error, "ineligible outbound queue sweep failed");
                            }
                        }
                        match process_whatsapp_outbound_batch(
                            &task_pool,
                            whatsapp_provider.as_ref(),
                            &channel_cipher,
                            &worker_id,
                            whatsapp_lease_seconds,
                            whatsapp_batch_size,
                        )
                        .await
                        {
                            Ok(stats) if stats.claimed > 0 => {
                                tracing::info!(
                                    claimed = stats.claimed,
                                    accepted = stats.accepted,
                                    retry_scheduled = stats.retry_scheduled,
                                    failed = stats.failed,
                                    delivery_unknown = stats.delivery_unknown,
                                    errors = stats.errors,
                                    "WhatsApp outbound batch processed"
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                tracing::warn!(error = %error, "WhatsApp outbound batch failed");
                            }
                        }

                        // Publish durable events as identifier-only Redis wake-ups
                        // after every batch transition. A Redis failure leaves
                        // notified_at NULL so cursor reconciliation/retry recovers.
                        publish_pending_wakeups_best_effort(&task_pool, &wake_cache).await;

                        tick = tick.wrapping_add(1);
                        if tick == 1 || tick.is_multiple_of(10) {
                            match run_realtime_maintenance(&task_pool, 1000).await {
                                Ok(stats)
                                    if stats.notifications_deleted > 0
                                        || stats.events_deleted > 0
                                        || stats.visitor_tickets_deleted > 0 =>
                                {
                                    tracing::info!(
                                        notifications_deleted = stats.notifications_deleted,
                                        events_deleted = stats.events_deleted,
                                        visitor_tickets_deleted = stats.visitor_tickets_deleted,
                                        "realtime retention maintenance completed"
                                    );
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    tracing::warn!(error = %error, "realtime retention maintenance failed");
                                }
                            }
                            match purge_expired_test_content(&task_pool).await {
                                Ok(purged) if purged > 0 => {
                                    tracing::info!(
                                        purged,
                                        "expired activation-test content purged"
                                    );
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    tracing::warn!(error = %error, "test content purge failed");
                                }
                            }
                            match run_outbox_maintenance(&task_pool, retention_days).await {
                                Ok((expired, deleted)) if expired > 0 || deleted > 0 => {
                                    tracing::info!(
                                        expired_invitations = expired,
                                        deleted_outbox_rows = deleted,
                                        "outbox maintenance completed"
                                    );
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    tracing::warn!(error = %error, "outbox maintenance failed");
                                }
                            }
                            if let Ok(counts) = outbox_counts_by_status(&task_pool).await {
                                for (status, count) in counts {
                                    tracing::info!(outbox_status = %status, count, "outbox status metric");
                                }
                            }
                        }
                    }
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                }
            }
        });

        Ok((
            Self {
                pool,
                cache,
                shutdown_grace_seconds: config.runtime.shutdown_grace_seconds,
                shutdown_tx: Some(shutdown_tx),
                task: Some(task),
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

    pub async fn shutdown(mut self) {
        let grace = Duration::from_secs(self.shutdown_grace_seconds);
        if let Some(shutdown_tx) = self.shutdown_tx.take() {
            let _ = shutdown_tx.send(true);
        }
        if let Some(task) = self.task.take()
            && tokio::time::timeout(grace, task).await.is_err()
        {
            tracing::warn!("outbox worker task did not stop within shutdown grace period");
        }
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
