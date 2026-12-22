use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::workspace::{CreateTeamRequest, TeamResponse, UpdateTeamRequest, map_workspace_error};

#[derive(Debug, FromRow)]
struct TeamRow {
    id: Uuid,
    organization_id: Uuid,
    client_business_id: Uuid,
    name: String,
    lifecycle_state: String,
    created_at: String,
    updated_at: String,
}

impl From<TeamRow> for TeamResponse {
    fn from(row: TeamRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            client_business_id: row.client_business_id,
            name: row.name,
            lifecycle_state: row.lifecycle_state,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct TeamsQuery {
    pub client_business_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/api/v1/teams",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("client_business_id" = Option<Uuid>, Query, description = "Optional Client Business filter")),
    responses(
        (status = 200, description = "Teams visible to the current membership", body = Vec<TeamResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_all_teams(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<TeamsQuery>,
) -> Result<Json<Vec<TeamResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewTeams)?;

    let rows = sqlx::query_as::<_, TeamRow>(
        "SELECT id, organization_id, client_business_id, name, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM teams
         WHERE ($1::uuid IS NULL OR client_business_id = $1)
         ORDER BY created_at, id",
    )
    .bind(query.client_business_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(rows.into_iter().map(TeamResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/client-businesses/{client_business_id}/teams",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("client_business_id" = Uuid, Path, description = "Client Business identifier")),
    responses(
        (status = 200, description = "Teams for the Client Business", body = Vec<TeamResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Client Business not found or not visible", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_teams(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(client_business_id): Path<Uuid>,
) -> Result<Json<Vec<TeamResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewTeams)?;

    let visible: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM client_businesses WHERE id = $1")
            .bind(client_business_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|_| ApiError::internal())?;
    if visible.is_none() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Client Business not found",
        ));
    }

    let rows = sqlx::query_as::<_, TeamRow>(
        "SELECT id, organization_id, client_business_id, name, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM teams
         WHERE client_business_id = $1
         ORDER BY created_at, id",
    )
    .bind(client_business_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(rows.into_iter().map(TeamResponse::from).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/client-businesses/{client_business_id}/teams",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("client_business_id" = Uuid, Path, description = "Client Business identifier")),
    request_body = CreateTeamRequest,
    responses(
        (status = 201, description = "Team created", body = TeamResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Client Business not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn create_team(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(client_business_id): Path<Uuid>,
    payload: Result<Json<CreateTeamRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<TeamResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageTeams)?;

    let row = sqlx::query_as::<_, TeamRow>(
        "SELECT id, organization_id, client_business_id, name, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM create_team($1, $2)",
    )
    .bind(client_business_id)
    .bind(&request.name)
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
    get,
    path = "/api/v1/teams/{team_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("team_id" = Uuid, Path, description = "Team identifier")),
    responses(
        (status = 200, description = "Team details", body = TeamResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_team(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(team_id): Path<Uuid>,
) -> Result<Json<TeamResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewTeams)?;

    let row = sqlx::query_as::<_, TeamRow>(
        "SELECT id, organization_id, client_business_id, name, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM teams WHERE id = $1",
    )
    .bind(team_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Team not found"))?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(row.into()))
}

#[utoipa::path(
    patch,
    path = "/api/v1/teams/{team_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("team_id" = Uuid, Path, description = "Team identifier")),
    request_body = UpdateTeamRequest,
    responses(
        (status = 200, description = "Team updated", body = TeamResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn update_team(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(team_id): Path<Uuid>,
    payload: Result<Json<UpdateTeamRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TeamResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageTeams)?;

    let row = sqlx::query_as::<_, TeamRow>(
        "SELECT id, organization_id, client_business_id, name, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM update_team($1, $2)",
    )
    .bind(team_id)
    .bind(&request.name)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(row.into()))
}
