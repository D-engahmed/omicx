use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::auth::{AuthContext, session_token_from_headers};
use crate::authorization::{Permission, load_actor_context};
use crate::crypto::{generate_opaque_token, sha256_base64};
use crate::error::ApiError;
use crate::identity;
use crate::identity::password::PasswordService;
use crate::identity::validation::{normalize_email, validate_password};
use crate::memberships::{MembershipRole, MembershipState};
use crate::outbox::{OUTBOX_KIND_ORGANIZATION_INVITATION, OutboxPayload, enqueue_email};
use crate::rate_limit::{RateLimitAction, enforce_rate_limit};
use crate::workspace::{
    AcceptInvitationRequest, AcceptInvitationResponse, CreateInvitationRequest,
    InvitationPreviewResponse, InvitationResponse, PreviewInvitationRequest, map_workspace_error,
};

const INVITATION_TTL_SECONDS: i64 = 7 * 24 * 60 * 60;

#[derive(Debug, FromRow)]
struct InvitationRow {
    id: Uuid,
    organization_id: Uuid,
    invited_email: String,
    role: String,
    status: String,
    expires_at: String,
    accepted_at: Option<String>,
    revoked_at: Option<String>,
    created_at: String,
    updated_at: String,
}

async fn fetch_invitation(
    transaction: &mut Transaction<'_, Postgres>,
    invitation_id: Uuid,
) -> Result<InvitationResponse, ApiError> {
    let row = sqlx::query_as::<_, InvitationRow>(
        "SELECT id, organization_id, invited_email, role, status,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                to_char(accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS accepted_at,
                to_char(revoked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS revoked_at,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM organization_invitations WHERE id = $1",
    )
    .bind(invitation_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Invitation not found",
        )
    })?;
    let client_business_ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT client_business_id FROM organization_invitation_client_businesses
         WHERE invitation_id = $1 ORDER BY client_business_id",
    )
    .bind(invitation_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    let team_ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT team_id FROM organization_invitation_teams
         WHERE invitation_id = $1 ORDER BY team_id",
    )
    .bind(invitation_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    let role = MembershipRole::from_db(&row.role).ok_or_else(ApiError::internal)?;
    Ok(InvitationResponse {
        id: row.id,
        organization_id: row.organization_id,
        invited_email: row.invited_email,
        role,
        status: row.status,
        expires_at: row.expires_at,
        accepted_at: row.accepted_at,
        revoked_at: row.revoked_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
        client_business_ids,
        team_ids,
    })
}

fn invitable_role(role: MembershipRole) -> Result<MembershipRole, ApiError> {
    match role {
        MembershipRole::Owner => Err(ApiError::validation(
            "Owner cannot be invited directly; promote an existing member instead",
        )),
        MembershipRole::Administrator
        | MembershipRole::Supervisor
        | MembershipRole::SupportAgent => Ok(role),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/invitations",
    tag = "workspace",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Organization invitations", body = Vec<InvitationResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_invitations(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<Vec<InvitationResponse>>, ApiError> {
    let mut transaction =
        identity::begin_user_transaction(&state.database, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewInvitations)?;

    let rows = sqlx::query_as::<_, InvitationRow>(
        "SELECT id, organization_id, invited_email, role, status,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                to_char(accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS accepted_at,
                to_char(revoked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS revoked_at,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM organization_invitations ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;

    let mut response = Vec::with_capacity(rows.len());
    for row in rows {
        let invitation = fetch_invitation(&mut transaction, row.id).await?;
        response.push(invitation);
    }
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/invitations",
    tag = "workspace",
    security(("cookieAuth" = [])),
    request_body = CreateInvitationRequest,
    responses(
        (status = 201, description = "Invitation created and queued for encrypted delivery", body = InvitationResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn create_invitation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<CreateInvitationRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<InvitationResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let role = invitable_role(request.role)?;
    let (email, normalized_email) =
        normalize_email(&request.email).map_err(ApiError::validation)?;
    let token = generate_opaque_token();
    let token_hash = sha256_base64(&token);

    let mut transaction =
        identity::begin_user_transaction(&state.database, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageInvitations)?;

    let invitation_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM create_organization_invitation($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(actor.organization_id)
    .bind(&email)
    .bind(&normalized_email)
    .bind(role.as_str())
    .bind(&token_hash)
    .bind(&request.client_business_ids)
    .bind(&request.team_ids)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;

    enqueue_email(
        &mut transaction,
        &state.outbox_cipher,
        OUTBOX_KIND_ORGANIZATION_INVITATION,
        invitation_id,
        None,
        Some(actor.organization_id),
        &OutboxPayload {
            recipient: email,
            token,
            organization_name: Some(actor.organization_name.clone()),
        },
        i32::try_from(INVITATION_TTL_SECONDS).map_err(|_| ApiError::internal())?,
    )
    .await
    .map_err(|_| ApiError::internal())?;

    let response = fetch_invitation(&mut transaction, invitation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok((StatusCode::CREATED, Json(response)))
}

#[utoipa::path(
    post,
    path = "/api/v1/invitations/{invitation_id}/resend",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("invitation_id" = Uuid, Path, description = "Invitation identifier")),
    responses(
        (status = 200, description = "Invitation token rotated and queued for encrypted delivery", body = InvitationResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Invitation can no longer be resent", body = crate::error::ErrorResponse)
    )
)]
pub async fn resend_invitation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(invitation_id): Path<Uuid>,
) -> Result<Json<InvitationResponse>, ApiError> {
    let token = generate_opaque_token();
    let token_hash = sha256_base64(&token);

    let mut transaction =
        identity::begin_user_transaction(&state.database, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageInvitations)?;

    let invited_email: String =
        sqlx::query_scalar("SELECT invited_email FROM resend_organization_invitation($1, $2, $3)")
            .bind(actor.organization_id)
            .bind(invitation_id)
            .bind(&token_hash)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_workspace_error)?;

    enqueue_email(
        &mut transaction,
        &state.outbox_cipher,
        OUTBOX_KIND_ORGANIZATION_INVITATION,
        invitation_id,
        None,
        Some(actor.organization_id),
        &OutboxPayload {
            recipient: invited_email,
            token,
            organization_name: Some(actor.organization_name.clone()),
        },
        i32::try_from(INVITATION_TTL_SECONDS).map_err(|_| ApiError::internal())?,
    )
    .await
    .map_err(|_| ApiError::internal())?;

    let response = fetch_invitation(&mut transaction, invitation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/invitations/{invitation_id}/revoke",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("invitation_id" = Uuid, Path, description = "Invitation identifier")),
    responses(
        (status = 200, description = "Invitation revoked", body = InvitationResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Already accepted invitation cannot be revoked", body = crate::error::ErrorResponse)
    )
)]
pub async fn revoke_invitation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(invitation_id): Path<Uuid>,
) -> Result<Json<InvitationResponse>, ApiError> {
    let mut transaction =
        identity::begin_user_transaction(&state.database, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageInvitations)?;

    let _: Uuid = sqlx::query_scalar("SELECT id FROM revoke_organization_invitation($1, $2)")
        .bind(actor.organization_id)
        .bind(invitation_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_workspace_error)?;

    let response = fetch_invitation(&mut transaction, invitation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/invitations/preview",
    tag = "invitations",
    request_body = PreviewInvitationRequest,
    responses(
        (status = 200, description = "Invitation preview without token echo", body = InvitationPreviewResponse),
        (status = 400, description = "Invalid or malformed invitation token", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn preview_invitation(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    payload: Result<Json<PreviewInvitationRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<InvitationPreviewResponse>, ApiError> {
    enforce_rate_limit(
        &state.cache,
        RateLimitAction::InvitationPreview,
        None,
        &connect_info.ip().to_string(),
    )
    .await?;
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    if request.token.is_empty() || request.token.len() > 256 {
        return Err(ApiError::invalid_token());
    }
    let token_hash = sha256_base64(&request.token);
    expire_invitation_if_due(&state.database, &token_hash).await?;
    let row = sqlx::query_as::<_, (String, String, String, String, String, bool)>(
        "SELECT organization_name, invited_email, role, status,
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
                (status = 'pending' AND expires_at <= NOW())
         FROM preview_invitation_by_token_hash($1)",
    )
    .bind(&token_hash)
    .fetch_optional(&state.database)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(ApiError::invalid_token)?;
    let role = MembershipRole::from_db(&row.2).ok_or_else(ApiError::internal)?;
    let status = if row.5 && row.3 == "pending" {
        "expired".to_owned()
    } else {
        row.3
    };
    Ok(Json(InvitationPreviewResponse {
        organization_name: row.0,
        invited_email: row.1,
        role,
        status,
        expires_at: row.4,
    }))
}

async fn expire_invitation_if_due(pool: &sqlx::PgPool, token_hash: &str) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT expire_organization_invitation_by_token_hash($1)")
        .bind(token_hash)
        .fetch_one(pool)
        .await
        .map_err(|_| ApiError::internal())
}

async fn hash_password_offload(
    service: &PasswordService,
    password: &str,
) -> Result<String, ApiError> {
    let service = service.clone();
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || service.hash_password(&password))
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(|_| ApiError::internal())
}

#[utoipa::path(
    post,
    path = "/api/v1/invitations/accept",
    tag = "invitations",
    request_body = AcceptInvitationRequest,
    responses(
        (status = 200, description = "Invitation accepted atomically", body = AcceptInvitationResponse),
        (status = 400, description = "Invalid, expired, or revoked invitation", body = crate::error::ErrorResponse),
        (status = 401, description = "Existing-account invitation requires authentication", body = crate::error::ErrorResponse),
        (status = 403, description = "Invitation email does not match authenticated account", body = crate::error::ErrorResponse),
        (status = 409, description = "Existing account requires login or Membership slot is occupied", body = crate::error::ErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorResponse),
        (status = 503, description = "Service temporarily unavailable", body = crate::error::ErrorResponse)
    )
)]
pub async fn accept_invitation(
    State(state): State<AppState>,
    ConnectInfo(connect_info): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Result<Json<AcceptInvitationRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<AcceptInvitationResponse>, ApiError> {
    enforce_rate_limit(
        &state.cache,
        RateLimitAction::InvitationAccept,
        None,
        &connect_info.ip().to_string(),
    )
    .await?;
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    if request.token.is_empty() || request.token.len() > 256 {
        return Err(ApiError::invalid_token());
    }
    let token_hash = sha256_base64(&request.token);
    expire_invitation_if_due(&state.database, &token_hash).await?;

    if let Some(session_token) = session_token_from_headers(&headers) {
        if session_token.len() > 256 {
            return Err(ApiError::unauthorized());
        }
        let idle_seconds = i32::try_from(state.security.session_idle_timeout_seconds)
            .map_err(|_| ApiError::internal())?;
        let Some((_, user_account_id)) = identity::validate_session(
            &state.database,
            &sha256_base64(&session_token),
            idle_seconds,
        )
        .await
        .map_err(|_| ApiError::internal())?
        else {
            return Err(ApiError::unauthorized());
        };

        let mut transaction = identity::begin_user_transaction(&state.database, user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;
        let row = sqlx::query_as::<_, (Uuid, Uuid, String, Uuid, String, String)>(
            "SELECT invitation_id, organization_id, organization_name, membership_id, role, state
             FROM accept_organization_invitation_existing($1)",
        )
        .bind(&token_hash)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_workspace_error)?;
        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;
        return accepted_response(row);
    }

    let Some(new_password) = request.new_password else {
        return Err(ApiError::validation(
            "A password is required to create an account for this invitation",
        ));
    };
    validate_password(&new_password).map_err(ApiError::validation)?;
    let password_hash = hash_password_offload(&state.password_service, &new_password).await?;
    let new_user_account_id = Uuid::new_v4();

    let mut transaction = state
        .database
        .begin()
        .await
        .map_err(|_| ApiError::internal())?;
    let row = sqlx::query_as::<_, (Uuid, Uuid, String, Uuid, String, String)>(
        "SELECT invitation_id, organization_id, organization_name, membership_id, role, state
         FROM accept_organization_invitation_new_account($1, $2, $3)",
    )
    .bind(&token_hash)
    .bind(new_user_account_id)
    .bind(&password_hash)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    accepted_response(row)
}

fn accepted_response(
    row: (Uuid, Uuid, String, Uuid, String, String),
) -> Result<Json<AcceptInvitationResponse>, ApiError> {
    let role = MembershipRole::from_db(&row.4).ok_or_else(ApiError::internal)?;
    let state = MembershipState::from_db(&row.5).ok_or_else(ApiError::internal)?;
    Ok(Json(AcceptInvitationResponse {
        status: "accepted".to_owned(),
        organization_id: row.1,
        organization_name: row.2,
        membership_id: row.3,
        role,
        state,
    }))
}
