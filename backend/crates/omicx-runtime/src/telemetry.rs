use thiserror::Error;
use tracing_subscriber::EnvFilter;

use crate::config::LogFormat;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TelemetryError {
    #[error("failed to initialize structured logging")]
    Init,
}

/// Initializes tracing with readable development logs or structured JSON logs.
///
/// Log redaction is enforced by construction: call sites never log config URLs,
/// headers, request bodies, or credentials.
pub fn init(format: LogFormat) -> Result<(), TelemetryError> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let result = match format {
        LogFormat::Pretty => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .pretty()
            .try_init(),
        LogFormat::Json => tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .try_init(),
    };

    result.map_err(|_| TelemetryError::Init)
}
