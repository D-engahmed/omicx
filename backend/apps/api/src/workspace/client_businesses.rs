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
use crate::workspace::{
    ClientBusinessResponse, CreateClientBusinessRequest, UpdateClientBusinessRequest,
    map_workspace_error,
};

#[derive(Debug, FromRow)]
struct ClientBusinessRow {
    id: Uuid,
    organization_id: Uuid,
    name: String,
    timezone: String,
    lifecycle_state: String,
    created_at: String,
    updated_at: String,
}

impl From<ClientBusinessRow> for ClientBusinessResponse {
    fn from(row: ClientBusinessRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            name: row.name,
            timezone: row.timezone,
            lifecycle_state: row.lifecycle_state,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/client-businesses",
    tag = "workspace",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Client Businesses visible to the current membership", body = Vec<ClientBusinessResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active Organization Membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_client_businesses(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<Vec<ClientBusinessResponse>>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewClientBusinesses)?;

    let rows = sqlx::query_as::<_, ClientBusinessRow>(
        "SELECT id, organization_id, name, timezone, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM client_businesses ORDER BY created_at, id",
    )
    .fetch_all(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    Ok(Json(
        rows.into_iter().map(ClientBusinessResponse::from).collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/client-businesses",
    tag = "workspace",
    security(("cookieAuth" = [])),
    request_body = CreateClientBusinessRequest,
    responses(
        (status = 201, description = "Client Business created", body = ClientBusinessResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn create_client_business(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<CreateClientBusinessRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<ClientBusinessResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageClientBusinesses)?;

    let timezone = request.timezone.as_deref().unwrap_or("Africa/Cairo");
    let row = sqlx::query_as::<_, ClientBusinessRow>(
        "SELECT id, organization_id, name, timezone, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM create_client_business($1, $2)",
    )
    .bind(&request.name)
    .bind(timezone)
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
    path = "/api/v1/client-businesses/{client_business_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("client_business_id" = Uuid, Path, description = "Client Business identifier")),
    responses(
        (status = 200, description = "Client Business details", body = ClientBusinessResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_client_business(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(client_business_id): Path<Uuid>,
) -> Result<Json<ClientBusinessResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewClientBusinesses)?;

    let row = sqlx::query_as::<_, ClientBusinessRow>(
        "SELECT id, organization_id, name, timezone, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM client_businesses WHERE id = $1",
    )
    .bind(client_business_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Client Business not found",
        )
    })?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(row.into()))
}

#[utoipa::path(
    patch,
    path = "/api/v1/client-businesses/{client_business_id}",
    tag = "workspace",
    security(("cookieAuth" = [])),
    params(("client_business_id" = Uuid, Path, description = "Client Business identifier")),
    request_body = UpdateClientBusinessRequest,
    responses(
        (status = 200, description = "Client Business updated", body = ClientBusinessResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn update_client_business(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(client_business_id): Path<Uuid>,
    payload: Result<Json<UpdateClientBusinessRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<ClientBusinessResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    if request.name.is_none() && request.timezone.is_none() {
        return Err(ApiError::validation(
            "At least one of name or timezone is required",
        ));
    }

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ManageClientBusinesses)?;

    let existing = sqlx::query_as::<_, (String, String)>(
        "SELECT name, timezone FROM client_businesses WHERE id = $1",
    )
    .bind(client_business_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Client Business not found",
        )
    })?;
    let name = request.name.unwrap_or(existing.0);
    let timezone = request.timezone.unwrap_or(existing.1);

    let row = sqlx::query_as::<_, ClientBusinessRow>(
        "SELECT id, organization_id, name, timezone, lifecycle_state,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
         FROM update_client_business($1, $2, $3)",
    )
    .bind(client_business_id)
    .bind(name)
    .bind(timezone)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_workspace_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(row.into()))
}
