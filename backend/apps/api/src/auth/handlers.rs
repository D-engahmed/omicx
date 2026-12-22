use std::net::SocketAddr;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Extension, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::auth::{
    AcceptedResponse, AuthContext, AuthService, ForgotPasswordRequest, LoginRequest, MeResponse,
    RegisterRequest, ResendVerificationRequest, ResetPasswordRequest, StatusResponse,
    VerifyEmailRequest, build_clear_session_cookie, build_session_cookie,
    session_token_from_headers,
};
use crate::error::ApiError;
use crate::rate_limit::{RateLimitAction, enforce_rate_limit};

fn auth_service(state: &AppState) -> AuthService {
    AuthService::new(
        state.database.clone(),
        state.cache.clone(),
        state.password_service.clone(),
        state.outbox_cipher.clone(),
        state.security.clone(),
    )
}

fn source_identifier(connect_info: &SocketAddr) -> String {
    connect_info.ip().to_string()
}

/// Malformed request bodies are rejected before payload validation, but the
/// source still consumes the action's Redis rate-limit budget. This prevents
/// schema errors from becoming a rate-limit bypass or Redis-outage bypass.
async fn invalid_payload_error(
    state: &AppState,
    action: RateLimitAction,
    connect_info: &SocketAddr,
) -> ApiError {
    match enforce_rate_limit(&state.cache, action, None, &source_identifier(connect_info)).await {
        Ok(()) => ApiError::validation("Request body is invalid"),
        Err(error) => error,
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = 202, description = "Generic registration response; does not disclose account existence", body = AcceptedResponse),
        (status = 400, description = "Invalid email, password, or request", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<RegisterRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<AcceptedResponse>), ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(
                invalid_payload_error(&state, RateLimitAction::Register, &connect_info).await,
            );
        }
    };
    let response = auth_service(&state)
        .register(
            &request.email,
            &request.password,
            &source_identifier(&connect_info),
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(response)))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/verify-email",
    tag = "auth",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "Email address verified", body = StatusResponse),
        (status = 400, description = "Invalid, expired, or already consumed token", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<VerifyEmailRequest>, JsonRejection>,
) -> Result<Json<StatusResponse>, ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(
                invalid_payload_error(&state, RateLimitAction::VerifyEmail, &connect_info).await,
            );
        }
    };
    let response = auth_service(&state)
        .verify_email(&request.token, &source_identifier(&connect_info))
        .await?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/resend-verification",
    tag = "auth",
    request_body = ResendVerificationRequest,
    responses(
        (status = 202, description = "Generic resend response; prior active verification tokens are invalidated", body = AcceptedResponse),
        (status = 400, description = "Invalid email or request", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<ResendVerificationRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<AcceptedResponse>), ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(invalid_payload_error(
                &state,
                RateLimitAction::ResendVerification,
                &connect_info,
            )
            .await);
        }
    };
    let response = auth_service(&state)
        .resend_verification(&request.email, &source_identifier(&connect_info))
        .await?;
    Ok((StatusCode::ACCEPTED, Json(response)))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated; opaque session cookie is set", body = StatusResponse),
        (status = 400, description = "Invalid request", body = crate::error::ErrorResponse),
        (status = 401, description = "Invalid credentials or account cannot authenticate", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<LoginRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(invalid_payload_error(&state, RateLimitAction::Login, &connect_info).await);
        }
    };
    let outcome = auth_service(&state)
        .login(
            &request.email,
            &request.password,
            &source_identifier(&connect_info),
        )
        .await?;
    let cookie = build_session_cookie(
        &outcome.session_token,
        state.security.session_absolute_timeout_seconds,
    );
    let cookie_header = HeaderValue::from_str(&cookie).map_err(|_| ApiError::internal())?;
    let mut response = Json(outcome.response).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie_header);
    Ok(response)
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "auth",
    responses(
        (status = 200, description = "Current session revoked and cookie cleared; safe to repeat", body = StatusResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse)
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let token = session_token_from_headers(&headers);
    let response = auth_service(&state).logout(token.as_deref()).await?;
    let cookie = build_clear_session_cookie();
    let cookie_header = HeaderValue::from_str(&cookie).map_err(|_| ApiError::internal())?;
    let mut http_response = Json(response).into_response();
    http_response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie_header);
    Ok(http_response)
}

#[utoipa::path(
    get,
    path = "/api/v1/me",
    tag = "auth",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Authenticated account and occupying Membership summary", body = MeResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse)
    )
)]
pub async fn me(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<MeResponse>, ApiError> {
    let response = auth_service(&state).current_account(&context).await?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/password/forgot",
    tag = "auth",
    request_body = ForgotPasswordRequest,
    responses(
        (status = 202, description = "Generic recovery response; does not disclose account existence", body = AcceptedResponse),
        (status = 400, description = "Invalid request", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn forgot_password(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<ForgotPasswordRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<AcceptedResponse>), ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(invalid_payload_error(
                &state,
                RateLimitAction::ForgotPassword,
                &connect_info,
            )
            .await);
        }
    };
    let response = auth_service(&state)
        .forgot_password(&request.email, &source_identifier(&connect_info))
        .await?;
    Ok((StatusCode::ACCEPTED, Json(response)))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/password/reset",
    tag = "auth",
    request_body = ResetPasswordRequest,
    responses(
        (status = 200, description = "Password replaced and all existing sessions revoked", body = StatusResponse),
        (status = 400, description = "Invalid token, invalid password, or request", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin check failed", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn reset_password(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<ResetPasswordRequest>, JsonRejection>,
) -> Result<Json<StatusResponse>, ApiError> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(invalid_payload_error(
                &state,
                RateLimitAction::ResetPassword,
                &connect_info,
            )
            .await);
        }
    };
    let response = auth_service(&state)
        .reset_password(
            &request.token,
            &request.new_password,
            &source_identifier(&connect_info),
        )
        .await?;
    Ok(Json(response))
}
