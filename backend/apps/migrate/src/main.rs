use std::process::ExitCode;

use omicx_runtime::config::{DatabaseConfig, LoggingConfig};
use omicx_runtime::database;
use omicx_runtime::errors::RuntimeError;
use omicx_runtime::telemetry;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("omicx-migrate failed: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), RuntimeError> {
    dotenvy::dotenv().ok();

    let logging = LoggingConfig::from_env()?;
    let migration_key = if std::env::var_os("MIGRATION_DATABASE_URL").is_some() {
        "MIGRATION_DATABASE_URL"
    } else {
        "DATABASE_URL"
    };
    let database_config = DatabaseConfig::from_env_named(migration_key)?;
    telemetry::init(logging.format)?;

    let pool = database::connect(&database_config).await?;
    database::run_migrations(&pool).await?;
    tracing::info!("database migrations applied");

    pool.close().await;
    Ok(())
}
