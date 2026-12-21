use thiserror::Error;

use crate::cache::CacheError;
use crate::config::ConfigError;
use crate::database::DatabaseError;
use crate::telemetry::TelemetryError;

/// Top-level runtime error with safe, secret-free display output.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error(transparent)]
    Cache(#[from] CacheError),
    #[error(transparent)]
    Telemetry(#[from] TelemetryError),
    #[error("startup error: {0}")]
    Startup(&'static str),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
