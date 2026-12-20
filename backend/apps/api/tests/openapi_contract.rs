use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use omicx_api::{AppState, build_router};
use omicx_runtime::cache::Cache;
use omicx_runtime::config::CacheConfig;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

#[tokio::test]
async fn openapi_endpoint_matches_committed_contract() {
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

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/openapi.json")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router should respond");

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("OpenAPI response body should be readable");
    let served: Value = serde_json::from_slice(&bytes).expect("OpenAPI response should be JSON");

    let committed_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../contracts/openapi/openapi.json"
    );
    let committed_text = std::fs::read_to_string(committed_path)
        .expect("contracts/openapi/openapi.json must exist; generate it with generate-openapi");
    let committed: Value =
        serde_json::from_str(&committed_text).expect("committed OpenAPI contract should be JSON");

    assert_eq!(
        served, committed,
        "committed OpenAPI contract is stale; regenerate contracts/openapi/openapi.json"
    );
    assert!(served["paths"]["/health/live"].is_object());
    assert!(served["paths"]["/health/ready"].is_object());
    assert!(served["paths"].get("/api/v1/openapi.json").is_none());
}
