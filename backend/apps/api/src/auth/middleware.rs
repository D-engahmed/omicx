use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;

use crate::AppState;
use crate::auth::{AuthContext, session_token_from_headers};
use crate::crypto::sha256_base64;
use crate::error::ApiError;
use crate::identity;

pub async fn origin_validation(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let method = request.method();
    let path = request.uri().path();
    let has_route_specific_protection =
        path.starts_with("/api/v1/webhooks/") || path.starts_with("/api/v1/public/website-chat/");
    if path.starts_with("/api/v1/")
        && !has_route_specific_protection
        && matches!(
            *method,
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        )
    {
        let origin = request
            .headers()
            .get(axum::http::header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .map(str::trim);

        let Some(origin) = origin else {
            return Err(ApiError::origin_rejected());
        };
        if !state.security.is_allowed_origin(origin) {
            return Err(ApiError::origin_rejected());
        }
    }

    Ok(next.run(request).await)
}

pub async fn require_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = session_token_from_headers(request.headers()).ok_or_else(ApiError::unauthorized)?;
    if token.len() > 256 {
        return Err(ApiError::unauthorized());
    }

    let token_hash = sha256_base64(&token);
    let idle_seconds = i32::try_from(state.security.session_idle_timeout_seconds)
        .map_err(|_| ApiError::internal())?;

    let Some((session_id, user_account_id)) =
        identity::validate_session(&state.database, &token_hash, idle_seconds)
            .await
            .map_err(|_| ApiError::internal())?
    else {
        return Err(ApiError::unauthorized());
    };

    request.extensions_mut().insert(AuthContext {
        user_account_id,
        session_id,
        token_hash,
    });

    Ok(next.run(request).await)
}
