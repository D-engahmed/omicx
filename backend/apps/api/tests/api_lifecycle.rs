use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use omicx_api::{AppState, build_router, serve_with_shutdown};
use omicx_runtime::cache::Cache;
use omicx_runtime::config::CacheConfig;
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;

#[tokio::test]
async fn api_serves_requests_and_shuts_down_when_signal_resolves() {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(250))
        .connect_lazy("postgres://omicx:unused@127.0.0.1:1/omicx")
        .expect("lazy test pool URL should be valid");
    let cache = Cache::new(&CacheConfig {
        url: "redis://127.0.0.1:1/0".to_owned(),
        connect_timeout_seconds: 1,
    })
    .expect("valid Redis URL should construct a client");

    let app = build_router(
        AppState {
            database: pool,
            cache,
            request_timeout: Duration::from_secs(2),
        },
        &[],
    );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("ephemeral listener should bind");
    let address = listener
        .local_addr()
        .expect("listener should have an address");

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve_with_shutdown(
        listener,
        app,
        async move {
            let _ = shutdown_rx.await;
        },
        Duration::from_secs(2),
    ));

    tokio::time::sleep(Duration::from_millis(100)).await;

    let response = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(address).expect("server should accept connections");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout should be set");
        stream
            .write_all(b"GET /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .expect("request should be written");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("response should be readable");
        response
    })
    .await
    .expect("client task should complete");

    assert!(
        response.starts_with("HTTP/1.1 200"),
        "expected 200 response, got: {response}"
    );
    assert!(response.contains("\"status\":\"ok\""));

    let _ = shutdown_tx.send(());
    let result = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("API server should shut down within the test timeout")
        .expect("API server task should not panic");

    assert!(result.is_ok(), "API server should shut down cleanly");
}
