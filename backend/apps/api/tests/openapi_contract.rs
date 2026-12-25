mod support;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

use support::{test_router, unreachable_cache, unreachable_pool};

#[tokio::test]
async fn openapi_endpoint_matches_committed_contract() {
    let app = test_router(unreachable_pool(), unreachable_cache());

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
    for path in [
        "/health/live",
        "/health/ready",
        "/api/v1/auth/register",
        "/api/v1/auth/verify-email",
        "/api/v1/auth/resend-verification",
        "/api/v1/auth/login",
        "/api/v1/auth/logout",
        "/api/v1/me",
        "/api/v1/auth/password/forgot",
        "/api/v1/auth/password/reset",
        "/api/v1/organizations",
        "/api/v1/channels",
        "/api/v1/channels/{channel_id}/verification",
        "/api/v1/channels/{channel_id}/health",
        "/api/v1/conversations",
        "/api/v1/conversations/{conversation_id}/messages",
        "/api/v1/conversations/{conversation_id}/transfer",
        "/api/v1/routing-exceptions",
        "/api/v1/public/website-chat/{public_id}/bootstrap",
        "/api/v1/public/website-chat/{public_id}/session",
        "/api/v1/public/website-chat/{public_id}/messages",
        "/api/v1/webhooks/whatsapp",
    ] {
        assert!(served["paths"][path].is_object(), "missing path {path}");
    }
    assert!(served["paths"].get("/api/v1/openapi.json").is_none());
    assert!(served["components"]["securitySchemes"]["cookieAuth"].is_object());
}
