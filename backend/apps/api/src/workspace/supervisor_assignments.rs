use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::{AuthContext, StatusResponse};
use crate::authorization::{Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::workspace::{
    AssignSupervisorRequest, SupervisorAssignmentResponse, map_workspace_error,
};

#[derive(Debug, FromRow)]
struct AssignmentRow {
    id: Uuid,
    organization_id: Uuid,
    membership_id: Uuid,
    client_business_id: Uuid,
    created_at: String,
    removed_at: Option<String>,
}

impl From<AssignmentRow> for SupervisorAssignmentResponse {
    fn from(row: AssignmentRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            membership_id: row.membership_id,
            client_business_id: row.client_business_id,
            created_at: row.created_at,
            removed_at: row.removed_at,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct AssignmentsQuery {
    pub membership_id: Option<Uuid>,
    pub client_business_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/api/v1/supervisor-assignments",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(
        ("membership_id" = Option<Uuid>, Query, description = "Optional Membership filter"),
        ("client_business_id" = Option<Uuid>, Query, description = "Optional Client Business filter")
    ),
    responses(
        (status = 200, description = "Active Supervisor assignments visible to the current membership", body = Vec<SupervisorAssignmentResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_supervisor_assignments(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<AssignmentsQuery>,
) -> Result<Json<Vec<SupervisorAssignmentResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewWorkspace)?;

    let rows = sqlx::query_as::<_, AssignmentRow>(
        "SELECT id, organization_id, membership_id, client_business_id,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(removed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS removed_at
         FROM supervisor_client_business_assignments
         WHERE removed_at IS NULL
           AND ($1::uuid IS NULL OR membership_id = $1)
           AND ($2::uuid IS NULL OR client_business_id = $2)
         ORDER BY created_at, id",
    )
    .bind(query.membership_id)
    .bind(query.client_business_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.into_iter()
            .map(SupervisorAssignmentResponse::from)
            .collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/supervisor-assignments",
    tag = "workspace",
    security(("cookieAuth" = [])),
    request_body = AssignSupervisorRequest,
    responses(
        (status = 201, description = "Client Business assigned to Supervisor", body = SupervisorAssignmentResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Supervisor Membership or Client Business not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn assign_supervisor_client_business(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<AssignSupervisorRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<SupervisorAssignmentResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageSupervisorAssignments)?;

    let row = sqlx::query_as::<_, AssignmentRow>(
        "SELECT id, organization_id, membership_id, client_business_id,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(removed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS removed_at
         FROM assign_supervisor_client_business($1, $2)",
    )
    .bind(request.membership_id)
    .bind(request.client_business_id)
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
    delete,
    path = "/api/v1/supervisor-assignments/{membership_id}/{client_business_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(
        ("membership_id" = Uuid, Path, description = "Supervisor Membership identifier"),
        ("client_business_id" = Uuid, Path, description = "Client Business identifier")
    ),
    responses(
        (status = 200, description = "Supervisor assignment removed", body = StatusResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Assignment not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn remove_supervisor_client_business(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path((membership_id, client_business_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<StatusResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageSupervisorAssignments)?;

    let removed: bool = sqlx::query_scalar("SELECT remove_supervisor_client_business($1, $2)")
        .bind(membership_id)
        .bind(client_business_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    if !removed {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Supervisor assignment not found",
        ));
    }
    Ok(Json(StatusResponse::new("removed")))
}
