/* eslint-disable */
/* tslint:disable */
// @ts-nocheck
/*
 * ---------------------------------------------------------------
 * ## THIS FILE WAS GENERATED VIA SWAGGER-TYPESCRIPT-API        ##
 * ##                                                           ##
 * ## AUTHOR: acacode                                           ##
 * ## SOURCE: https://github.com/acacode/swagger-typescript-api ##
 * ---------------------------------------------------------------
 */

/**
 * Typed permissions evaluated on the server from authenticated account and
 * occupying Organization Membership state. Client-provided role/scope values
 * are never used for authorization decisions.
 */
export enum Permission {
  ViewWorkspace = "view_workspace",
  ViewClientBusinesses = "view_client_businesses",
  ManageClientBusinesses = "manage_client_businesses",
  ViewTeams = "view_teams",
  ManageTeams = "manage_teams",
  ViewTeamMemberships = "view_team_memberships",
  ManageTeamMemberships = "manage_team_memberships",
  ViewMemberships = "view_memberships",
  ManageMembershipRole = "manage_membership_role",
  ManageMembershipState = "manage_membership_state",
  ViewInvitations = "view_invitations",
  ManageInvitations = "manage_invitations",
  ManageSupervisorAssignments = "manage_supervisor_assignments",
  AcceptInvitation = "accept_invitation",
}

export enum MembershipState {
  Active = "active",
  Suspended = "suspended",
  Removed = "removed",
}

export enum MembershipRole {
  Owner = "owner",
  Administrator = "administrator",
  Supervisor = "supervisor",
  SupportAgent = "support_agent",
}

export interface AcceptInvitationRequest {
  new_password?: string | null;
  token: string;
}

export interface AcceptInvitationResponse {
  /** @format uuid */
  membership_id: string;
  /** @format uuid */
  organization_id: string;
  organization_name: string;
  role: MembershipRole;
  state: MembershipState;
  status: string;
}

export interface AcceptedResponse {
  message: string;
  status: string;
}

export interface AccountSummary {
  email: string;
  email_verified: boolean;
  /** @format uuid */
  id: string;
}

export interface AssignSupervisorRequest {
  /** @format uuid */
  client_business_id: string;
  /** @format uuid */
  membership_id: string;
}

export interface AssignTeamMembershipRequest {
  /** @format uuid */
  membership_id: string;
}

export interface ClientBusinessResponse {
  created_at: string;
  /** @format uuid */
  id: string;
  lifecycle_state: string;
  name: string;
  /** @format uuid */
  organization_id: string;
  timezone: string;
  updated_at: string;
}

export interface CreateClientBusinessRequest {
  name: string;
  timezone?: string | null;
}

export interface CreateInvitationRequest {
  client_business_ids?: string[];
  email: string;
  role: MembershipRole;
  team_ids?: string[];
}

export interface CreateOrganizationRequest {
  name: string;
}

export interface CreateTeamRequest {
  name: string;
}

export interface ErrorBody {
  code: string;
  message: string;
}

export interface ErrorResponse {
  error: ErrorBody;
}

export interface ForgotPasswordRequest {
  email: string;
}

export interface InvitationPreviewResponse {
  expires_at: string;
  invited_email: string;
  organization_name: string;
  role: MembershipRole;
  status: string;
}

export interface InvitationResponse {
  accepted_at?: string | null;
  client_business_ids: string[];
  created_at: string;
  expires_at: string;
  /** @format uuid */
  id: string;
  invited_email: string;
  /** @format uuid */
  organization_id: string;
  revoked_at?: string | null;
  role: MembershipRole;
  status: string;
  team_ids: string[];
  updated_at: string;
}

export interface LiveResponse {
  status: string;
}

export interface LoginRequest {
  email: string;
  password: string;
}

export interface MeResponse {
  account: AccountSummary;
  membership?: MembershipSummary | null;
  /**
   * Permissions evaluated by the server from the occupying Membership.
   * The dashboard must use this list instead of trusting local role logic.
   */
  permissions: Permission[];
}

export interface MembershipResponse {
  email: string;
  /** @format uuid */
  id: string;
  /** @format uuid */
  organization_id: string;
  role: MembershipRole;
  state: MembershipState;
  updated_at: string;
  /** @format uuid */
  user_account_id: string;
}

export interface MembershipSummary {
  /** @format uuid */
  id: string;
  organization: OrganizationSummary;
  role: MembershipRole;
  state: MembershipState;
}

export interface OrganizationBootstrapResponse {
  membership: MembershipSummary;
  organization: OrganizationSummary;
}

export interface OrganizationSummary {
  /** @format uuid */
  id: string;
  name: string;
}

export interface PatchMembershipRequest {
  role?: MembershipRole | null;
  state?: MembershipState | null;
}

export interface PreviewInvitationRequest {
  token: string;
}

export interface ReadinessChecks {
  cache: string;
  database: string;
}

export interface ReadyResponse {
  checks: ReadinessChecks;
  status: string;
}

export interface RegisterRequest {
  email: string;
  password: string;
}

export interface ResendVerificationRequest {
  email: string;
}

export interface ResetPasswordRequest {
  new_password: string;
  token: string;
}

export interface StatusResponse {
  status: string;
}

export interface SupervisorAssignmentResponse {
  /** @format uuid */
  client_business_id: string;
  created_at: string;
  /** @format uuid */
  id: string;
  /** @format uuid */
  membership_id: string;
  /** @format uuid */
  organization_id: string;
  removed_at?: string | null;
}

export interface TeamMembershipResponse {
  created_at: string;
  end_reason?: string | null;
  ended_at?: string | null;
  /** @format uuid */
  id: string;
  /** @format uuid */
  membership_id: string;
  /** @format uuid */
  organization_id: string;
  state: string;
  /** @format uuid */
  team_id: string;
  updated_at: string;
}

export interface TeamResponse {
  /** @format uuid */
  client_business_id: string;
  created_at: string;
  /** @format uuid */
  id: string;
  lifecycle_state: string;
  name: string;
  /** @format uuid */
  organization_id: string;
  updated_at: string;
}

export interface UpdateClientBusinessRequest {
  name?: string | null;
  timezone?: string | null;
}

export interface UpdateMembershipRoleRequest {
  role: MembershipRole;
}

export interface UpdateMembershipStateRequest {
  state: MembershipState;
}

export interface UpdateTeamRequest {
  name: string;
}

export interface VerifyEmailRequest {
  token: string;
}

export interface WorkspaceOverviewResponse {
  client_businesses: ClientBusinessResponse[];
  /** @format uuid */
  membership_id: string;
  /** @format uuid */
  organization_id: string;
  organization_name: string;
  role: MembershipRole;
  teams: TeamResponse[];
}

export type LoginData = StatusResponse;

export type LoginError = ErrorResponse;

export type LogoutData = StatusResponse;

export type LogoutError = ErrorResponse;

export type ForgotPasswordData = AcceptedResponse;

export type ForgotPasswordError = ErrorResponse;

export type ResetPasswordData = StatusResponse;

export type ResetPasswordError = ErrorResponse;

export type RegisterData = AcceptedResponse;

export type RegisterError = ErrorResponse;

export type ResendVerificationData = AcceptedResponse;

export type ResendVerificationError = ErrorResponse;

export type VerifyEmailData = StatusResponse;

export type VerifyEmailError = ErrorResponse;

export type ListClientBusinessesData = ClientBusinessResponse[];

export type ListClientBusinessesError = ErrorResponse;

export type CreateClientBusinessData = ClientBusinessResponse;

export type CreateClientBusinessError = ErrorResponse;

export type GetClientBusinessData = ClientBusinessResponse;

export type GetClientBusinessError = ErrorResponse;

export type UpdateClientBusinessData = ClientBusinessResponse;

export type UpdateClientBusinessError = ErrorResponse;

export type ListTeamsData = TeamResponse[];

export type ListTeamsError = ErrorResponse;

export type CreateTeamData = TeamResponse;

export type CreateTeamError = ErrorResponse;

export type ListInvitationsData = InvitationResponse[];

export type ListInvitationsError = ErrorResponse;

export type CreateInvitationData = InvitationResponse;

export type CreateInvitationError = ErrorResponse;

export type AcceptInvitationData = AcceptInvitationResponse;

export type AcceptInvitationError = ErrorResponse;

export type PreviewInvitationData = InvitationPreviewResponse;

export type PreviewInvitationError = ErrorResponse;

export type ResendInvitationData = InvitationResponse;

export type ResendInvitationError = ErrorResponse;

export type RevokeInvitationData = InvitationResponse;

export type RevokeInvitationError = ErrorResponse;

export type MeData = MeResponse;

export type MeError = ErrorResponse;

export type ListMembershipsData = MembershipResponse[];

export type ListMembershipsError = ErrorResponse;

export type GetMembershipData = MembershipResponse;

export type GetMembershipError = ErrorResponse;

export type PatchMembershipData = MembershipResponse;

export type PatchMembershipError = ErrorResponse;

export type UpdateMembershipRoleData = MembershipResponse;

export type UpdateMembershipRoleError = ErrorResponse;

export type UpdateMembershipStateData = MembershipResponse;

export type UpdateMembershipStateError = ErrorResponse;

export type CreateOrganizationData = OrganizationBootstrapResponse;

export type CreateOrganizationError = ErrorResponse;

export type ListSupervisorAssignmentsData = SupervisorAssignmentResponse[];

export type ListSupervisorAssignmentsError = ErrorResponse;

export type AssignSupervisorClientBusinessData = SupervisorAssignmentResponse;

export type AssignSupervisorClientBusinessError = ErrorResponse;

export type RemoveSupervisorClientBusinessData = StatusResponse;

export type RemoveSupervisorClientBusinessError = ErrorResponse;

export type DeactivateTeamMembershipData = TeamMembershipResponse;

export type DeactivateTeamMembershipError = ErrorResponse;

export type ListAllTeamsData = TeamResponse[];

export type ListAllTeamsError = ErrorResponse;

export type GetTeamData = TeamResponse;

export type GetTeamError = ErrorResponse;

export type UpdateTeamData = TeamResponse;

export type UpdateTeamError = ErrorResponse;

export type ListTeamMembershipsData = TeamMembershipResponse[];

export type ListTeamMembershipsError = ErrorResponse;

export type AssignTeamMembershipData = TeamMembershipResponse;

export type AssignTeamMembershipError = ErrorResponse;

export type HealthLiveData = LiveResponse;

export type HealthReadyData = ReadyResponse;

export type HealthReadyError = ReadyResponse;

export namespace Api {
  /**
   * No description
   * @tags auth
   * @name Login
   * @request POST:/api/v1/auth/login
   */
  export namespace Login {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = LoginRequest;
    export type RequestHeaders = {};
    export type ResponseBody = LoginData;
  }

  /**
   * No description
   * @tags auth
   * @name Logout
   * @request POST:/api/v1/auth/logout
   */
  export namespace Logout {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = LogoutData;
  }

  /**
   * No description
   * @tags auth
   * @name ForgotPassword
   * @request POST:/api/v1/auth/password/forgot
   */
  export namespace ForgotPassword {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ForgotPasswordRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ForgotPasswordData;
  }

  /**
   * No description
   * @tags auth
   * @name ResetPassword
   * @request POST:/api/v1/auth/password/reset
   */
  export namespace ResetPassword {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ResetPasswordRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ResetPasswordData;
  }

  /**
   * No description
   * @tags auth
   * @name Register
   * @request POST:/api/v1/auth/register
   */
  export namespace Register {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = RegisterRequest;
    export type RequestHeaders = {};
    export type ResponseBody = RegisterData;
  }

  /**
   * No description
   * @tags auth
   * @name ResendVerification
   * @request POST:/api/v1/auth/resend-verification
   */
  export namespace ResendVerification {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ResendVerificationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ResendVerificationData;
  }

  /**
   * No description
   * @tags auth
   * @name VerifyEmail
   * @request POST:/api/v1/auth/verify-email
   */
  export namespace VerifyEmail {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = VerifyEmailRequest;
    export type RequestHeaders = {};
    export type ResponseBody = VerifyEmailData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListClientBusinesses
   * @request GET:/api/v1/client-businesses
   * @secure
   */
  export namespace ListClientBusinesses {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListClientBusinessesData;
  }

  /**
   * No description
   * @tags workspace
   * @name CreateClientBusiness
   * @request POST:/api/v1/client-businesses
   * @secure
   */
  export namespace CreateClientBusiness {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = CreateClientBusinessRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateClientBusinessData;
  }

  /**
   * No description
   * @tags workspace
   * @name GetClientBusiness
   * @request GET:/api/v1/client-businesses/{client_business_id}
   * @secure
   */
  export namespace GetClientBusiness {
    export type RequestParams = {
      /**
       * Client Business identifier
       * @format uuid
       */
      clientBusinessId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetClientBusinessData;
  }

  /**
   * No description
   * @tags workspace
   * @name UpdateClientBusiness
   * @request PATCH:/api/v1/client-businesses/{client_business_id}
   * @secure
   */
  export namespace UpdateClientBusiness {
    export type RequestParams = {
      /**
       * Client Business identifier
       * @format uuid
       */
      clientBusinessId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = UpdateClientBusinessRequest;
    export type RequestHeaders = {};
    export type ResponseBody = UpdateClientBusinessData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListTeams
   * @request GET:/api/v1/client-businesses/{client_business_id}/teams
   * @secure
   */
  export namespace ListTeams {
    export type RequestParams = {
      /**
       * Client Business identifier
       * @format uuid
       */
      clientBusinessId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListTeamsData;
  }

  /**
   * No description
   * @tags workspace
   * @name CreateTeam
   * @request POST:/api/v1/client-businesses/{client_business_id}/teams
   * @secure
   */
  export namespace CreateTeam {
    export type RequestParams = {
      /**
       * Client Business identifier
       * @format uuid
       */
      clientBusinessId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = CreateTeamRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateTeamData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListInvitations
   * @request GET:/api/v1/invitations
   * @secure
   */
  export namespace ListInvitations {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListInvitationsData;
  }

  /**
   * No description
   * @tags workspace
   * @name CreateInvitation
   * @request POST:/api/v1/invitations
   * @secure
   */
  export namespace CreateInvitation {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = CreateInvitationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateInvitationData;
  }

  /**
   * No description
   * @tags invitations
   * @name AcceptInvitation
   * @request POST:/api/v1/invitations/accept
   */
  export namespace AcceptInvitation {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = AcceptInvitationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = AcceptInvitationData;
  }

  /**
   * No description
   * @tags invitations
   * @name PreviewInvitation
   * @request POST:/api/v1/invitations/preview
   */
  export namespace PreviewInvitation {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = PreviewInvitationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = PreviewInvitationData;
  }

  /**
   * No description
   * @tags workspace
   * @name ResendInvitation
   * @request POST:/api/v1/invitations/{invitation_id}/resend
   * @secure
   */
  export namespace ResendInvitation {
    export type RequestParams = {
      /**
       * Invitation identifier
       * @format uuid
       */
      invitationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ResendInvitationData;
  }

  /**
   * No description
   * @tags workspace
   * @name RevokeInvitation
   * @request POST:/api/v1/invitations/{invitation_id}/revoke
   * @secure
   */
  export namespace RevokeInvitation {
    export type RequestParams = {
      /**
       * Invitation identifier
       * @format uuid
       */
      invitationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = RevokeInvitationData;
  }

  /**
   * No description
   * @tags auth
   * @name Me
   * @request GET:/api/v1/me
   * @secure
   */
  export namespace Me {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = MeData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListMemberships
   * @request GET:/api/v1/memberships
   * @secure
   */
  export namespace ListMemberships {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListMembershipsData;
  }

  /**
   * No description
   * @tags workspace
   * @name GetMembership
   * @request GET:/api/v1/memberships/{membership_id}
   * @secure
   */
  export namespace GetMembership {
    export type RequestParams = {
      /**
       * Organization Membership identifier
       * @format uuid
       */
      membershipId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetMembershipData;
  }

  /**
   * No description
   * @tags workspace
   * @name PatchMembership
   * @request PATCH:/api/v1/memberships/{membership_id}
   * @secure
   */
  export namespace PatchMembership {
    export type RequestParams = {
      /**
       * Organization Membership identifier
       * @format uuid
       */
      membershipId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = PatchMembershipRequest;
    export type RequestHeaders = {};
    export type ResponseBody = PatchMembershipData;
  }

  /**
   * No description
   * @tags workspace
   * @name UpdateMembershipRole
   * @request PATCH:/api/v1/memberships/{membership_id}/role
   * @secure
   */
  export namespace UpdateMembershipRole {
    export type RequestParams = {
      /**
       * Organization Membership identifier
       * @format uuid
       */
      membershipId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = UpdateMembershipRoleRequest;
    export type RequestHeaders = {};
    export type ResponseBody = UpdateMembershipRoleData;
  }

  /**
   * No description
   * @tags workspace
   * @name UpdateMembershipState
   * @request PATCH:/api/v1/memberships/{membership_id}/state
   * @secure
   */
  export namespace UpdateMembershipState {
    export type RequestParams = {
      /**
       * Organization Membership identifier
       * @format uuid
       */
      membershipId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = UpdateMembershipStateRequest;
    export type RequestHeaders = {};
    export type ResponseBody = UpdateMembershipStateData;
  }

  /**
   * No description
   * @tags organizations
   * @name CreateOrganization
   * @summary Creates the authenticated user's initial BPO Organization and Owner Membership atomically. Owner identity and role are never read from the body.
   * @request POST:/api/v1/organizations
   * @secure
   */
  export namespace CreateOrganization {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = CreateOrganizationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateOrganizationData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListSupervisorAssignments
   * @request GET:/api/v1/supervisor-assignments
   * @secure
   */
  export namespace ListSupervisorAssignments {
    export type RequestParams = {};
    export type RequestQuery = {
      /**
       * Optional Membership filter
       * @format uuid
       */
      membership_id?: string;
      /**
       * Optional Client Business filter
       * @format uuid
       */
      client_business_id?: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListSupervisorAssignmentsData;
  }

  /**
   * No description
   * @tags workspace
   * @name AssignSupervisorClientBusiness
   * @request POST:/api/v1/supervisor-assignments
   * @secure
   */
  export namespace AssignSupervisorClientBusiness {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = AssignSupervisorRequest;
    export type RequestHeaders = {};
    export type ResponseBody = AssignSupervisorClientBusinessData;
  }

  /**
   * No description
   * @tags workspace
   * @name RemoveSupervisorClientBusiness
   * @request DELETE:/api/v1/supervisor-assignments/{membership_id}/{client_business_id}
   * @secure
   */
  export namespace RemoveSupervisorClientBusiness {
    export type RequestParams = {
      /**
       * Supervisor Membership identifier
       * @format uuid
       */
      membershipId: string;
      /**
       * Client Business identifier
       * @format uuid
       */
      clientBusinessId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = RemoveSupervisorClientBusinessData;
  }

  /**
   * No description
   * @tags workspace
   * @name DeactivateTeamMembership
   * @request POST:/api/v1/team-memberships/{team_membership_id}/deactivate
   * @secure
   */
  export namespace DeactivateTeamMembership {
    export type RequestParams = {
      /**
       * Team Membership identifier
       * @format uuid
       */
      teamMembershipId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = DeactivateTeamMembershipData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListAllTeams
   * @request GET:/api/v1/teams
   * @secure
   */
  export namespace ListAllTeams {
    export type RequestParams = {};
    export type RequestQuery = {
      /**
       * Optional Client Business filter
       * @format uuid
       */
      client_business_id?: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListAllTeamsData;
  }

  /**
   * No description
   * @tags workspace
   * @name GetTeam
   * @request GET:/api/v1/teams/{team_id}
   * @secure
   */
  export namespace GetTeam {
    export type RequestParams = {
      /**
       * Team identifier
       * @format uuid
       */
      teamId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetTeamData;
  }

  /**
   * No description
   * @tags workspace
   * @name UpdateTeam
   * @request PATCH:/api/v1/teams/{team_id}
   * @secure
   */
  export namespace UpdateTeam {
    export type RequestParams = {
      /**
       * Team identifier
       * @format uuid
       */
      teamId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = UpdateTeamRequest;
    export type RequestHeaders = {};
    export type ResponseBody = UpdateTeamData;
  }

  /**
   * No description
   * @tags workspace
   * @name ListTeamMemberships
   * @request GET:/api/v1/teams/{team_id}/memberships
   * @secure
   */
  export namespace ListTeamMemberships {
    export type RequestParams = {
      /**
       * Team identifier
       * @format uuid
       */
      teamId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListTeamMembershipsData;
  }

  /**
   * No description
   * @tags workspace
   * @name AssignTeamMembership
   * @request POST:/api/v1/teams/{team_id}/memberships
   * @secure
   */
  export namespace AssignTeamMembership {
    export type RequestParams = {
      /**
       * Team identifier
       * @format uuid
       */
      teamId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = AssignTeamMembershipRequest;
    export type RequestHeaders = {};
    export type ResponseBody = AssignTeamMembershipData;
  }
}

export namespace Health {
  /**
   * No description
   * @tags health
   * @name HealthLive
   * @request GET:/health/live
   */
  export namespace HealthLive {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = HealthLiveData;
  }

  /**
   * No description
   * @tags health
   * @name HealthReady
   * @request GET:/health/ready
   */
  export namespace HealthReady {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = HealthReadyData;
  }
}
