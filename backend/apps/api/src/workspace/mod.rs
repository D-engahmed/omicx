pub mod client_businesses;
pub mod invitations;
pub mod memberships;
pub mod supervisor_assignments;
pub mod team_memberships;
pub mod teams;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::ApiError;
use crate::memberships::{MembershipRole, MembershipState};

pub const ISO_TIMESTAMP_SQL: &str =
    "to_char({column} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ClientBusinessResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub timezone: String,
    pub lifecycle_state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateClientBusinessRequest {
    pub name: String,
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateClientBusinessRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TeamResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub client_business_id: Uuid,
    pub name: String,
    pub lifecycle_state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTeamRequest {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateTeamRequest {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MembershipResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub user_account_id: Uuid,
    pub email: String,
    pub role: MembershipRole,
    pub state: MembershipState,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateMembershipRoleRequest {
    pub role: MembershipRole,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateMembershipStateRequest {
    pub state: MembershipState,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchMembershipRequest {
    #[serde(default)]
    pub role: Option<MembershipRole>,
    #[serde(default)]
    pub state: Option<MembershipState>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TeamMembershipResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub team_id: Uuid,
    pub membership_id: Uuid,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
    pub ended_at: Option<String>,
    pub end_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignTeamMembershipRequest {
    pub membership_id: Uuid,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SupervisorAssignmentResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub membership_id: Uuid,
    pub client_business_id: Uuid,
    pub created_at: String,
    pub removed_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignSupervisorRequest {
    pub membership_id: Uuid,
    pub client_business_id: Uuid,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InvitationResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub invited_email: String,
    pub role: MembershipRole,
    pub status: String,
    pub expires_at: String,
    pub accepted_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub client_business_ids: Vec<Uuid>,
    pub team_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInvitationRequest {
    pub email: String,
    pub role: MembershipRole,
    #[serde(default)]
    pub client_business_ids: Vec<Uuid>,
    #[serde(default)]
    pub team_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewInvitationRequest {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InvitationPreviewResponse {
    pub organization_name: String,
    pub invited_email: String,
    pub role: MembershipRole,
    pub status: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptInvitationRequest {
    pub token: String,
    #[serde(default)]
    pub new_password: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AcceptInvitationResponse {
    pub status: String,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub membership_id: Uuid,
    pub role: MembershipRole,
    pub state: MembershipState,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkspaceOverviewResponse {
    pub organization_id: Uuid,
    pub organization_name: String,
    pub membership_id: Uuid,
    pub role: MembershipRole,
    pub client_businesses: Vec<ClientBusinessResponse>,
    pub teams: Vec<TeamResponse>,
}

pub fn map_workspace_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error {
        let code = database_error.code();
        let message = database_error.message();
        let mapped = match (code.as_deref(), message) {
            (Some("28000"), _) => Some(ApiError::unauthorized()),
            (Some("P0002"), "client_business_not_found") => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Client Business not found",
            )),
            (Some("P0002"), "team_not_found") => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Team not found",
            )),
            (Some("P0002"), "membership_not_found") => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Membership not found",
            )),
            (Some("P0002"), "invitation_not_found") => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Invitation not found",
            )),
            (Some("P0002"), "team_membership_not_found") => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Team Membership not found",
            )),
            (Some("P0002"), _) => Some(ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                "Resource not found",
            )),
            (Some("42501"), "invitation_email_mismatch") => Some(ApiError::new(
                StatusCode::FORBIDDEN,
                "invitation_email_mismatch",
                "This invitation belongs to another email address",
            )),
            (Some("42501"), "existing_account_requires_login") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "existing_account_requires_login",
                "An account already exists for this email. Sign in to accept the invitation.",
            )),
            (Some("42501"), "email_not_verified") => Some(ApiError::email_verification_required()),
            (Some("42501"), "active_membership_required") => Some(ApiError::new(
                StatusCode::FORBIDDEN,
                "active_membership_required",
                "An active Organization Membership is required",
            )),
            (Some("42501"), _) => Some(ApiError::forbidden(
                "You do not have permission to perform this action",
            )),
            (Some("22023"), "invalid_client_business_name") => Some(ApiError::validation(
                "Client Business name must be between 2 and 120 characters",
            )),
            (Some("22023"), "invalid_timezone") => Some(ApiError::validation(
                "Timezone must be a valid IANA timezone",
            )),
            (Some("22023"), "invalid_team_name") => Some(ApiError::validation(
                "Team name must be between 2 and 120 characters",
            )),
            (Some("22023"), "invalid_invitation_role") => Some(ApiError::validation(
                "Invitation role must be administrator, supervisor, or support_agent",
            )),
            (Some("22023"), "invalid_invitation_email") => {
                Some(ApiError::validation("Email address is invalid"))
            }
            (Some("22023"), "supervisor_scope_required") => Some(ApiError::validation(
                "Supervisor invitations require at least one Client Business",
            )),
            (Some("22023"), "support_agent_scope_required") => Some(ApiError::validation(
                "Support Agent invitations require at least one Team",
            )),
            (Some("22023"), "invalid_invitation_scope") => Some(ApiError::validation(
                "Invitation scope is invalid for the selected role",
            )),
            (Some("22023"), "invalid_membership_role") => {
                Some(ApiError::validation("Membership role is invalid"))
            }
            (Some("22023"), "invalid_membership_state") => {
                Some(ApiError::validation("Membership state is invalid"))
            }
            (Some("22023"), "invalid_invitation") => Some(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_token",
                "The invitation link is invalid",
            )),
            (Some("22023"), "invitation_expired") => Some(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invitation_expired",
                "This invitation has expired",
            )),
            (Some("22023"), "invitation_revoked") => Some(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invitation_revoked",
                "This invitation has been revoked",
            )),
            (Some("22023"), _) => Some(ApiError::validation("Request is invalid")),
            (Some("23505"), "membership_exists") => Some(ApiError::organization_exists()),
            (Some("23505"), "invitation_pending_exists") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "invitation_pending_exists",
                "A pending invitation already exists for this email",
            )),
            (Some("23505"), "invitation_email_occupied") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "invitation_email_occupied",
                "This email already has an occupying Organization Membership",
            )),
            (Some("23505"), "team_membership_exists") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "team_membership_exists",
                "This member is already active in the Team",
            )),
            (Some("23505"), "supervisor_assignment_exists") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "supervisor_assignment_exists",
                "This Client Business is already assigned to the Supervisor",
            )),
            (Some("23505"), _) => Some(ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "The requested change conflicts with existing data",
            )),
            (Some("23514"), "last_active_owner") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "last_active_owner",
                "The Organization must retain at least one active Owner",
            )),
            (Some("23514"), "scope_conflict") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "scope_conflict",
                "Remove active Team Memberships or Supervisor assignments before changing this role",
            )),
            (Some("23514"), "supervisor_cannot_join_team") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "supervisor_cannot_join_team",
                "Supervisors cannot join Teams",
            )),
            (Some("23514"), "supervisor_assignment_requires_supervisor") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "invalid_supervisor_assignment",
                "Supervisor assignments require a Supervisor Membership",
            )),
            (Some("23514"), "team_membership_requires_active_membership") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "membership_not_active",
                "Team Membership requires an active Organization Membership",
            )),
            (Some("23514"), "membership_removed_terminal") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "membership_removed_terminal",
                "A removed Membership cannot be reactivated",
            )),
            (Some("23514"), "team_membership_inactive_team") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "team_inactive",
                "Team or Client Business is not active",
            )),
            (Some("23514"), "client_business_inactive") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "client_business_inactive",
                "Client Business is not active",
            )),
            (Some("23514"), "team_inactive") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "team_inactive",
                "Team or Client Business is not active",
            )),
            (Some("23514"), "supervisor_assignment_requires_active_membership") => {
                Some(ApiError::new(
                    StatusCode::CONFLICT,
                    "membership_not_active",
                    "Supervisor assignments require an active Supervisor Membership",
                ))
            }
            (Some("23514"), _) => Some(ApiError::new(
                StatusCode::CONFLICT,
                "scope_conflict",
                "The requested change is not allowed by the current membership or scope",
            )),
            (Some("55000"), "invitation_not_resendable") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "invitation_not_resendable",
                "This invitation can no longer be resent",
            )),
            (Some("55000"), "invitation_already_accepted") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "invitation_already_accepted",
                "This invitation has already been accepted",
            )),
            (Some("55000"), "membership_not_active") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "membership_not_active",
                "This Membership is not active",
            )),
            (Some("55000"), "team_membership_not_active") => Some(ApiError::new(
                StatusCode::CONFLICT,
                "team_membership_not_active",
                "This Team Membership is not active",
            )),
            (Some("55000"), _) => Some(ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "The requested state transition is not allowed",
            )),
            _ => None,
        };
        if let Some(api_error) = mapped {
            return api_error;
        }
    }
    tracing::error!("workspace database operation failed");
    ApiError::internal()
}
