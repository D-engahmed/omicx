use std::collections::HashMap;
use std::net::SocketAddr;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{Permission, load_actor_context};
use crate::channels::credentials::validate_access_token;
use crate::channels::validation::{
    generate_activation_code, hash_activation_code, hash_visitor_token,
    is_valid_visitor_token_shape, issue_visitor_token, normalize_origin, normalize_primary_color,
    normalize_test_phone, validate_allowed_origins, validate_display_name, validate_logo_url,
    validate_reason_code, validate_welcome_message, validate_widget_display_name,
};
use crate::channels::{
    ActivationTestResponse, ActivationTestRow, CHANNEL_SELECT_BY_ID_SQL, CHANNEL_SELECT_LIST_SQL,
    ChannelConnectionResponse, ChannelHealthResponse, ChannelReasonRequest, ChannelRow,
    ConfigureWebsiteChatRequest, ConfigureWhatsAppRequest, CreateChannelRequest,
    HOST_ORIGIN_HEADER, PublicWidgetBootstrapResponse, PublicWidgetMessage,
    PublicWidgetMessagesResponse, PublicWidgetSendMessageRequest, PublicWidgetSendMessageResponse,
    PublicWidgetSessionRequest, PublicWidgetSessionResponse, StartVerificationRequest,
    StartVerificationResponse, UpdateChannelRequest, VISITOR_TOKEN_HEADER, compute_health,
    map_channel_error,
};
use crate::crypto::{generate_opaque_token, sha256_base64};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::rate_limit::{RateLimitAction, enforce_rate_limit};
use crate::realtime::{
    WebsiteChatRealtimeTicketResponse, publish_pending_wakeups_best_effort,
    publish_visitor_wake_best_effort,
};

async fn enforce_public_rate_limit(
    state: &AppState,
    action: RateLimitAction,
    public_id: Uuid,
    account_identifier: Option<&str>,
    connect_info: &SocketAddr,
) -> Result<(), ApiError> {
    let source = connect_info.ip().to_string();
    let account = account_identifier
        .map(str::to_owned)
        .unwrap_or_else(|| public_id.to_string());
    enforce_rate_limit(&state.cache, action, Some(&account), &source).await
}

async fn utc_now(transaction: &mut Transaction<'_, Postgres>) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| ApiError::internal())
}

async fn load_origins(
    transaction: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
) -> Result<Vec<String>, ApiError> {
    sqlx::query_scalar(
        "SELECT origin FROM channel_allowed_origins
         WHERE channel_connection_id = $1
         ORDER BY origin",
    )
    .bind(channel_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())
}

async fn load_latest_activation(
    transaction: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
) -> Result<Option<ActivationTestResponse>, ApiError> {
    let row = sqlx::query_as::<_, ActivationTestRow>(
        "SELECT
            id,
            channel_type,
            test_recipient_phone,
            status,
            to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
            to_char(code_received_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS code_received_at,
            to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS completed_at,
            failure_code,
            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at
         FROM channel_activation_tests
         WHERE channel_connection_id = $1
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(channel_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    Ok(row.map(ActivationTestResponse::from))
}

async fn load_channel_row(
    transaction: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
) -> Result<Option<ChannelRow>, ApiError> {
    sqlx::query_as::<_, ChannelRow>(CHANNEL_SELECT_BY_ID_SQL)
        .bind(channel_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|_| ApiError::internal())
}

async fn load_channel_response(
    transaction: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
    manager: bool,
) -> Result<Option<ChannelConnectionResponse>, ApiError> {
    let Some(row) = load_channel_row(transaction, channel_id).await? else {
        return Ok(None);
    };
    let allowed_origins = load_origins(transaction, row.id).await?;
    let (health_state, health_issues) = compute_health(&row, &allowed_origins);
    let latest_activation_test = if manager {
        load_latest_activation(transaction, row.id).await?
    } else {
        None
    };
    Ok(Some(ChannelConnectionResponse {
        id: row.id,
        organization_id: row.organization_id,
        client_business_id: row.client_business_id,
        channel_type: row.channel_type,
        lifecycle_state: row.lifecycle_state,
        display_name: row.display_name,
        default_team_id: row.default_team_id,
        public_id: row.public_id,
        widget_display_name: row.widget_display_name,
        widget_primary_color: row.widget_primary_color,
        widget_welcome_message: row.widget_welcome_message,
        widget_logo_url: row.widget_logo_url,
        whatsapp_phone_number_id: row.whatsapp_phone_number_id,
        whatsapp_waba_id: row.whatsapp_waba_id,
        has_credentials: row.has_credentials,
        activated_at: row.activated_at,
        suspended_at: row.suspended_at,
        disconnected_at: row.disconnected_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
        allowed_origins,
        health_state,
        health_issues,
        latest_activation_test,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/channels",
    tag = "channels",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Channel Connections visible to the current membership", body = Vec<ChannelConnectionResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_channels(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<Vec<ChannelConnectionResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewChannels)?;

    let rows = sqlx::query_as::<_, ChannelRow>(CHANNEL_SELECT_LIST_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?;
    let mut responses = Vec::with_capacity(rows.len());
    for row in rows {
        responses.push(
            load_channel_response(&mut transaction, row.id, actor.is_manager())
                .await?
                .ok_or_else(ApiError::internal)?,
        );
    }
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(responses))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels",
    tag = "channels",
    security(("cookieAuth" = [])),
    request_body = CreateChannelRequest,
    responses(
        (status = 201, description = "Channel Connection created in draft state", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Client Business or Team not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn create_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<CreateChannelRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<ChannelConnectionResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let display_name =
        validate_display_name(&request.display_name).map_err(ApiError::validation)?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;

    let channel_id = sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_create($1, $2, $3, $4)")
        .bind(request.client_business_id)
        .bind(&request.channel_type)
        .bind(&display_name)
        .bind(request.default_team_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok((StatusCode::CREATED, Json(response)))
}

#[utoipa::path(
    get,
    path = "/api/v1/channels/{channel_id}",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    responses(
        (status = 200, description = "Channel Connection details without credentials", body = ChannelConnectionResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewChannels)?;
    let response = load_channel_response(&mut transaction, channel_id, actor.is_manager())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Channel not found"))?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    patch,
    path = "/api/v1/channels/{channel_id}",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = UpdateChannelRequest,
    responses(
        (status = 200, description = "Channel Connection updated", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn update_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<UpdateChannelRequest>, JsonRejection>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let display_name =
        validate_display_name(&request.display_name).map_err(ApiError::validation)?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;

    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_update($1, $2, $3)")
        .bind(channel_id)
        .bind(&display_name)
        .bind(request.default_team_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    put,
    path = "/api/v1/channels/{channel_id}/website-chat",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = ConfigureWebsiteChatRequest,
    responses(
        (status = 200, description = "Website Chat configuration updated", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn configure_website_chat(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<ConfigureWebsiteChatRequest>, JsonRejection>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let display_name =
        validate_widget_display_name(&request.widget_display_name).map_err(ApiError::validation)?;
    let primary_color =
        normalize_primary_color(&request.primary_color).map_err(ApiError::validation)?;
    let welcome_message =
        validate_welcome_message(&request.welcome_message).map_err(ApiError::validation)?;
    let logo_url = validate_logo_url(request.logo_url.as_deref()).map_err(ApiError::validation)?;
    let allowed_origins =
        validate_allowed_origins(&request.allowed_origins).map_err(ApiError::validation)?;

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;

    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM channel_configure_website_chat($1, $2, $3, $4, $5)",
    )
    .bind(channel_id)
    .bind(&display_name)
    .bind(&primary_color)
    .bind(&welcome_message)
    .bind(&logo_url)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_channel_error)?;
    sqlx::query_scalar::<_, i32>("SELECT channel_set_allowed_origins($1, $2)")
        .bind(channel_id)
        .bind(&allowed_origins)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;

    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    put,
    path = "/api/v1/channels/{channel_id}/whatsapp",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = ConfigureWhatsAppRequest,
    responses(
        (status = 200, description = "WhatsApp credentials stored encrypted and never returned", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn configure_whatsapp(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<ConfigureWhatsAppRequest>, JsonRejection>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let phone_number_id = request.phone_number_id.trim();
    if phone_number_id.len() < 5
        || phone_number_id.len() > 32
        || !phone_number_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(ApiError::validation(
            "WhatsApp phone number ID must be a 5-32 digit numeric identifier",
        ));
    }
    let waba_id = request.waba_id.trim();
    if waba_id.len() < 5 || waba_id.len() > 32 || !waba_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(ApiError::validation(
            "WhatsApp Business Account ID must be a 5-32 digit numeric identifier",
        ));
    }
    let credentials = validate_access_token(&request.access_token).map_err(ApiError::validation)?;
    let (ciphertext, nonce) = state
        .channel_credential_cipher
        .encrypt(channel_id, &credentials)
        .map_err(|_| ApiError::internal())?;

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;

    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM channel_configure_whatsapp($1, $2, $3, $4, $5, $6)",
    )
    .bind(channel_id)
    .bind(phone_number_id)
    .bind(waba_id)
    .bind(&ciphertext)
    .bind(&nonce)
    .bind(state.channel_credential_cipher.key_id())
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_channel_error)?;

    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels/{channel_id}/verification",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = StartVerificationRequest,
    responses(
        (status = 200, description = "Activation test started; WhatsApp activation code is returned once", body = StartVerificationResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn start_verification(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<StartVerificationRequest>, JsonRejection>,
) -> Result<Json<StartVerificationResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;

    let channel_type = sqlx::query_scalar::<_, String>(
        "SELECT channel_type FROM channel_connections WHERE id = $1",
    )
    .bind(channel_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Channel not found"))?;

    let (test_phone, code_hash, activation_code) = if channel_type == "whatsapp" {
        let raw_phone = request
            .test_recipient_phone
            .as_deref()
            .ok_or_else(|| ApiError::validation("A test-recipient WhatsApp number is required"))?;
        let phone = normalize_test_phone(raw_phone).map_err(ApiError::validation)?;
        let code = generate_activation_code();
        let hash = hash_activation_code(&code);
        (Some(phone), Some(hash), Some(code))
    } else {
        (None, None, None)
    };

    let row = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT activation_test_id, to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM channel_start_verification($1, $2, $3)",
    )
    .bind(channel_id)
    .bind(test_phone.as_deref())
    .bind(code_hash.as_deref())
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_channel_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(StartVerificationResponse {
        activation_test_id: row.0,
        channel_type,
        expires_at: row.1,
        test_recipient_phone: test_phone,
        activation_code,
        lifecycle_state: "pending_verification".to_owned(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels/{channel_id}/activate",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Website Chat Channel Connection identifier")),
    responses(
        (status = 200, description = "Website Chat activated after successful test", body = ChannelConnectionResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Verification required", body = crate::error::ErrorResponse)
    )
)]
pub async fn activate_website_chat(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_activate_website_chat($1)")
        .bind(channel_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels/{channel_id}/suspend",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = ChannelReasonRequest,
    responses(
        (status = 200, description = "Channel Connection suspended", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn suspend_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<ChannelReasonRequest>, JsonRejection>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let reason = validate_reason_code(&request.reason_code).map_err(ApiError::validation)?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_suspend($1, $2)")
        .bind(channel_id)
        .bind(&reason)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels/{channel_id}/resume",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    responses(
        (status = 200, description = "Channel Connection resumed after health revalidation", body = ChannelConnectionResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn resume_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_resume($1)")
        .bind(channel_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/channels/{channel_id}/disconnect",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    request_body = ChannelReasonRequest,
    responses(
        (status = 200, description = "Channel Connection disconnected; credentials and configuration removed", body = ChannelConnectionResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn disconnect_channel(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
    payload: Result<Json<ChannelReasonRequest>, JsonRejection>,
) -> Result<Json<ChannelConnectionResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let reason = validate_reason_code(&request.reason_code).map_err(ApiError::validation)?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageChannels)?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channel_disconnect($1, $2)")
        .bind(channel_id)
        .bind(&reason)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let response = load_channel_response(&mut transaction, channel_id, true)
        .await?
        .ok_or_else(ApiError::internal)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/api/v1/channels/{channel_id}/health",
    tag = "channels",
    security(("cookieAuth" = [])),
    params(("channel_id" = Uuid, Path, description = "Channel Connection identifier")),
    responses(
        (status = 200, description = "Local configuration, credential, and activation health summary", body = ChannelHealthResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn channel_health(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(channel_id): Path<Uuid>,
) -> Result<Json<ChannelHealthResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewChannels)?;
    let response = load_channel_response(&mut transaction, channel_id, actor.is_manager())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Channel not found"))?;
    let checked_at = utc_now(&mut transaction).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(ChannelHealthResponse {
        channel_id: response.id,
        channel_type: response.channel_type,
        lifecycle_state: response.lifecycle_state,
        health_state: response.health_state,
        checked_at,
        issues: response.health_issues,
        has_credentials: response.has_credentials,
    }))
}

// ---------------------------------------------------------------------------
// Public Website Chat API
// ---------------------------------------------------------------------------

#[derive(Debug, FromRow)]
struct PublicConnectionRow {
    lifecycle_state: String,
    widget_display_name: Option<String>,
    widget_primary_color: Option<String>,
    widget_welcome_message: Option<String>,
    widget_logo_url: Option<String>,
    allowed_origins: Vec<String>,
    default_team_state: String,
    client_business_state: String,
}

fn host_origin_header(headers: &HeaderMap) -> Result<String, ApiError> {
    let raw = headers
        .get(HOST_ORIGIN_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::FORBIDDEN,
                "origin_rejected",
                "The Website Chat host origin is required",
            )
        })?;
    normalize_origin(raw)
        .map_err(|message| ApiError::new(StatusCode::FORBIDDEN, "origin_rejected", message))
}

fn visitor_token_header(headers: &HeaderMap) -> Result<String, ApiError> {
    let token = headers
        .get(VISITOR_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| is_valid_visitor_token_shape(value))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::UNAUTHORIZED,
                "visitor_session_invalid",
                "The visitor session is invalid or expired",
            )
        })?;
    Ok(token.to_owned())
}

async fn load_public_connection(
    state: &AppState,
    public_id: Uuid,
) -> Result<PublicConnectionRow, ApiError> {
    sqlx::query_as::<_, PublicConnectionRow>(
        "SELECT lifecycle_state,
                widget_display_name, widget_primary_color, widget_welcome_message, widget_logo_url,
                allowed_origins, default_team_state, client_business_state
         FROM website_chat_connection($1)",
    )
    .bind(public_id)
    .fetch_optional(&state.database)
    .await
    .map_err(map_channel_error)?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Website Chat connection not found",
        )
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/public/website-chat/{public_id}/bootstrap",
    tag = "public-website-chat",
    params(
        ("public_id" = Uuid, Path, description = "Public Website Chat connection identifier"),
        ("X-OMICX-Host-Origin" = String, Header, description = "Top-level host page origin")
    ),
    responses(
        (status = 200, description = "Public widget configuration or unavailable state", body = PublicWidgetBootstrapResponse),
        (status = 403, description = "Host origin rejected", body = crate::error::ErrorResponse),
        (status = 404, description = "Connection not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn public_widget_bootstrap(
    State(state): State<AppState>,
    Path(public_id): Path<Uuid>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<PublicWidgetBootstrapResponse>, ApiError> {
    enforce_public_rate_limit(
        &state,
        RateLimitAction::WebsiteChatBootstrap,
        public_id,
        None,
        &connect_info,
    )
    .await?;
    let host_origin = host_origin_header(&headers)?;
    let connection = load_public_connection(&state, public_id).await?;

    if connection.lifecycle_state == "disconnected" || connection.lifecycle_state == "draft" {
        return Ok(Json(PublicWidgetBootstrapResponse {
            public_id,
            status: "unavailable".to_owned(),
            lifecycle_state: connection.lifecycle_state.clone(),
            reason: Some(format!("channel_{}", connection.lifecycle_state)),
            display_name: None,
            primary_color: None,
            welcome_message: None,
            logo_url: None,
            allowed_origins: Vec::new(),
        }));
    }

    if !connection.allowed_origins.contains(&host_origin) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "origin_rejected",
            "The Website Chat host origin is not allowed for this connection",
        ));
    }

    if connection.lifecycle_state == "suspended" {
        return Ok(Json(PublicWidgetBootstrapResponse {
            public_id,
            status: "unavailable".to_owned(),
            lifecycle_state: "suspended".to_owned(),
            reason: Some("channel_suspended".to_owned()),
            display_name: None,
            primary_color: None,
            welcome_message: None,
            logo_url: None,
            allowed_origins: Vec::new(),
        }));
    }

    if connection.client_business_state != "active" || connection.default_team_state != "active" {
        return Ok(Json(PublicWidgetBootstrapResponse {
            public_id,
            status: "unavailable".to_owned(),
            lifecycle_state: connection.lifecycle_state.clone(),
            reason: Some(if connection.client_business_state != "active" {
                "client_business_inactive".to_owned()
            } else {
                "default_team_inactive".to_owned()
            }),
            display_name: None,
            primary_color: None,
            welcome_message: None,
            logo_url: None,
            allowed_origins: Vec::new(),
        }));
    }

    let status = if connection.lifecycle_state == "pending_verification" {
        "test"
    } else {
        "active"
    };
    Ok(Json(PublicWidgetBootstrapResponse {
        public_id,
        status: status.to_owned(),
        lifecycle_state: connection.lifecycle_state,
        reason: None,
        display_name: connection.widget_display_name,
        primary_color: connection.widget_primary_color,
        welcome_message: connection.widget_welcome_message,
        logo_url: connection.widget_logo_url,
        allowed_origins: connection.allowed_origins,
    }))
}

#[derive(Debug, FromRow)]
struct PublicSessionRow {
    created: bool,
    is_test: bool,
    expires_at: String,
    conversation_id: Option<Uuid>,
    conversation_status: Option<String>,
    is_activation_test: Option<bool>,
}

#[utoipa::path(
    post,
    path = "/api/v1/public/website-chat/{public_id}/session",
    tag = "public-website-chat",
    params(
        ("public_id" = Uuid, Path, description = "Public Website Chat connection identifier"),
        ("X-OMICX-Host-Origin" = String, Header, description = "Top-level host page origin")
    ),
    request_body = PublicWidgetSessionRequest,
    responses(
        (status = 200, description = "Visitor session opened; a new Visitor Token is returned only when a Visitor was created", body = PublicWidgetSessionResponse),
        (status = 403, description = "Host origin rejected", body = crate::error::ErrorResponse),
        (status = 404, description = "Connection not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Website Chat unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn public_widget_session(
    State(state): State<AppState>,
    Path(public_id): Path<Uuid>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Result<Json<PublicWidgetSessionRequest>, JsonRejection>,
) -> Result<Json<PublicWidgetSessionResponse>, ApiError> {
    enforce_public_rate_limit(
        &state,
        RateLimitAction::WebsiteChatSession,
        public_id,
        None,
        &connect_info,
    )
    .await?;
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let host_origin = host_origin_header(&headers)?;
    let old_hash = request
        .visitor_token
        .as_deref()
        .map(str::trim)
        .filter(|token| is_valid_visitor_token_shape(token))
        .map(hash_visitor_token);
    let (new_token, new_hash) = issue_visitor_token();

    let row = sqlx::query_as::<_, PublicSessionRow>(
        "SELECT created, is_test,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                conversation_id, conversation_status, is_activation_test
         FROM website_chat_open_visitor($1, $2, $3, $4)",
    )
    .bind(public_id)
    .bind(&host_origin)
    .bind(old_hash.as_deref())
    .bind(&new_hash)
    .fetch_one(&state.database)
    .await
    .map_err(map_channel_error)?;

    let token = if row.created { Some(new_token) } else { None };
    Ok(Json(PublicWidgetSessionResponse {
        visitor_token: token,
        created: row.created,
        is_test: row.is_test,
        expires_at: row.expires_at,
        conversation_id: row.conversation_id,
        conversation_status: row.conversation_status,
        is_activation_test: row.is_activation_test.unwrap_or(false),
    }))
}

#[derive(Debug, FromRow)]
struct PublicMessageRow {
    conversation_id: Uuid,
    conversation_status: String,
    is_activation_test: bool,
    message_id: Uuid,
    direction: String,
    author_type: String,
    body: String,
    delivery_status: Option<String>,
    created_at: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/public/website-chat/{public_id}/messages",
    tag = "public-website-chat",
    params(
        ("public_id" = Uuid, Path, description = "Public Website Chat connection identifier"),
        ("X-OMICX-Host-Origin" = String, Header, description = "Top-level host page origin"),
        ("X-OMICX-Visitor-Token" = String, Header, description = "Opaque Visitor Token"),
        ("after_message_id" = Option<Uuid>, Query, description = "Return messages after this message cursor")
    ),
    responses(
        (status = 200, description = "Conversation messages; polling does not refresh Visitor expiration", body = PublicWidgetMessagesResponse),
        (status = 401, description = "Invalid or expired Visitor Token", body = crate::error::ErrorResponse),
        (status = 403, description = "Host origin rejected", body = crate::error::ErrorResponse),
        (status = 409, description = "Website Chat unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn public_widget_messages(
    State(state): State<AppState>,
    Path(public_id): Path<Uuid>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Json<PublicWidgetMessagesResponse>, ApiError> {
    enforce_public_rate_limit(
        &state,
        RateLimitAction::WebsiteChatPoll,
        public_id,
        None,
        &connect_info,
    )
    .await?;
    let host_origin = host_origin_header(&headers)?;
    let token = visitor_token_header(&headers)?;
    let token_hash = hash_visitor_token(&token);
    let after = query
        .get("after_message_id")
        .map(|value| Uuid::parse_str(value))
        .transpose()
        .map_err(|_| ApiError::validation("after_message_id must be a UUID"))?;

    let rows = sqlx::query_as::<_, PublicMessageRow>(
        "SELECT conversation_id, conversation_status, is_activation_test, message_id,
                direction, author_type, body, delivery_status, created_at
         FROM (
             SELECT conversation_id, conversation_status, is_activation_test, message_id,
                    direction, author_type, body, delivery_status,
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                    created_at AS raw_created_at
             FROM website_chat_visitor_messages($1, $2, $3, $4, 200)
         ) ordered
         ORDER BY raw_created_at, message_id",
    )
    .bind(public_id)
    .bind(&host_origin)
    .bind(&token_hash)
    .bind(after)
    .fetch_all(&state.database)
    .await
    .map_err(map_channel_error)?;

    if rows.is_empty() {
        return Ok(Json(PublicWidgetMessagesResponse {
            conversation_id: None,
            conversation_status: None,
            is_activation_test: false,
            messages: Vec::new(),
        }));
    }
    let conversation_id = rows[0].conversation_id;
    let conversation_status = rows[0].conversation_status.clone();
    let is_activation_test = rows[0].is_activation_test;
    let messages = rows
        .into_iter()
        .map(|row| PublicWidgetMessage {
            id: row.message_id,
            direction: row.direction,
            author_type: row.author_type,
            body: row.body,
            delivery_status: row.delivery_status,
            created_at: row.created_at,
        })
        .collect();
    Ok(Json(PublicWidgetMessagesResponse {
        conversation_id: Some(conversation_id),
        conversation_status: Some(conversation_status),
        is_activation_test,
        messages,
    }))
}

#[derive(Debug, FromRow)]
struct PublicSendRow {
    conversation_id: Uuid,
    message_id: Uuid,
    created_at: String,
    conversation_status: String,
    is_activation_test: bool,
}

#[utoipa::path(
    post,
    path = "/api/v1/public/website-chat/{public_id}/realtime-ticket",
    tag = "public-website-chat",
    params(
        ("public_id" = Uuid, Path, description = "Public Website Chat connection identifier"),
        ("X-OMICX-Host-Origin" = String, Header, description = "Top-level host page origin"),
        ("X-OMICX-Visitor-Token" = String, Header, description = "Opaque Visitor Token")
    ),
    responses(
        (status = 200, description = "Short-lived single-use Visitor WebSocket ticket", body = WebsiteChatRealtimeTicketResponse),
        (status = 401, description = "Invalid or expired Visitor Token", body = crate::error::ErrorResponse),
        (status = 403, description = "Host origin rejected", body = crate::error::ErrorResponse),
        (status = 409, description = "Website Chat unavailable", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn public_widget_realtime_ticket(
    State(state): State<AppState>,
    Path(public_id): Path<Uuid>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<WebsiteChatRealtimeTicketResponse>, ApiError> {
    let token_hash_for_limit = headers
        .get(VISITOR_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| is_valid_visitor_token_shape(value))
        .map(hash_visitor_token);
    enforce_public_rate_limit(
        &state,
        RateLimitAction::WebsiteChatRealtimeTicket,
        public_id,
        token_hash_for_limit.as_deref(),
        &connect_info,
    )
    .await?;
    let host_origin = host_origin_header(&headers)?;
    let token = visitor_token_header(&headers)?;
    let token_hash = hash_visitor_token(&token);
    let ticket = generate_opaque_token();
    let ticket_hash = sha256_base64(&ticket);

    let (_ticket_id, expires_at): (Uuid, String) = sqlx::query_as(
        "SELECT ticket_id,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM website_chat_issue_realtime_ticket($1, $2, $3, $4)",
    )
    .bind(public_id)
    .bind(&host_origin)
    .bind(&token_hash)
    .bind(&ticket_hash)
    .fetch_one(&state.database)
    .await
    .map_err(map_channel_error)?;

    Ok(Json(WebsiteChatRealtimeTicketResponse {
        ticket,
        expires_at,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/public/website-chat/{public_id}/messages",
    tag = "public-website-chat",
    params(
        ("public_id" = Uuid, Path, description = "Public Website Chat connection identifier"),
        ("X-OMICX-Host-Origin" = String, Header, description = "Top-level host page origin"),
        ("X-OMICX-Visitor-Token" = String, Header, description = "Opaque Visitor Token")
    ),
    request_body = PublicWidgetSendMessageRequest,
    responses(
        (status = 201, description = "Visitor message persisted and conversation created or appended", body = PublicWidgetSendMessageResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Invalid or expired Visitor Token", body = crate::error::ErrorResponse),
        (status = 403, description = "Host origin rejected", body = crate::error::ErrorResponse),
        (status = 409, description = "Website Chat unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn public_widget_send_message(
    State(state): State<AppState>,
    Path(public_id): Path<Uuid>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Result<Json<PublicWidgetSendMessageRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<PublicWidgetSendMessageResponse>), ApiError> {
    let token_hash_for_limit = headers
        .get(VISITOR_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| is_valid_visitor_token_shape(value))
        .map(hash_visitor_token);
    enforce_public_rate_limit(
        &state,
        RateLimitAction::WebsiteChatMessage,
        public_id,
        token_hash_for_limit.as_deref(),
        &connect_info,
    )
    .await?;
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let host_origin = host_origin_header(&headers)?;
    let token = visitor_token_header(&headers)?;
    let token_hash = hash_visitor_token(&token);
    let body = request.body.trim();

    let row = sqlx::query_as::<_, PublicSendRow>(
        "SELECT conversation_id, message_id,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                conversation_status, is_activation_test
         FROM website_chat_visitor_send_message($1, $2, $3, $4)",
    )
    .bind(public_id)
    .bind(&host_origin)
    .bind(&token_hash)
    .bind(body)
    .fetch_one(&state.database)
    .await
    .map_err(map_channel_error)?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    publish_visitor_wake_best_effort(&state.cache, row.conversation_id, row.message_id).await;

    Ok((
        StatusCode::CREATED,
        Json(PublicWidgetSendMessageResponse {
            conversation_id: row.conversation_id,
            message: PublicWidgetMessage {
                id: row.message_id,
                direction: "inbound".to_owned(),
                author_type: "visitor".to_owned(),
                body: body.to_owned(),
                delivery_status: None,
                created_at: row.created_at,
            },
            conversation_status: row.conversation_status,
            is_activation_test: row.is_activation_test,
        }),
    ))
}
