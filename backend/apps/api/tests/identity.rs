mod support;

use axum::http::{Method, StatusCode, header};
use omicx_api::crypto::sha256_base64;
use omicx_api::email::{CapturedEmail, EmailKind};
use serde_json::json;
use sqlx::PgPool;
use support::{
    ALLOWED_ORIGIN, TestApp, cookie_pair, cookie_token, first_set_cookie, login,
    register_and_verify, response_error_code, response_json, send_request_with_source,
    unique_email,
};
use uuid::Uuid;

const PASSWORD: &str = "Correct Password 42";
const NEW_PASSWORD: &str = "Replacement Password 43";

async fn take_email(app: &TestApp, to: &str, kind: EmailKind) -> CapturedEmail {
    app.deliver_outbox_for(to).await;
    let messages = app.email.take_messages().await;
    messages
        .into_iter()
        .find(|message| message.kind == kind && message.to.eq_ignore_ascii_case(to.trim()))
        .unwrap_or_else(|| panic!("expected {kind:?} email for {to}"))
}

async fn account_id_by_email(admin: &PgPool, normalized_email: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM user_accounts WHERE normalized_email = $1")
        .bind(normalized_email)
        .fetch_one(admin)
        .await
        .expect("account should exist")
}

async fn assert_error(response: axum::response::Response, status: StatusCode, code: &str) {
    assert_eq!(response.status(), status);
    assert!(first_set_cookie(response.headers()).is_none());
    assert_eq!(response_error_code(response).await, code);
}

fn assert_429(response: &axum::response::Response, retry_after: &str) {
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok()),
        Some(retry_after)
    );
}

#[tokio::test]
async fn registration_stores_argon2_hash_normalized_identity_and_hashed_single_use_token() {
    let app = TestApp::new().await;
    let local = format!("Mixed.Case+{}", Uuid::new_v4().simple());
    let trimmed_email = format!("{local}@Example.COM");
    let normalized_email = trimmed_email.to_ascii_lowercase();
    let raw_email = format!("  {trimmed_email}  ");

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": raw_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = response_json(response).await;
    assert_eq!(body["status"], "accepted");
    let message = body["message"].as_str().expect("accepted message");
    assert!(!message.contains(&trimmed_email));
    assert!(!body.to_string().contains(PASSWORD));

    let email = take_email(&app, &trimmed_email, EmailKind::Verification).await;
    assert!(email.token.len() >= 40);
    assert_eq!(
        email.link,
        format!("{ALLOWED_ORIGIN}/verify-email?token={}", email.token)
    );

    let (account_id, stored_email, stored_normalized, password_hash, verified): (
        Uuid,
        String,
        String,
        String,
        bool,
    ) = sqlx::query_as(
        "SELECT id, email, normalized_email, password_hash, (email_verified_at IS NOT NULL)
         FROM user_accounts WHERE normalized_email = $1",
    )
    .bind(&normalized_email)
    .fetch_one(&app.admin)
    .await
    .expect("registered account should exist");

    assert_eq!(stored_email, trimmed_email);
    assert_eq!(stored_normalized, normalized_email);
    assert!(password_hash.starts_with("$argon2id$"));
    assert!(!password_hash.contains(PASSWORD));
    assert!(!verified);

    let (token_hash, purpose, within_ttl): (String, String, bool) = sqlx::query_as(
        "SELECT token_hash, purpose, expires_at > NOW() + interval '23 hours'
         FROM auth_tokens
         WHERE user_account_id = $1 AND consumed_at IS NULL",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .expect("verification token should exist");

    assert_eq!(token_hash, sha256_base64(&email.token));
    assert_ne!(token_hash, email.token);
    assert_eq!(purpose, "email_verification");
    assert!(within_ttl);

    let duplicate_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({
                "email": normalized_email.to_ascii_uppercase(),
                "password": "Another Password 99"
            })),
            None,
        )
        .await;
    assert_eq!(duplicate_response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(duplicate_response).await, body);
    assert!(app.email.take_messages().await.is_empty());

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_accounts WHERE normalized_email = $1")
            .bind(&normalized_email)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(count, 1);

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": "not-a-valid-token" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;

    let verify_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": email.token })),
            None,
        )
        .await;
    assert_eq!(verify_response.status(), StatusCode::OK);
    assert_eq!(response_json(verify_response).await["status"], "verified");

    let (verified, consumed): (bool, bool) = sqlx::query_as(
        "SELECT account.email_verified_at IS NOT NULL, token.consumed_at IS NOT NULL
         FROM user_accounts account
         JOIN auth_tokens token ON token.user_account_id = account.id
         WHERE account.id = $1",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(verified);
    assert!(consumed);

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": email.token })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;

    // Expired tokens fail without verifying the account.
    let expiring_email = unique_email("expired-verification");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": expiring_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let expiring = take_email(&app, &expiring_email, EmailKind::Verification).await;
    sqlx::query(
        "UPDATE auth_tokens
         SET created_at = NOW() - interval '4 days', expires_at = NOW() - interval '3 days'
         WHERE token_hash = $1",
    )
    .bind(sha256_base64(&expiring.token))
    .execute(&app.admin)
    .await
    .unwrap();

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": expiring.token })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;

    let verified: bool = sqlx::query_scalar(
        "SELECT email_verified_at IS NOT NULL FROM user_accounts WHERE normalized_email = $1",
    )
    .bind(&expiring_email)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(!verified);
}

#[tokio::test]
async fn resend_verification_replaces_prior_token_and_never_enumerates_accounts() {
    let app = TestApp::new().await;
    let email = unique_email("resend");
    let normalized = email.to_ascii_lowercase();

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let first = take_email(&app, &email, EmailKind::Verification).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/resend-verification",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(response).await["status"], "accepted");
    let second = take_email(&app, &email, EmailKind::Verification).await;
    assert_ne!(second.token, first.token);

    let active_tokens: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_tokens
         WHERE user_account_id = (SELECT id FROM user_accounts WHERE normalized_email = $1)
           AND purpose = 'email_verification'
           AND consumed_at IS NULL",
    )
    .bind(&normalized)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(active_tokens, 1);

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": first.token })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": second.token })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/resend-verification",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(app.email.take_messages().await.is_empty());

    let unknown = unique_email("unknown-resend");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/resend-verification",
            Some(json!({ "email": unknown })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(response).await["status"], "accepted");
    assert!(app.email.take_messages().await.is_empty());

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/resend-verification",
            Some(json!({ "email": "not-an-email" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    )
    .await;
}

#[tokio::test]
async fn auth_input_validation_requires_trusted_origin_and_unknown_fields_are_rejected() {
    let app = TestApp::new().await;

    let response = app
        .request(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": unique_email("no-origin"), "password": PASSWORD })),
            None,
            None,
        )
        .await;
    assert_error(response, StatusCode::FORBIDDEN, "origin_rejected").await;

    let response = app
        .request(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": unique_email("bad-origin"), "password": PASSWORD })),
            Some("https://evil.example"),
            None,
        )
        .await;
    assert_error(response, StatusCode::FORBIDDEN, "origin_rejected").await;

    let invalid_email = "not-an-email@";
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": invalid_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_error(response, StatusCode::BAD_REQUEST, "validation_error").await;

    let weak_password_email = unique_email("weak-password");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": weak_password_email, "password": "short1" })),
            None,
        )
        .await;
    assert_error(response, StatusCode::BAD_REQUEST, "validation_error").await;

    let injected_email = unique_email("unknown-field");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({
                "email": injected_email,
                "password": PASSWORD,
                "email_verified": true
            })),
            None,
        )
        .await;
    assert_error(response, StatusCode::BAD_REQUEST, "validation_error").await;

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_accounts WHERE normalized_email IN ($1, $2)")
            .bind(&weak_password_email)
            .bind(&injected_email)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert!(app.email.take_messages().await.is_empty());
    assert_error(
        app.api_json(Method::GET, "/api/v1/me", None, None).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;
}

#[tokio::test]
async fn login_sets_host_prefixed_session_cookie_with_hashed_server_side_token() {
    let app = TestApp::new().await;
    let email = unique_email("login");
    register_and_verify(&app, &email, PASSWORD).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let set_cookie = first_set_cookie(response.headers()).expect("Set-Cookie header");
    assert!(set_cookie.starts_with("__Host-omicx_session="));
    assert!(set_cookie.contains("Path=/"));
    assert!(set_cookie.contains("Secure"));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Max-Age=43200"));
    assert!(!set_cookie.to_ascii_lowercase().contains("domain="));
    assert_eq!(response_json(response).await["status"], "authenticated");

    let cookie = cookie_pair(&set_cookie);
    let token = cookie_token(&cookie);
    assert!(token.len() >= 40);

    let account_id = account_id_by_email(&app.admin, &email).await;
    let (stored_hash, active, absolute_ok, idle_ok): (String, bool, bool, bool) = sqlx::query_as(
        "SELECT token_hash,
                revoked_at IS NULL,
                expires_at > NOW() + interval '11 hours',
                last_activity_at > NOW() - interval '1 minute'
         FROM sessions
         WHERE user_account_id = $1
         ORDER BY created_at DESC
         LIMIT 1",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(stored_hash, sha256_base64(&token));
    assert_ne!(stored_hash, token);
    assert!(active && absolute_ok && idle_ok);

    let raw_token_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(raw_token_rows, 0);

    let response = app
        .request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let me = response_json(response).await;
    assert_eq!(me["account"]["id"], account_id.to_string());
    assert_eq!(me["account"]["email"], email);
    assert_eq!(me["account"]["email_verified"], true);
    assert!(me["membership"].is_null());

    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, None)
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;
    assert_error(
        app.request(
            Method::GET,
            "/api/v1/me",
            None,
            None,
            Some("__Host-omicx_session=forged-token"),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;

    // Wrong credentials, unknown accounts, and unverified accounts share one
    // generic response shape and never set a cookie.
    let wrong_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": email, "password": "Wrong Password 99" })),
            None,
        )
        .await;
    assert_eq!(wrong_response.status(), StatusCode::UNAUTHORIZED);
    let wrong_body = response_json(wrong_response).await;

    let unknown_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": unique_email("missing-account"), "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(unknown_response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response_json(unknown_response).await, wrong_body);

    let unverified_email = unique_email("unverified-login");
    let register_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": unverified_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(register_response.status(), StatusCode::ACCEPTED);
    let _ = app.email.take_messages().await;
    let unverified_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": unverified_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(unverified_response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response_json(unverified_response).await, wrong_body);
}

#[tokio::test]
async fn sessions_slide_on_activity_expire_and_are_independently_revocable() {
    let app = TestApp::new().await;
    let email = unique_email("sessions");
    register_and_verify(&app, &email, PASSWORD).await;
    let account_id = account_id_by_email(&app.admin, &email).await;

    let (cookie_one, _) = login(&app, &email, PASSWORD).await;
    let (cookie_two, _) = login(&app, &email, PASSWORD).await;
    let token_one = cookie_token(&cookie_one);
    assert_ne!(cookie_one, cookie_two);

    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_one))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_two))
            .await
            .status(),
        StatusCode::OK
    );

    let logout_response = app
        .api_json(Method::POST, "/api/v1/auth/logout", None, Some(&cookie_one))
        .await;
    assert_eq!(logout_response.status(), StatusCode::OK);
    let clear_cookie = first_set_cookie(logout_response.headers()).unwrap();
    assert_eq!(response_json(logout_response).await["status"], "logged_out");
    assert!(clear_cookie.starts_with("__Host-omicx_session=;"));
    assert!(clear_cookie.contains("Max-Age=0"));
    assert!(clear_cookie.contains("Secure"));
    assert!(clear_cookie.contains("HttpOnly"));
    assert!(!clear_cookie.to_ascii_lowercase().contains("domain="));

    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_one))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;
    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_two))
            .await
            .status(),
        StatusCode::OK
    );

    // Repeating logout is safe and still clears the cookie.
    let repeat_logout = app
        .api_json(Method::POST, "/api/v1/auth/logout", None, None)
        .await;
    assert_eq!(repeat_logout.status(), StatusCode::OK);

    // Activity within the idle window extends last_activity_at.
    sqlx::query("UPDATE sessions SET last_activity_at = NOW() - interval '10 minutes' WHERE token_hash = $1")
        .bind(sha256_base64(&cookie_token(&cookie_two)))
        .execute(&app.admin)
        .await
        .unwrap();
    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_two))
            .await
            .status(),
        StatusCode::OK
    );
    let recently_active: bool = sqlx::query_scalar(
        "SELECT last_activity_at > NOW() - interval '5 seconds'
         FROM sessions WHERE token_hash = $1",
    )
    .bind(sha256_base64(&cookie_token(&cookie_two)))
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(recently_active);

    // Exceeding the idle timeout invalidates the session.
    sqlx::query("UPDATE sessions SET last_activity_at = NOW() - interval '31 minutes' WHERE token_hash = $1")
        .bind(sha256_base64(&cookie_token(&cookie_two)))
        .execute(&app.admin)
        .await
        .unwrap();
    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_two))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;

    // Exceeding the absolute expiry invalidates the session even if recently active.
    let (cookie_three, _) = login(&app, &email, PASSWORD).await;
    sqlx::query(
        "UPDATE sessions
         SET created_at = NOW() - interval '13 hours',
             last_activity_at = NOW(),
             expires_at = NOW() - interval '1 hour'
         WHERE token_hash = $1",
    )
    .bind(sha256_base64(&cookie_token(&cookie_three)))
    .execute(&app.admin)
    .await
    .unwrap();
    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie_three))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;

    let token_hashes: Vec<String> =
        sqlx::query_scalar("SELECT token_hash FROM sessions WHERE user_account_id = $1")
            .bind(account_id)
            .fetch_all(&app.admin)
            .await
            .unwrap();
    assert!(token_hashes.contains(&sha256_base64(&token_one)));
}

#[tokio::test]
async fn suspended_or_removed_membership_blocks_login_and_revokes_sessions() {
    let app = TestApp::new().await;
    let email = unique_email("suspension");
    register_and_verify(&app, &email, PASSWORD).await;
    let account_id = account_id_by_email(&app.admin, &email).await;
    let (cookie, _) = login(&app, &email, PASSWORD).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Original Organization" })),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let (membership_id, organization_id): (Uuid, Uuid) = sqlx::query_as(
        "SELECT id, organization_id FROM organization_memberships
         WHERE user_account_id = $1 AND state = 'active'",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();

    // The database must always retain at least one active Owner. Add a second
    // Owner before exercising suspension/removal of the original Owner.
    let second_owner_account_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_accounts
             (id, email, normalized_email, password_hash, email_verified_at)
         VALUES ($1, $2, $2, 'not-used-by-this-test', NOW())",
    )
    .bind(second_owner_account_id)
    .bind(unique_email("suspension-second-owner"))
    .execute(&app.admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO organization_memberships
             (id, organization_id, user_account_id, role, state)
         VALUES ($1, $2, $3, 'owner', 'active')",
    )
    .bind(Uuid::new_v4())
    .bind(organization_id)
    .bind(second_owner_account_id)
    .execute(&app.admin)
    .await
    .unwrap();

    sqlx::query("UPDATE organization_memberships SET state = 'suspended' WHERE id = $1")
        .bind(membership_id)
        .execute(&app.admin)
        .await
        .unwrap();

    let revoked: bool = sqlx::query_scalar(
        "SELECT bool_and(revoked_at IS NOT NULL) FROM sessions WHERE user_account_id = $1",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(revoked);

    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_error(response, StatusCode::UNAUTHORIZED, "invalid_credentials").await;

    sqlx::query("UPDATE organization_memberships SET state = 'removed' WHERE id = $1")
        .bind(membership_id)
        .execute(&app.admin)
        .await
        .unwrap();

    let (new_cookie, _) = login(&app, &email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Replacement Organization" })),
            Some(&new_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let (occupying, total): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state = 'active'), count(*)
         FROM organization_memberships WHERE user_account_id = $1",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(occupying, 1);
    assert_eq!(total, 2);

    let response = app
        .request(Method::GET, "/api/v1/me", None, None, Some(&new_cookie))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let me = response_json(response).await;
    assert_eq!(
        me["membership"]["organization"]["name"],
        "Replacement Organization"
    );
    assert_eq!(me["membership"]["role"], "owner");
    assert_eq!(me["membership"]["state"], "active");
}

#[tokio::test]
async fn password_reset_is_single_use_replaces_credentials_and_revokes_all_sessions() {
    let app = TestApp::new().await;
    let email = unique_email("password-reset");
    register_and_verify(&app, &email, PASSWORD).await;
    let account_id = account_id_by_email(&app.admin, &email).await;
    let (cookie, _) = login(&app, &email, PASSWORD).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let forgot_body = response_json(response).await;
    assert_eq!(forgot_body["status"], "accepted");
    let reset = take_email(&app, &email, EmailKind::PasswordReset).await;
    assert_eq!(
        reset.link,
        format!("{ALLOWED_ORIGIN}/reset-password?token={}", reset.token)
    );

    let (stored_hash, purpose, within_ttl): (String, String, bool) = sqlx::query_as(
        "SELECT token_hash, purpose, expires_at > NOW() + interval '29 minutes'
         FROM auth_tokens
         WHERE user_account_id = $1 AND purpose = 'password_reset' AND consumed_at IS NULL",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(stored_hash, sha256_base64(&reset.token));
    assert_eq!(purpose, "password_reset");
    assert!(within_ttl);

    // Invalid replacement password is rejected without consuming the token.
    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": reset.token, "new_password": "short1" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    )
    .await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": reset.token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["status"], "password_reset");

    assert_error(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    )
    .await;

    let old_login = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_error(old_login, StatusCode::UNAUTHORIZED, "invalid_credentials").await;
    let (_, _) = login(&app, &email, NEW_PASSWORD).await;

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": reset.token, "new_password": "Another Password 55" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;
    let (_, _) = login(&app, &email, NEW_PASSWORD).await;

    // Requesting a second reset invalidates the first active token.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let first_reset = take_email(&app, &email, EmailKind::PasswordReset).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(response).await, forgot_body);
    let second_reset = take_email(&app, &email, EmailKind::PasswordReset).await;
    assert_ne!(first_reset.token, second_reset.token);

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": first_reset.token, "new_password": "First Replacement 71" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": second_reset.token, "new_password": "Second Replacement 72" })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (_, _) = login(&app, &email, "Second Replacement 72").await;

    // Unknown and unverified accounts receive the same generic acceptance.
    let unknown = unique_email("unknown-recovery");
    let unknown_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": unknown })),
            None,
        )
        .await;
    assert_eq!(unknown_response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(unknown_response).await, forgot_body);
    assert!(app.email.take_messages().await.is_empty());

    let unverified_email = unique_email("unverified-recovery");
    let register = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": unverified_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(register.status(), StatusCode::ACCEPTED);
    let _ = app.email.take_messages().await;
    let unverified_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": unverified_email })),
            None,
        )
        .await;
    assert_eq!(unverified_response.status(), StatusCode::ACCEPTED);
    assert_eq!(response_json(unverified_response).await, forgot_body);
    assert!(app.email.take_messages().await.is_empty());

    // Expired reset tokens do not alter the password.
    let expired_email = unique_email("expired-recovery");
    register_and_verify(&app, &expired_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": expired_email })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let expired_reset = take_email(&app, &expired_email, EmailKind::PasswordReset).await;
    sqlx::query(
        "UPDATE auth_tokens
         SET created_at = NOW() - interval '2 hours', expires_at = NOW() - interval '1 hour'
         WHERE token_hash = $1",
    )
    .bind(sha256_base64(&expired_reset.token))
    .execute(&app.admin)
    .await
    .unwrap();

    assert_error(
        app.api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": expired_reset.token, "new_password": "Expired Replacement 73" })),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_token",
    )
    .await;
    let (_, _) = login(&app, &expired_email, PASSWORD).await;
}

#[tokio::test]
async fn authentication_and_recovery_fail_closed_when_redis_is_unavailable() {
    let app = TestApp::new().await;
    let bad_app = app.app_with_unreachable_cache();

    let email = unique_email("redis-unavailable");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let verification = take_email(&app, &email, EmailKind::Verification).await;

    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/verify-email",
        Some(json!({ "token": verification.token })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response_json(bad_response).await;
    assert_eq!(body["error"]["code"], "service_unavailable");
    assert!(!body.to_string().contains("127.0.0.1"));

    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/resend-verification",
        Some(json!({ "email": email })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(app.email.take_messages().await.is_empty());

    // The original token is still valid because the failed call did not consume it.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": verification.token })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let (cookie, _) = login(&app, &email, PASSWORD).await;

    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/login",
        Some(json!({ "email": email, "password": PASSWORD })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(first_set_cookie(bad_response.headers()).is_none());

    let new_email = unique_email("redis-register");
    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/register",
        Some(json!({ "email": new_email, "password": PASSWORD })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_accounts WHERE normalized_email = $1")
            .bind(&new_email)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert!(app.email.take_messages().await.is_empty());

    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/password/forgot",
        Some(json!({ "email": email })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(app.email.take_messages().await.is_empty());

    let bad_response = send_request_with_source(
        &bad_app,
        app.source,
        Method::POST,
        "/api/v1/auth/password/reset",
        Some(json!({ "token": "any-token", "new_password": NEW_PASSWORD })),
        Some(ALLOWED_ORIGIN),
        None,
        &[],
    )
    .await;
    assert_eq!(bad_response.status(), StatusCode::SERVICE_UNAVAILABLE);

    for uri in ["/api/v1/invitations/preview", "/api/v1/invitations/accept"] {
        let bad_response = send_request_with_source(
            &bad_app,
            app.source,
            Method::POST,
            uri,
            Some(json!({ "token": "any-token" })),
            Some(ALLOWED_ORIGIN),
            None,
            &[],
        )
        .await;
        assert_eq!(
            bad_response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "{uri} must fail closed when Redis is unavailable"
        );
        assert_eq!(
            response_error_code(bad_response).await,
            "service_unavailable"
        );
    }

    // Existing session and password remain valid.
    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
            .await
            .status(),
        StatusCode::OK
    );
    let (_, _) = login(&app, &email, PASSWORD).await;
}

#[tokio::test]
async fn malformed_auth_payloads_fail_closed_and_still_consume_rate_limits() {
    let app = TestApp::new().await;
    let malformed_requests = [
        (
            "/api/v1/auth/register",
            json!({ "email": 123, "password": false }),
        ),
        ("/api/v1/auth/verify-email", json!({ "token": 123 })),
        ("/api/v1/auth/resend-verification", json!({ "email": 123 })),
        (
            "/api/v1/auth/login",
            json!({ "email": 123, "password": false }),
        ),
        ("/api/v1/auth/password/forgot", json!({ "email": 123 })),
        (
            "/api/v1/auth/password/reset",
            json!({ "token": 123, "new_password": false }),
        ),
    ];

    let bad_app = app.app_with_unreachable_cache();
    for (uri, body) in &malformed_requests {
        let response = send_request_with_source(
            &bad_app,
            app.source,
            Method::POST,
            uri,
            Some(body.clone()),
            Some(ALLOWED_ORIGIN),
            None,
            &[],
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "malformed {uri} must fail closed when Redis is unavailable"
        );
        assert_eq!(response_error_code(response).await, "service_unavailable");
    }

    for (uri, body) in &malformed_requests {
        let response = app
            .api_json(Method::POST, uri, Some(body.clone()), None)
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_error_code(response).await, "validation_error");
    }

    // Use a fresh source so the verify-email source counter starts at zero.
    let limited_app = app.with_fresh_source();
    let malformed_verify = json!({ "token": 123 });
    for _ in 0..120 {
        let response = limited_app
            .api_json(
                Method::POST,
                "/api/v1/auth/verify-email",
                Some(malformed_verify.clone()),
                None,
            )
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let response = limited_app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(malformed_verify),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert_eq!(response_error_code(response).await, "rate_limited");
}

#[tokio::test]
async fn sensitive_endpoints_enforce_hashed_redis_rate_limit_counters() {
    let app = TestApp::new().await;
    let email = unique_email("rate-limit");
    register_and_verify(&app, &email, PASSWORD).await;
    let normalized = email.to_ascii_lowercase();
    let source = app.source.ip().to_string();

    async fn seed(cache: &omicx_runtime::cache::Cache, key: &str, limit: u64, window: u64) {
        let mut count = 0;
        for _ in 0..limit {
            count = cache
                .increment_with_expiry(key, window)
                .await
                .expect("Redis counter should increment");
            assert!(count >= 1);
        }
        assert!(count >= limit);
    }

    // Registration account limit (10/hour).
    let register_email = unique_email("rate-limit-register");
    let register_normalized = register_email.to_ascii_lowercase();
    let register_key = format!(
        "omicx:ratelimit:register:account:{}",
        sha256_base64(&register_normalized)
    );
    assert!(!register_key.contains(&register_email));
    seed(&app.cache, &register_key, 10, 3_600).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": register_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_429(&response, "3600");
    assert_eq!(response_error_code(response).await, "rate_limited");
    assert!(app.email.take_messages().await.is_empty());

    // Login account limit (20/15 minutes).
    let login_key = format!(
        "omicx:ratelimit:login:account:{}",
        sha256_base64(&normalized)
    );
    seed(&app.cache, &login_key, 20, 900).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert!(first_set_cookie(response.headers()).is_none());
    assert_eq!(response_error_code(response).await, "rate_limited");

    // Verification source limit (120/15 minutes).
    let verify_key = format!(
        "omicx:ratelimit:verify_email:source:{}",
        sha256_base64(&source)
    );
    assert!(!verify_key.contains(&source));
    seed(&app.cache, &verify_key, 120, 900).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/verify-email",
            Some(json!({ "token": "any-token" })),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert_eq!(response_error_code(response).await, "rate_limited");

    // Resend verification account limit (5/hour).
    let resend_key = format!(
        "omicx:ratelimit:resend_verification:account:{}",
        sha256_base64(&normalized)
    );
    seed(&app.cache, &resend_key, 5, 3_600).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/resend-verification",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_429(&response, "3600");
    assert_eq!(response_error_code(response).await, "rate_limited");
    assert!(app.email.take_messages().await.is_empty());

    // Password recovery account limit (5/hour).
    let forgot_key = format!(
        "omicx:ratelimit:forgot_password:account:{}",
        sha256_base64(&normalized)
    );
    seed(&app.cache, &forgot_key, 5, 3_600).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/forgot",
            Some(json!({ "email": email })),
            None,
        )
        .await;
    assert_429(&response, "3600");
    assert_eq!(response_error_code(response).await, "rate_limited");
    assert!(app.email.take_messages().await.is_empty());

    // Password reset source limit (60/15 minutes).
    let reset_key = format!(
        "omicx:ratelimit:reset_password:source:{}",
        sha256_base64(&source)
    );
    seed(&app.cache, &reset_key, 60, 900).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/password/reset",
            Some(json!({ "token": "any-token", "new_password": NEW_PASSWORD })),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert_eq!(response_error_code(response).await, "rate_limited");

    // Invitation preview source limit (120/15 minutes).
    let preview_key = format!(
        "omicx:ratelimit:invitation_preview:source:{}",
        sha256_base64(&source)
    );
    assert!(!preview_key.contains(&source));
    seed(&app.cache, &preview_key, 120, 900).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/preview",
            Some(json!({ "token": "any-token" })),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert_eq!(response_error_code(response).await, "rate_limited");

    // Invitation acceptance source limit (60/15 minutes).
    let accept_key = format!(
        "omicx:ratelimit:invitation_accept:source:{}",
        sha256_base64(&source)
    );
    seed(&app.cache, &accept_key, 60, 900).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": "any-token", "password": NEW_PASSWORD })),
            None,
        )
        .await;
    assert_429(&response, "900");
    assert_eq!(response_error_code(response).await, "rate_limited");
}

#[tokio::test]
async fn preflight_and_safe_requests_keep_origin_rules_narrow() {
    let app = TestApp::new().await;

    let response = app
        .request_with_headers(
            Method::OPTIONS,
            "/api/v1/auth/login",
            None,
            Some(ALLOWED_ORIGIN),
            None,
            &[
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", "content-type"),
            ],
        )
        .await;
    assert!(response.status().is_success() || response.status() == StatusCode::NO_CONTENT);
    assert_eq!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok()),
        Some(ALLOWED_ORIGIN)
    );
    assert!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .is_none()
    );

    let response = app
        .request(Method::GET, "/api/v1/me", None, None, None)
        .await;
    assert_error(response, StatusCode::UNAUTHORIZED, "unauthorized").await;

    let response = app
        .request(Method::POST, "/api/v1/auth/login", None, None, None)
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_error_code(response).await, "origin_rejected");

    let response = app
        .request(Method::GET, "/api/v1/me", None, None, None)
        .await;
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        response
            .headers()
            .get("x-content-type-options")
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
}
