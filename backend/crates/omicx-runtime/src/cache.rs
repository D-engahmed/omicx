use std::sync::Arc;
use std::time::Duration;

use redis::Client;
use thiserror::Error;

use crate::config::CacheConfig;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CacheError {
    #[error("invalid Redis client configuration")]
    InvalidClient,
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
}

impl Cache {
    pub fn new(config: &CacheConfig) -> Result<Self, CacheError> {
        let client = Client::open(config.url.as_str()).map_err(|_| CacheError::InvalidClient)?;

        Ok(Self {
            client: Arc::new(client),
            timeout: Duration::from_secs(config.connect_timeout_seconds),
        })
    }

    pub async fn health_check(&self) -> CacheHealth {
        let check = async {
            let mut connection = self
                .client
                .get_multiplexed_async_connection()
                .await
                .map_err(|_| ())?;

            let pong: String = redis::cmd("PING")
                .query_async(&mut connection)
                .await
                .map_err(|_| ())?;

            if pong == "PONG" { Ok(()) } else { Err(()) }
        };

        match tokio::time::timeout(self.timeout, check).await {
            Ok(Ok(())) => CacheHealth::Healthy,
            _ => CacheHealth::Degraded,
        }
    }
}
