use std::sync::Arc;
use std::time::Duration;

use redis::Client;
use redis::aio::{MultiplexedConnection, PubSub};
use thiserror::Error;
use tokio::sync::Mutex;

use crate::config::CacheConfig;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CacheError {
    #[error("invalid Redis client configuration")]
    InvalidClient,
    #[error("Redis-compatible cache unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheHealth {
    Healthy,
    Degraded,
}

impl CacheHealth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "ok",
            Self::Degraded => "degraded",
        }
    }
}

/// Asynchronous Redis-compatible client wrapper.
///
/// The client is initialized from validated configuration. Connectivity is
/// checked with a bounded `PING`; failures are reported as degraded and never
/// panic or terminate the API/Worker.
#[derive(Clone)]
pub struct Cache {
    client: Arc<Client>,
    timeout: Duration,
    connection: Arc<Mutex<Option<MultiplexedConnection>>>,
}

impl Cache {
    pub fn new(config: &CacheConfig) -> Result<Self, CacheError> {
        let client = Client::open(config.url.as_str()).map_err(|_| CacheError::InvalidClient)?;

        Ok(Self {
            client: Arc::new(client),
            timeout: Duration::from_secs(config.connect_timeout_seconds),
            connection: Arc::new(Mutex::new(None)),
        })
    }

    async fn connection(&self) -> Result<MultiplexedConnection, CacheError> {
        let mut guard = self.connection.lock().await;
        if let Some(connection) = guard.as_ref() {
            return Ok(connection.clone());
        }

        let connection =
            tokio::time::timeout(self.timeout, self.client.get_multiplexed_async_connection())
                .await
                .map_err(|_| CacheError::Unavailable)?
                .map_err(|_| CacheError::Unavailable)?;

        *guard = Some(connection.clone());
        Ok(connection)
    }

    async fn clear_connection(&self) {
        *self.connection.lock().await = None;
    }

    pub async fn health_check(&self) -> CacheHealth {
        let check = async {
            let mut connection = self.connection().await.map_err(|_| ())?;

            let pong: String = redis::cmd("PING")
                .query_async(&mut connection)
                .await
                .map_err(|_| ())?;

            if pong == "PONG" { Ok(()) } else { Err(()) }
        };

        match tokio::time::timeout(self.timeout, check).await {
            Ok(Ok(())) => CacheHealth::Healthy,
            _ => {
                self.clear_connection().await;
                CacheHealth::Degraded
            }
        }
    }

    /// Atomically increments a rate-limit counter and sets its expiry on the
    /// first increment. Errors are returned to the caller so sensitive actions
    /// can fail closed when Redis is unavailable.
    pub async fn increment_with_expiry(
        &self,
        key: &str,
        expiry_seconds: u64,
    ) -> Result<u64, CacheError> {
        let script = redis::Script::new(
            r#"
            local current = redis.call('INCR', KEYS[1])
            if current == 1 then
                redis.call('EXPIRE', KEYS[1], ARGV[1])
            end
            return current
            "#,
        );

        let operation = async {
            let mut connection = self.connection().await?;
            script
                .key(key)
                .arg(expiry_seconds)
                .invoke_async(&mut connection)
                .await
                .map_err(|_| CacheError::Unavailable)
        };

        match tokio::time::timeout(self.timeout, operation).await {
            Ok(Ok(count)) => Ok(count),
            Ok(Err(error)) => {
                self.clear_connection().await;
                Err(error)
            }
            Err(_) => {
                self.clear_connection().await;
                Err(CacheError::Unavailable)
            }
        }
    }

    /// Ephemeral wake-up publish. Callers must treat failure as a degraded
    /// notification path; durable PostgreSQL state remains authoritative.
    pub async fn publish(&self, channel: &str, payload: &str) -> Result<u64, CacheError> {
        let operation = async {
            let mut connection = self.connection().await?;
            redis::cmd("PUBLISH")
                .arg(channel)
                .arg(payload)
                .query_async::<u64>(&mut connection)
                .await
                .map_err(|_| CacheError::Unavailable)
        };

        match tokio::time::timeout(self.timeout, operation).await {
            Ok(Ok(count)) => Ok(count),
            Ok(Err(error)) => {
                self.clear_connection().await;
                Err(error)
            }
            Err(_) => {
                self.clear_connection().await;
                Err(CacheError::Unavailable)
            }
        }
    }

    /// Opens a dedicated Redis Pub/Sub connection and subscribes to one
    /// wake-up channel. Wake payloads contain only opaque identifiers.
    pub async fn subscribe(&self, channel: &str) -> Result<PubSub, CacheError> {
        let client = self.client.clone();
        let operation = async move {
            let mut pubsub = client
                .get_async_pubsub()
                .await
                .map_err(|_| CacheError::Unavailable)?;
            pubsub
                .subscribe(channel)
                .await
                .map_err(|_| CacheError::Unavailable)?;
            Ok::<PubSub, CacheError>(pubsub)
        };

        match tokio::time::timeout(self.timeout, operation).await {
            Ok(Ok(pubsub)) => Ok(pubsub),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(CacheError::Unavailable),
        }
    }
}
