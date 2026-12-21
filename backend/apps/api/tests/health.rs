mod support;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

use support::{
    ALLOWED_ORIGIN, real_cache, real_pool as support_real_pool, response_json, test_router,
    unreachable_cache, unreachable_pool,
};

async fn real_pool() -> PgPool {
    support_real_pool().await
}

async fn json_body(response: axum::response::Response) -> Value {
    response_json(response).await
}

async fn get(app: Router, uri: &str) -> axum::response::Response {
    app.oneshot(
        Request::builder()
            .method("GET")
            .uri(uri)
            .body(Body::empty())
            .expect("valid request"),
    )
    .await
    .expect("router should respond")
}

#[tokio::test]
async fn live_endpoint_returns_200_without_dependencies_and_sets_headers() {
    let app = test_router(unreachable_pool(), unreachable_cache());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/health/live")
                .header("origin", ALLOWED_ORIGIN)
                .header("x-request-id", "test-request-123")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router should respond");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("x-request-id")
            .and_then(|value| value.to_str().ok()),
        Some("test-request-123")
    );
    assert_eq!(
        response
            .headers()
            .get("x-correlation-id")
            .and_then(|value| value.to_str().ok()),
        Some("test-request-123")
    );
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok()),
        Some(ALLOWED_ORIGIN)
    );
    assert_eq!(
        response
            .headers()
            .get("x-content-type-options")
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        response
            .headers()
            .get("x-frame-options")
            .and_then(|value| value.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );

    let body = json_body(response).await;
    assert_eq!(body, serde_json::json!({ "status": "ok" }));
}

#[tokio::test]
async fn live_endpoint_does_not_echo_untrusted_request_id() {
    let app = test_router(unreachable_pool(), unreachable_cache());

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/health/live")
                .header("x-request-id", "bad value")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router should respond");

    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .expect("generated request ID should be present");
    assert_ne!(request_id, "bad value");
    assert!(!request_id.is_empty());
}

#[tokio::test]
async fn ready_returns_503_when_postgres_is_unavailable_and_reports_cache_degraded() {
    let app = test_router(unreachable_pool(), unreachable_cache());

    let response = get(app, "/health/ready").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    let body = json_body(response).await;
    assert_eq!(
        body,
        serde_json::json!({
            "status": "unavailable",
            "checks": {
                "database": "unavailable",
                "cache": "degraded"
            }
        })
    );
    let serialized = body.to_string();
    assert!(!serialized.contains("postgres://"));
    assert!(!serialized.contains("postgres_unused_password"));
}

#[tokio::test]
async fn ready_returns_200_when_postgres_is_available_and_reports_redis_degraded() {
    let app = test_router(real_pool().await, unreachable_cache());

    let response = get(app, "/health/ready").await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response).await;
    assert_eq!(
        body,
        serde_json::json!({
            "status": "ready",
            "checks": {
                "database": "ok",
                "cache": "degraded"
            }
        })
    );
}

#[tokio::test]
async fn ready_returns_200_when_postgres_and_redis_are_available() {
    let app = test_router(real_pool().await, real_cache());

    let response = get(app, "/health/ready").await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response).await;
    assert_eq!(
        body,
        serde_json::json!({
            "status": "ready",
            "checks": {
                "database": "ok",
                "cache": "ok"
            }
        })
    );
}

#[tokio::test]
async fn unknown_routes_and_methods_return_consistent_json_errors() {
    let app = test_router(unreachable_pool(), unreachable_cache());

    let not_found_response = get(app.clone(), "/does-not-exist").await;
    assert_eq!(not_found_response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(not_found_response).await,
        serde_json::json!({
            "error": {
                "code": "not_found",
                "message": "Resource not found"
            }
        })
    );

    let method_response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/health/live")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("router should respond");

    assert_eq!(method_response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        json_body(method_response).await,
        serde_json::json!({
            "error": {
                "code": "method_not_allowed",
                "message": "Method not allowed for this resource"
            }
        })
    );
}
