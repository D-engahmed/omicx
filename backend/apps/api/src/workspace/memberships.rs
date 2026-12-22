use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{ActorContext, Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::memberships::{MembershipRole, MembershipState};
use crate::workspace::{
    MembershipResponse, PatchMembershipRequest, UpdateMembershipRoleRequest,
    UpdateMembershipStateRequest, map_workspace_error,
};

#[derive(Debug, FromRow)]
struct MembershipRow {
    id: Uuid,
    organization_id: Uuid,
    user_account_id: Uuid,
    email: String,
    role: String,
    state: String,
    updated_at: String,
}

impl TryFrom<MembershipRow> for MembershipResponse {
    type Error = ApiError;

    fn try_from(row: MembershipRow) -> Result<Self, Self::Error> {
        let role = MembershipRole::from_db(&row.role).ok_or_else(ApiError::internal)?;
        let state = MembershipState::from_db(&row.state).ok_or_else(ApiError::internal)?;
        Ok(Self {
            id: row.id,
            organization_id: row.organization_id,
            user_account_id: row.user_account_id,
            email: row.email,
            role,
            state,
            updated_at: row.updated_at,
        })
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/memberships",
    tag = "workspace",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Organization Memberships", body = Vec<MembershipResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_memberships(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<Vec<MembershipResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewMemberships)?;

    let rows = sqlx::query_as::<_, MembershipRow>(
        "SELECT membership.id, membership.organization_id,
                membership.user_account_id, account.email, membership.role, membership.state,
                to_char(membership.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM organization_memberships membership
         JOIN user_accounts account ON account.id = membership.user_account_id
         ORDER BY membership.created_at, membership.id",
    )
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    let mut response = Vec::with_capacity(rows.len());
    for row in rows {
        response.push(MembershipResponse::try_from(row)?);
    }
    Ok(Json(response))
}

#[utoipa::path(
    get,
    path = "/api/v1/memberships/{membership_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("membership_id" = Uuid, Path, description = "Organization Membership identifier")),
    responses(
        (status = 200, description = "Organization Membership details", body = MembershipResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_membership(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(membership_id): Path<Uuid>,
) -> Result<Json<MembershipResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewMemberships)?;

    let row = sqlx::query_as::<_, MembershipRow>(
        "SELECT membership.id, membership.organization_id,
                membership.user_account_id, account.email, membership.role, membership.state,
                to_char(membership.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM organization_memberships membership
         JOIN user_accounts account ON account.id = membership.user_account_id
         WHERE membership.id = $1",
    )
    .bind(membership_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| {
        ApiError::new(StatusCode::NOT_FOUND, "not_found", "Membership not found")
    })?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(MembershipResponse::try_from(row)?))
}

async fn serialize_owner_changes(
    transaction: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('organization_owner:' || $1::text, 0))",
    )
    .bind(organization_id)
    .execute(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    Ok(())
}

async fn apply_role(
    transaction: &mut Transaction<'_, Postgres>,
    actor: &ActorContext,
    membership_id: Uuid,
    role: MembershipRole,
) -> Result<MembershipResponse, ApiError> {
    actor.authorize(Permission::ManageMembershipRole)?;
    serialize_owner_changes(transaction, actor.organization_id).await?;
    let row = sqlx::query_as::<_, MembershipRow>(
        "SELECT membership_id AS id, organization_id, user_account_id, email, role, state,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM update_organization_membership_role($1, $2, $3)",
    )
    .bind(actor.organization_id)
    .bind(membership_id)
    .bind(role.as_str())
    .fetch_one(&mut **transaction)
    .await
    .map_err(map_workspace_error)?;
    MembershipResponse::try_from(row)
}

async fn apply_state(
    transaction: &mut Transaction<'_, Postgres>,
    actor: &ActorContext,
    membership_id: Uuid,
    state: MembershipState,
) -> Result<MembershipResponse, ApiError> {
    actor.authorize(Permission::ManageMembershipState)?;
    serialize_owner_changes(transaction, actor.organization_id).await?;
    let row = sqlx::query_as::<_, MembershipRow>(
        "SELECT membership_id AS id, organization_id, user_account_id, email, role, state,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM update_organization_membership_state($1, $2, $3)",
    )
    .bind(actor.organization_id)
    .bind(membership_id)
    .bind(state.as_str())
    .fetch_one(&mut **transaction)
    .await
    .map_err(map_workspace_error)?;
    MembershipResponse::try_from(row)
}

#[utoipa::path(
    patch,
    path = "/api/v1/memberships/{membership_id}/role",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("membership_id" = Uuid, Path, description = "Organization Membership identifier")),
    request_body = UpdateMembershipRoleRequest,
    responses(
        (status = 200, description = "Membership role changed", body = MembershipResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict (last Owner or scope conflict)", body = crate::error::ErrorResponse)
    )
)]
pub async fn update_membership_role(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(membership_id): Path<Uuid>,
    payload: Result<Json<UpdateMembershipRoleRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MembershipResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    let response = apply_role(&mut transaction, &actor, membership_id, request.role).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    patch,
    path = "/api/v1/memberships/{membership_id}/state",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("membership_id" = Uuid, Path, description = "Organization Membership identifier")),
    request_body = UpdateMembershipStateRequest,
    responses(
        (status = 200, description = "Membership state changed; sessions revoked on suspension or removal", body = MembershipResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict (last Owner or terminal removal)", body = crate::error::ErrorResponse)
    )
)]
pub async fn update_membership_state(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(membership_id): Path<Uuid>,
    payload: Result<Json<UpdateMembershipStateRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MembershipResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    let response = apply_state(&mut transaction, &actor, membership_id, request.state).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}

#[utoipa::path(
    patch,
    path = "/api/v1/memberships/{membership_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("membership_id" = Uuid, Path, description = "Organization Membership identifier")),
    request_body = PatchMembershipRequest,
    responses(
        (status = 200, description = "Membership role or state changed", body = MembershipResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn patch_membership(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(membership_id): Path<Uuid>,
    payload: Result<Json<PatchMembershipRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MembershipResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let (role, state_change) = match (request.role, request.state) {
        (Some(role), None) => (Some(role), None),
        (None, Some(state)) => (None, Some(state)),
        _ => {
            return Err(ApiError::validation("Provide exactly one of role or state"));
        }
    };
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    let response = if let Some(role) = role {
        apply_role(&mut transaction, &actor, membership_id, role).await?
    } else if let Some(state) = state_change {
        apply_state(&mut transaction, &actor, membership_id, state).await?
    } else {
        return Err(ApiError::validation("Provide exactly one of role or state"));
    };
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(response))
}
