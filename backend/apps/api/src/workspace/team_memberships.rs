use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::workspace::{AssignTeamMembershipRequest, TeamMembershipResponse, map_workspace_error};

#[derive(Debug, FromRow)]
struct TeamMembershipRow {
    id: Uuid,
    organization_id: Uuid,
    team_id: Uuid,
    membership_id: Uuid,
    state: String,
    created_at: String,
    updated_at: String,
    ended_at: Option<String>,
    end_reason: Option<String>,
}

impl From<TeamMembershipRow> for TeamMembershipResponse {
    fn from(row: TeamMembershipRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            team_id: row.team_id,
            membership_id: row.membership_id,
            state: row.state,
            created_at: row.created_at,
            updated_at: row.updated_at,
            ended_at: row.ended_at,
            end_reason: row.end_reason,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/teams/{team_id}/memberships",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("team_id" = Uuid, Path, description = "Team identifier")),
    responses(
        (status = 200, description = "Team Memberships visible to the current membership", body = Vec<TeamMembershipResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Team not found or not visible", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_team_memberships(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(team_id): Path<Uuid>,
) -> Result<Json<Vec<TeamMembershipResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewTeamMemberships)?;

    let visible: Option<Uuid> = sqlx::query_scalar("SELECT id FROM teams WHERE id = $1")
        .bind(team_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?;
    if visible.is_none() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Team not found",
        ));
    }

    let rows = sqlx::query_as::<_, TeamMembershipRow>(
        "SELECT id, organization_id, team_id, membership_id, state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
                to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                end_reason
         FROM team_memberships
         WHERE team_id = $1
         ORDER BY created_at, id",
    )
    .bind(team_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.into_iter().map(TeamMembershipResponse::from).collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/teams/{team_id}/memberships",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("team_id" = Uuid, Path, description = "Team identifier")),
    request_body = AssignTeamMembershipRequest,
    responses(
        (status = 201, description = "Team Membership activated", body = TeamMembershipResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Team or Membership not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn assign_team_membership(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(team_id): Path<Uuid>,
    payload: Result<Json<AssignTeamMembershipRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<TeamMembershipResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageTeamMemberships)?;

    let row = sqlx::query_as::<_, TeamMembershipRow>(
        "SELECT id, organization_id, team_id, membership_id, state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
                to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                end_reason
         FROM assign_team_membership($1, $2)",
    )
    .bind(team_id)
    .bind(request.membership_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

#[utoipa::path(
    post,
    path = "/api/v1/team-memberships/{team_membership_id}/deactivate",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("team_membership_id" = Uuid, Path, description = "Team Membership identifier")),
    responses(
        (status = 200, description = "Team Membership deactivated; historical attribution retained", body = TeamMembershipResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn deactivate_team_membership(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(team_membership_id): Path<Uuid>,
) -> Result<Json<TeamMembershipResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageTeamMemberships)?;

    let row = sqlx::query_as::<_, TeamMembershipRow>(
        "SELECT id, organization_id, team_id, membership_id, state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
                to_char(ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                end_reason
         FROM deactivate_team_membership($1)",
    )
    .bind(team_membership_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(row.into()))
}
