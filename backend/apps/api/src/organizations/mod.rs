use axum::Json;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::memberships::{MembershipRole, MembershipState, MembershipSummary};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrganizationSummary {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateOrganizationRequest {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrganizationBootstrapResponse {
    pub organization: OrganizationSummary,
    pub membership: MembershipSummary,
}

#[derive(Clone)]
pub struct OrganizationService {
    pool: PgPool,
}

impl OrganizationService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create_for_user(
        &self,
        user_account_id: Uuid,
        raw_name: &str,
    ) -> Result<OrganizationBootstrapResponse, ApiError> {
        let name = validate_organization_name(raw_name)?;
        let mut transaction = begin_user_transaction(&self.pool, user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        let row = sqlx::query_as::<_, (Uuid, Uuid, String, String, String)>(
            "SELECT organization_id, membership_id, organization_name, membership_role, membership_state
             FROM create_organization_with_owner($1)",
        )
        .bind(&name)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_organization_error)?;

        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        let (organization_id, membership_id, organization_name, role, state) = row;
        let role = MembershipRole::from_db(&role).ok_or_else(ApiError::internal)?;
        let state = MembershipState::from_db(&state).ok_or_else(ApiError::internal)?;
        if role != MembershipRole::Owner || state != MembershipState::Active {
            return Err(ApiError::internal());
        }

        let organization = OrganizationSummary {
            id: organization_id,
            name: organization_name,
        };

        Ok(OrganizationBootstrapResponse {
            organization: organization.clone(),
            membership: MembershipSummary {
                id: membership_id,
                organization,
                role,
                state,
            },
        })
    }
}

fn validate_organization_name(raw_name: &str) -> Result<String, ApiError> {
    let name = raw_name.trim();
    let length = name.chars().count();
    if !(2..=120).contains(&length) || name.chars().any(char::is_control) {
        return Err(ApiError::validation(
            "Organization name must be between 2 and 120 characters",
        ));
    }
    Ok(name.to_owned())
}

fn map_organization_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error {
        match database_error.code().as_deref() {
            Some("23505") => return ApiError::organization_exists(),
            Some("42501") => return ApiError::email_verification_required(),
            Some("28000") => return ApiError::unauthorized(),
            Some("22023") => {
                return ApiError::validation(
                    "Organization name must be between 2 and 120 characters",
                );
            }
            _ => {}
        }
    }

    tracing::error!("organization bootstrap transaction failed");
    ApiError::internal()
}

/// Creates the authenticated user's initial BPO Organization and Owner
/// Membership atomically. Owner identity and role are never read from the body.
#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    tag = "organizations",
    security(("cookieAuth" = [])),
    request_body = CreateOrganizationRequest,
    responses(
        (status = 201, description = "BPO Organization and initial Owner Membership created", body = OrganizationBootstrapResponse),
        (status = 400, description = "Invalid organization name or request", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Email verification or origin check required", body = crate::error::ErrorResponse),
        (status = 409, description = "Account already has an occupying Membership", body = crate::error::ErrorResponse),
        (status = 500, description = "Internal server error", body = crate::error::ErrorResponse)
    )
)]
pub async fn create_organization(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<CreateOrganizationRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<OrganizationBootstrapResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| {
        ApiError::validation("Request body must contain only a valid organization name")
    })?;
    let service = OrganizationService::new(state.database.clone());
    let response = service
        .create_for_user(context.user_account_id, &request.name)
        .await?;
    Ok((StatusCode::CREATED, Json(response)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organization_name_is_trimmed_and_bounded() {
        assert_eq!(
            validate_organization_name("  Acme BPO  ").unwrap(),
            "Acme BPO"
        );
        assert!(validate_organization_name(" a ").is_err());
        assert!(validate_organization_name("Bad\nName").is_err());
        assert!(validate_organization_name(&"a".repeat(121)).is_err());
        assert!(validate_organization_name(&"é".repeat(120)).is_ok());
    }
}
