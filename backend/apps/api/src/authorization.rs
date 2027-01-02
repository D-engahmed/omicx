use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::ApiError;
use crate::memberships::{MembershipRole, MembershipState};

/// Typed permissions evaluated on the server from authenticated account and
/// occupying Organization Membership state. Client-provided role/scope values
/// are never used for authorization decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ViewWorkspace,
    ViewClientBusinesses,
    ManageClientBusinesses,
    ViewTeams,
    ManageTeams,
    ViewTeamMemberships,
    ManageTeamMemberships,
    ViewMemberships,
    ManageMembershipRole,
    ManageMembershipState,
    ViewInvitations,
    ManageInvitations,
    ManageSupervisorAssignments,
    AcceptInvitation,
    ViewChannels,
    ManageChannels,
    ViewInbox,
    ViewRoutingExceptions,
    ViewOperations,
}

impl Permission {
    /// Canonical permission vocabulary used for projections such as `/me` and
    /// OpenAPI contract tests.
    pub const ALL: [Permission; 19] = [
        Permission::ViewWorkspace,
        Permission::ViewClientBusinesses,
        Permission::ManageClientBusinesses,
        Permission::ViewTeams,
        Permission::ManageTeams,
        Permission::ViewTeamMemberships,
        Permission::ManageTeamMemberships,
        Permission::ViewMemberships,
        Permission::ManageMembershipRole,
        Permission::ManageMembershipState,
        Permission::ViewInvitations,
        Permission::ManageInvitations,
        Permission::ManageSupervisorAssignments,
        Permission::AcceptInvitation,
        Permission::ViewChannels,
        Permission::ManageChannels,
        Permission::ViewInbox,
        Permission::ViewRoutingExceptions,
        Permission::ViewOperations,
    ];

    pub fn is_allowed(self, role: MembershipRole) -> bool {
        match self {
            Self::ViewWorkspace
            | Self::ViewClientBusinesses
            | Self::ViewTeams
            | Self::ViewTeamMemberships
            | Self::ViewChannels
            | Self::ViewInbox
            | Self::AcceptInvitation => true,
            Self::ViewOperations => matches!(
                role,
                MembershipRole::Owner | MembershipRole::Administrator | MembershipRole::Supervisor
            ),
            Self::ViewMemberships | Self::ViewInvitations | Self::ViewRoutingExceptions => {
                matches!(role, MembershipRole::Owner | MembershipRole::Administrator)
            }
            Self::ManageClientBusinesses
            | Self::ManageTeams
            | Self::ManageTeamMemberships
            | Self::ManageMembershipRole
            | Self::ManageMembershipState
            | Self::ManageInvitations
            | Self::ManageSupervisorAssignments
            | Self::ManageChannels => {
                matches!(role, MembershipRole::Owner | MembershipRole::Administrator)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActorContext {
    pub user_account_id: Uuid,
    pub membership_id: Uuid,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub role: MembershipRole,
    pub state: MembershipState,
}

impl ActorContext {
    pub fn authorize(&self, permission: Permission) -> Result<(), ApiError> {
        if self.state != MembershipState::Active {
            return Err(ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "active_membership_required",
                "An active Organization Membership is required",
            ));
        }
        if !permission.is_allowed(self.role) {
            return Err(ApiError::forbidden(
                "You do not have permission to perform this action",
            ));
        }
        Ok(())
    }

    pub fn is_owner(&self) -> bool {
        self.role == MembershipRole::Owner
    }

    pub fn is_manager(&self) -> bool {
        matches!(
            self.role,
            MembershipRole::Owner | MembershipRole::Administrator
        )
    }
}

pub async fn load_actor_context(
    transaction: &mut Transaction<'_, Postgres>,
    user_account_id: Uuid,
) -> Result<ActorContext, ApiError> {
    let row = sqlx::query_as::<_, (Uuid, Uuid, String, String, String)>(
        "SELECT membership.id, membership.organization_id, organization.name,
                membership.role, membership.state
         FROM organization_memberships membership
         JOIN organizations organization ON organization.id = membership.organization_id
         WHERE membership.user_account_id = $1
           AND membership.state = 'active'
         LIMIT 1",
    )
    .bind(user_account_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "active_membership_required",
            "An active Organization Membership is required",
        )
    })?;

    let role = MembershipRole::from_db(&row.3).ok_or_else(ApiError::internal)?;
    let state = MembershipState::from_db(&row.4).ok_or_else(ApiError::internal)?;

    Ok(ActorContext {
        user_account_id,
        membership_id: row.0,
        organization_id: row.1,
        organization_name: row.2,
        role,
        state,
    })
}
