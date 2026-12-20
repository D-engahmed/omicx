use std::process::ExitCode;

use omicx_runtime::config::RuntimeConfig;
use omicx_runtime::errors::RuntimeError;
use omicx_runtime::shutdown;
use omicx_runtime::telemetry;
use omicx_worker::run_with_shutdown;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("omicx-worker failed: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), RuntimeError> {
    dotenvy::dotenv().ok();

    let config = RuntimeConfig::from_env()?;
    telemetry::init(config.logging.format)?;

    tracing::info!(
        environment = config.logging.environment.as_str(),
        "starting omicx-worker"
    );

    run_with_shutdown(config, shutdown::shutdown_signal()).await
}
