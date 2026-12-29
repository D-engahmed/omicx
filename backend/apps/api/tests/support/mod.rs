#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::Response;
use omicx_api::auth::SecurityConfig;
use omicx_api::channels::credentials::ChannelCredentialCipher;
use omicx_api::email::{CapturingEmailSender, EmailSender};
use omicx_api::identity::password::PasswordService;
use omicx_api::outbox::{OutboxCipher, OutboxRunStats, process_outbox_batch};
use omicx_api::realtime::{RealtimeConfig, RealtimeState};
use omicx_api::{AppState, build_router};
use omicx_runtime::cache::Cache;
use omicx_runtime::config::{
    CacheConfig, ChannelCredentialKeyConfig, DatabaseConfig, EmailPayloadKeyConfig, Environment,
    WhatsAppConfig,
};
use omicx_runtime::database;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

pub const ALLOWED_ORIGIN: &str = "https://localhost:5173";

static NEXT_TEST_SOURCE: AtomicU32 = AtomicU32::new(0);

fn next_source_addr() -> SocketAddr {
    let value = std::process::id()
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(NEXT_TEST_SOURCE.fetch_add(1, Ordering::Relaxed))
        & 0x00FF_FFFF;
    let second = ((value >> 16) & 0xff) as u8;
    let third = ((value >> 8) & 0xff) as u8;
    let fourth = (value & 0xff) as u8;
    SocketAddr::from(([127, second, third, fourth], 40_000))
}

pub fn security_config() -> Arc<SecurityConfig> {
    Arc::new(SecurityConfig::new(
        ALLOWED_ORIGIN,
        vec![ALLOWED_ORIGIN.to_owned()],
        1_800,
        43_200,
    ))
}

pub fn unreachable_pool() -> PgPool {
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(250))
        .connect_lazy("postgres://omicx:unused@127.0.0.1:1/omicx")
        .expect("lazy test pool URL should be valid")
}

pub fn unreachable_cache() -> Cache {
    Cache::new(&CacheConfig {
        url: "redis://127.0.0.1:1/0".to_owned(),
        connect_timeout_seconds: 1,
    })
    .expect("lazy test cache URL should be valid")
}

pub fn real_cache() -> Cache {
    let config = CacheConfig::from_env().expect(
        "REDIS_URL must be set for API integration tests (see docs/development/local-development.md)",
    );
    Cache::new(&CacheConfig {
        url: config.url,
        // Integration tests can run several binaries concurrently on a busy
        // developer machine. Keep the fail-closed behavior but allow the test
        // cache more headroom than the production default.
        connect_timeout_seconds: 10,
    })
    .expect("valid Redis configuration should construct a client")
}

pub async fn real_pool() -> PgPool {
    let config = DatabaseConfig::from_env().expect(
        "DATABASE_URL must be set for API integration tests (see docs/development/local-development.md)",
    );
    PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(30))
        .connect(&config.url)
        .await
        .expect("PostgreSQL must be reachable for API integration tests")
}

pub fn migration_database_config() -> DatabaseConfig {
    let key = if std::env::var_os("MIGRATION_DATABASE_URL").is_some() {
        "MIGRATION_DATABASE_URL"
    } else {
        "DATABASE_URL"
    };
    DatabaseConfig::from_env_named(key).expect(
        "MIGRATION_DATABASE_URL (or a migration-capable DATABASE_URL) must be set for API integration tests",
    )
}

pub async fn migration_pool() -> PgPool {
    let config = migration_database_config();
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(30))
        .connect(&config.url)
        .await
        .expect("migration PostgreSQL role must be reachable for API integration tests")
}

pub async fn run_migrations() -> PgPool {
    let admin = migration_pool().await;
    database::run_migrations(&admin)
        .await
        .expect("database migrations should apply");
    admin
}

pub fn outbox_cipher() -> Arc<OutboxCipher> {
    let config = EmailPayloadKeyConfig::from_env(Environment::Development)
        .expect("development outbox key configuration should parse");
    Arc::new(OutboxCipher::from_config(&config))
}

pub fn build_test_router(
    pool: PgPool,
    cache: Cache,
    email_sender: Arc<dyn EmailSender>,
    security: Arc<SecurityConfig>,
) -> Router {
    build_test_router_with_realtime(
        pool,
        cache,
        email_sender,
        security,
        RealtimeConfig::default(),
    )
}

pub fn build_test_router_with_realtime(
    pool: PgPool,
    cache: Cache,
    email_sender: Arc<dyn EmailSender>,
    security: Arc<SecurityConfig>,
    realtime_config: RealtimeConfig,
) -> Router {
    let channel_key = ChannelCredentialKeyConfig::from_env(Environment::Development)
        .expect("development channel credential key configuration should parse");
    let whatsapp = WhatsAppConfig::from_env(Environment::Development)
        .expect("development WhatsApp configuration should parse");
    let state = AppState {
        database: pool,
        cache,
        request_timeout: Duration::from_secs(30),
        security,
        email_sender,
        outbox_cipher: outbox_cipher(),
        channel_credential_cipher: Arc::new(ChannelCredentialCipher::from_config(&channel_key)),
        whatsapp_config: Arc::new(whatsapp),
        password_service: PasswordService::new().expect("password service should initialize"),
        realtime: Arc::new(RealtimeState::new(realtime_config)),
    };
    build_router(state, &[ALLOWED_ORIGIN.to_owned()])
}

pub fn test_router(pool: PgPool, cache: Cache) -> Router {
    let email = Arc::new(CapturingEmailSender::new(ALLOWED_ORIGIN));
    build_test_router(pool, cache, email, security_config())
}

#[derive(Clone)]
pub struct TestApp {
    pub router: Router,
    pub pool: PgPool,
    pub admin: PgPool,
    pub cache: Cache,
    pub email: CapturingEmailSender,
    pub source: SocketAddr,
}

impl TestApp {
    pub async fn new() -> Self {
        let admin = run_migrations().await;
        let pool = real_pool().await;
        let cache = real_cache();
        let email = CapturingEmailSender::new(ALLOWED_ORIGIN);
        let router = build_test_router(
            pool.clone(),
            cache.clone(),
            Arc::new(email.clone()),
            security_config(),
        );
        Self {
            router,
            pool,
            admin,
            cache,
            email,
            source: next_source_addr(),
        }
    }

    pub fn app_with_unreachable_cache(&self) -> Router {
        build_test_router(
            self.pool.clone(),
            unreachable_cache(),
            Arc::new(self.email.clone()),
            security_config(),
        )
    }

    pub fn with_fresh_source(&self) -> Self {
        let mut app = self.clone();
        app.source = next_source_addr();
        app
    }

    pub async fn request(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        origin: Option<&str>,
        cookie: Option<&str>,
    ) -> Response {
        send_request_with_source(
            &self.router,
            self.source,
            method,
            uri,
            body,
            origin,
            cookie,
            &[],
        )
        .await
    }

    pub async fn request_with_headers(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        origin: Option<&str>,
        cookie: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> Response {
        send_request_with_source(
            &self.router,
            self.source,
            method,
            uri,
            body,
            origin,
            cookie,
            extra_headers,
        )
        .await
    }

    pub async fn api_json(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        cookie: Option<&str>,
    ) -> Response {
        self.request(method, uri, body, Some(ALLOWED_ORIGIN), cookie)
            .await
    }

    /// Delivers only pending outbox messages for one recipient. Existing
    /// integration tests use unique email addresses and run concurrently, so
    /// draining the global queue from every test would let one test steal
    /// another test's captured message.
    pub async fn deliver_outbox_for(&self, recipient: &str) -> usize {
        let rows = sqlx::query_as::<
            _,
            (
                uuid::Uuid,
                String,
                uuid::Uuid,
                Vec<u8>,
                Vec<u8>,
                String,
                Option<uuid::Uuid>,
            ),
        >(
            "SELECT id, kind, context_id, payload_ciphertext, nonce, key_id, organization_id
             FROM email_outbox
             WHERE status = 'pending'
             ORDER BY created_at, id",
        )
        .fetch_all(&self.admin)
        .await
        .expect("pending outbox rows should be readable by migration role");
        let cipher = outbox_cipher();
        let mut delivered = 0usize;
        for (id, kind, context_id, ciphertext, nonce, key_id, _organization_id) in rows {
            let Ok(payload) = cipher.decrypt(&key_id, &kind, context_id, &nonce, &ciphertext)
            else {
                continue;
            };
            if !payload.recipient.eq_ignore_ascii_case(recipient.trim()) {
                continue;
            }
            let send_result = match kind.as_str() {
                "email_verification" => {
                    self.email
                        .send_verification_email(&payload.recipient, &payload.token)
                        .await
                }
                "password_reset" => {
                    self.email
                        .send_password_reset_email(&payload.recipient, &payload.token)
                        .await
                }
                "organization_invitation" => {
                    self.email
                        .send_invitation_email(
                            &payload.recipient,
                            &payload.token,
                            payload
                                .organization_name
                                .as_deref()
                                .unwrap_or("your organization"),
                        )
                        .await
                }
                _ => continue,
            };
            if send_result.is_ok() {
                sqlx::query(
                    "UPDATE email_outbox
                     SET status = 'delivered', delivered_at = NOW(), lease_owner = NULL,
                         lease_expires_at = NULL, updated_at = NOW(), attempt_count = attempt_count + 1
                     WHERE id = $1 AND status = 'pending'",
                )
                .bind(id)
                .execute(&self.admin)
                .await
                .expect("marking targeted outbox row delivered should succeed");
                delivered += 1;
            }
        }
        delivered
    }

    /// Drains the durable outbox using the test capturing sender. The HTTP API
    /// itself never performs synchronous email delivery.
    pub async fn drain_outbox(&self) -> OutboxRunStats {
        let mut total = OutboxRunStats::default();
        let cipher = outbox_cipher();
        loop {
            let stats = process_outbox_batch(
                &self.pool,
                &self.email,
                cipher.as_ref(),
                "test-worker",
                50,
                60,
            )
            .await
            .expect("outbox drain should succeed");
            total.claimed += stats.claimed;
            total.delivered += stats.delivered;
            total.retry_scheduled += stats.retry_scheduled;
            total.terminal_failed += stats.terminal_failed;
            if stats.claimed == 0 {
                break;
            }
        }
        total
    }
}

pub async fn send_request(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    origin: Option<&str>,
    cookie: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> Response {
    send_request_with_source(
        app,
        SocketAddr::from(([127, 0, 0, 1], 0)),
        method,
        uri,
        body,
        origin,
        cookie,
        extra_headers,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn send_request_with_source(
    app: &Router,
    source: SocketAddr,
    method: Method,
    uri: &str,
    body: Option<Value>,
    origin: Option<&str>,
    cookie: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }

    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };

    let mut request = builder.body(body).expect("valid test request");
    request.extensions_mut().insert(ConnectInfo(source));
    app.clone()
        .oneshot(request)
        .await
        .expect("router should respond")
}

pub async fn response_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body should be readable");
    serde_json::from_slice(&bytes).expect("response body should be JSON")
}

/// Reads a bounded response body, then asserts the expected HTTP status with a
/// diagnostic that includes both the status and a safe, truncated body. Use
/// this before indexing JSON so a failed request never produces an unrelated
/// `Option::unwrap()` panic.
pub async fn response_json_with_status(response: Response, expected: StatusCode) -> Value {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body should be readable");
    let body = serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|_| {
        let text = String::from_utf8_lossy(&bytes);
        serde_json::json!({
            "unparsed_body": text.chars().take(2048).collect::<String>()
        })
    });
    let safe_body: String = body.to_string().chars().take(2048).collect();
    assert_eq!(
        status, expected,
        "unexpected HTTP status; safe response body: {safe_body}"
    );
    body
}

pub async fn response_error_code(response: Response) -> String {
    response_json(response).await["error"]["code"]
        .as_str()
        .expect("error response should have a code")
        .to_owned()
}

pub fn first_set_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

pub fn cookie_pair(set_cookie: &str) -> String {
    set_cookie
        .split(';')
        .next()
        .expect("Set-Cookie should contain a name=value pair")
        .trim()
        .to_owned()
}

pub fn cookie_token(cookie_pair: &str) -> String {
    cookie_pair
        .split_once('=')
        .map(|(_, value)| value.to_owned())
        .expect("cookie pair should include a value")
}

pub async fn register_and_verify(app: &TestApp, email: &str, password: &str) -> (Value, String) {
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(serde_json::json!({ "email": email, "password": password })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = response_json(response).await;

    app.deliver_outbox_for(email).await;
    let messages = app.email.take_messages().await;
    let verification = messages
        .into_iter()
        .find(|message| message.to.eq_ignore_ascii_case(email))
        .expect("registration should send a verification email");

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(serde_json::json!({ "token": verification.token })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    (body, verification.token)
}

pub async fn login(app: &TestApp, email: &str, password: &str) -> (String, String) {
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(serde_json::json!({ "email": email, "password": password })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let set_cookie = first_set_cookie(response.headers()).expect("login should set a cookie");
    let cookie = cookie_pair(&set_cookie);
    (cookie, set_cookie)
}

pub fn unique_email(prefix: &str) -> String {
    format!("{prefix}-{}@example.com", uuid::Uuid::new_v4())
}
