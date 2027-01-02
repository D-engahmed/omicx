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
  ViewChannels = "view_channels",
  ManageChannels = "manage_channels",
  ViewInbox = "view_inbox",
  ViewRoutingExceptions = "view_routing_exceptions",
  ViewOperations = "view_operations",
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

export interface ActivationTestResponse {
  channel_type: string;
  code_received_at?: string | null;
  completed_at?: string | null;
  created_at: string;
  expires_at: string;
  failure_code?: string | null;
  /** @format uuid */
  id: string;
  status: string;
  test_recipient_phone?: string | null;
}

export interface AgentWorkloadResponse {
  /** @format uuid */
  client_business_id: string;
  client_business_name: string;
  email: string;
  /** @format uuid */
  membership_id: string;
  /** @format int64 */
  open_count: number;
  /** @format int64 */
  pending_count: number;
  role: string;
  /** @format int64 */
  total_count: number;
}

export interface AssignConversationRequest {
  /** @format uuid */
  membership_id: string;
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

export interface ChannelConnectionResponse {
  activated_at?: string | null;
  allowed_origins: string[];
  channel_type: string;
  /** @format uuid */
  client_business_id: string;
  created_at: string;
  /** @format uuid */
  default_team_id: string;
  disconnected_at?: string | null;
  display_name: string;
  has_credentials: boolean;
  health_issues: string[];
  health_state: string;
  /** @format uuid */
  id: string;
  latest_activation_test?: ActivationTestResponse | null;
  lifecycle_state: string;
  /** @format uuid */
  organization_id: string;
  /** @format uuid */
  public_id?: string | null;
  suspended_at?: string | null;
  updated_at: string;
  whatsapp_phone_number_id?: string | null;
  whatsapp_waba_id?: string | null;
  widget_display_name?: string | null;
  widget_logo_url?: string | null;
  widget_primary_color?: string | null;
  widget_welcome_message?: string | null;
}

export interface ChannelHealthResponse {
  /** @format uuid */
  channel_id: string;
  channel_type: string;
  checked_at: string;
  has_credentials: boolean;
  health_state: string;
  issues: string[];
  lifecycle_state: string;
}

export interface ChannelReasonRequest {
  reason_code: string;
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

export interface ClientBusinessSummaryResponse {
  agent_workload: AgentWorkloadResponse[];
  /** @format int64 */
  answered_conversation_count: number;
  /** @format double */
  average_first_response_time_seconds?: number | null;
  /** @format uuid */
  client_business_id: string;
  client_business_name: string;
  /** @format int64 */
  conversation_count: number;
  /** @format int64 */
  delayed_conversation_count: number;
  lifecycle_state: string;
  period_end: string;
  period_start: string;
  timezone: string;
  /** @format int64 */
  unanswered_conversation_count: number;
}

export interface ConfigureWebsiteChatRequest {
  allowed_origins: string[];
  logo_url?: string | null;
  primary_color: string;
  welcome_message: string;
  widget_display_name: string;
}

export interface ConfigureWhatsAppRequest {
  access_token: string;
  phone_number_id: string;
  waba_id: string;
}

export interface ConversationDetailResponse {
  attempts: OutboundAttemptResponse[];
  conversation: ConversationResponse;
  eligible_handlers: EligibleHandlerResponse[];
  messages: MessageResponse[];
  transferable_teams: TransferableTeamResponse[];
}

export interface ConversationResponse {
  /** @format uuid */
  assigned_membership_id?: string | null;
  assigned_to_email?: string | null;
  /** @format uuid */
  channel_connection_id: string;
  channel_display_name: string;
  channel_lifecycle_state: string;
  channel_type: string;
  /** @format uuid */
  client_business_id: string;
  created_at: string;
  /** @format uuid */
  id: string;
  is_activation_test: boolean;
  last_inbound_at?: string | null;
  last_message_at?: string | null;
  last_message_body?: string | null;
  last_message_direction?: string | null;
  /** @format uuid */
  organization_id: string;
  participant_detail?: string | null;
  participant_type: string;
  resolved_at?: string | null;
  status: string;
  /** @format uuid */
  team_id: string;
  team_name: string;
  updated_at: string;
  /** @format int64 */
  version: number;
  whatsapp_reply_window_expires_at?: string | null;
  whatsapp_window_open: boolean;
}

export interface CreateChannelRequest {
  channel_type: string;
  /** @format uuid */
  client_business_id: string;
  /** @format uuid */
  default_team_id: string;
  display_name: string;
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

export interface EligibleHandlerResponse {
  email: string;
  /** @format uuid */
  membership_id: string;
  role: string;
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

export interface MarkAllReadResponse {
  /** @format int64 */
  unread_count: number;
  /** @format int64 */
  updated: number;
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

export interface MessageResponse {
  accepted_at?: string | null;
  /** @format int32 */
  attempt_count: number;
  author_email?: string | null;
  author_type: string;
  body: string;
  can_retry: boolean;
  can_skip: boolean;
  /** @format uuid */
  conversation_id: string;
  created_at: string;
  delivered_at?: string | null;
  delivery_status?: string | null;
  delivery_unknown_at?: string | null;
  direction: string;
  failed_at?: string | null;
  /** @format uuid */
  id: string;
  last_error_code?: string | null;
  provider_message_id?: string | null;
  queue_release_reason?: string | null;
  queue_released_at?: string | null;
  queued_at?: string | null;
  read_at?: string | null;
  sent_at?: string | null;
  updated_at: string;
}

export interface NotificationListResponse {
  notifications: NotificationResponse[];
  /** @format int64 */
  unread_count: number;
}

export interface NotificationResponse {
  created_at: string;
  /** @format uuid */
  entity_id: string;
  entity_type: string;
  /** @format uuid */
  id: string;
  is_read: boolean;
  metadata: any;
  notification_type: string;
  read_at?: string | null;
}

export interface OperationsConversationResponse {
  /** @format uuid */
  assigned_membership_id?: string | null;
  assigned_to_email?: string | null;
  channel_type: string;
  /** @format uuid */
  client_business_id: string;
  client_business_name: string;
  client_business_timezone: string;
  /** @format uuid */
  conversation_id: string;
  created_at: string;
  delayed_unanswered: boolean;
  delayed_unassigned: boolean;
  is_delayed: boolean;
  is_unassigned: boolean;
  latest_qualifying_inbound_at?: string | null;
  /** @format uuid */
  team_id: string;
  team_name: string;
  unassigned_since?: string | null;
}

export interface OperationsLiveResponse {
  agent_workload: AgentWorkloadResponse[];
  delayed_conversations: OperationsConversationResponse[];
  generated_at: string;
  queues: OperationsQueueResponse[];
  truncated: boolean;
  unassigned_conversations: OperationsConversationResponse[];
}

export interface OperationsPeriodResponse {
  from: string;
  to: string;
}

export interface OperationsQueueResponse {
  /** @format uuid */
  client_business_id: string;
  client_business_name: string;
  client_business_timezone: string;
  /** @format int64 */
  delayed_open_count: number;
  /** @format int64 */
  open_count: number;
  /** @format int64 */
  pending_count: number;
  /** @format uuid */
  team_id: string;
  team_name: string;
  /** @format int64 */
  unassigned_open_count: number;
}

export interface OperationsSummaryResponse {
  client_businesses: ClientBusinessSummaryResponse[];
  generated_at: string;
  period: OperationsPeriodResponse;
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

export interface OutboundAttemptResponse {
  /** @format int32 */
  attempt_no: number;
  error_code?: string | null;
  finished_at?: string | null;
  /** @format uuid */
  id: string;
  /** @format uuid */
  message_id: string;
  provider_accepted_at?: string | null;
  provider_message_id?: string | null;
  started_at: string;
  state: string;
  updated_at: string;
}

export interface PatchMembershipRequest {
  role?: MembershipRole | null;
  state?: MembershipState | null;
}

export interface PreviewInvitationRequest {
  token: string;
}

export interface PublicWidgetBootstrapResponse {
  allowed_origins: string[];
  display_name?: string | null;
  lifecycle_state: string;
  logo_url?: string | null;
  primary_color?: string | null;
  /** @format uuid */
  public_id: string;
  reason?: string | null;
  status: string;
  welcome_message?: string | null;
}

export interface PublicWidgetMessage {
  author_type: string;
  body: string;
  created_at: string;
  delivery_status?: string | null;
  direction: string;
  /** @format uuid */
  id: string;
}

export interface PublicWidgetMessagesResponse {
  /** @format uuid */
  conversation_id?: string | null;
  conversation_status?: string | null;
  is_activation_test: boolean;
  messages: PublicWidgetMessage[];
}

export interface PublicWidgetSendMessageRequest {
  body: string;
}

export interface PublicWidgetSendMessageResponse {
  /** @format uuid */
  conversation_id: string;
  conversation_status: string;
  is_activation_test: boolean;
  message: PublicWidgetMessage;
}

export interface PublicWidgetSessionRequest {
  visitor_token?: string | null;
}

export interface PublicWidgetSessionResponse {
  /** @format uuid */
  conversation_id?: string | null;
  conversation_status?: string | null;
  created: boolean;
  expires_at: string;
  is_activation_test: boolean;
  is_test: boolean;
  visitor_token?: string | null;
}

export interface ReadinessChecks {
  cache: string;
  database: string;
}

export interface ReadyResponse {
  checks: ReadinessChecks;
  status: string;
}

export interface RealtimeEventResponse {
  created_at: string;
  /** @format uuid */
  entity_id: string;
  entity_type: string;
  /** @format int64 */
  entity_version?: number | null;
  /** @format uuid */
  event_id: string;
  event_type: string;
  /** @format uuid */
  organization_id: string;
  payload: any;
  /** @format int64 */
  sequence: number;
}

export interface RealtimeHealthResponse {
  /**
   * @format int64
   * @min 0
   */
  active_connections: number;
  durable_store: string;
  /** @format int64 */
  oldest_pending_seconds: number;
  /** @format int64 */
  pending_wakeups: number;
  /**
   * @format int64
   * @min 0
   */
  total_connections_opened: number;
  wake_transport: string;
}

export interface RealtimeSyncResponse {
  events: RealtimeEventResponse[];
  has_more: boolean;
  /** @format int64 */
  high_watermark: number;
  resync_required: boolean;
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

export interface RoutingExceptionResponse {
  /** @format uuid */
  channel_connection_id?: string | null;
  /** @format uuid */
  client_business_id?: string | null;
  created_at: string;
  diagnostic: string;
  /** @format uuid */
  event_id?: string | null;
  /** @format uuid */
  id: string;
  /** @format uuid */
  organization_id?: string | null;
  payload_purge_after: string;
  reason_code: string;
}

export interface SendReplyRequest {
  body: string;
}

export interface SetConversationStatusRequest {
  status: string;
}

export interface StartVerificationRequest {
  test_recipient_phone?: string | null;
}

export interface StartVerificationResponse {
  activation_code?: string | null;
  /** @format uuid */
  activation_test_id: string;
  channel_type: string;
  expires_at: string;
  lifecycle_state: string;
  test_recipient_phone?: string | null;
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

export interface TransferConversationRequest {
  /** @format uuid */
  team_id: string;
}

export interface TransferableTeamResponse {
  /** @format uuid */
  id: string;
  name: string;
}

export interface UnreadCountResponse {
  /** @format int64 */
  unread_count: number;
}

export interface UpdateChannelRequest {
  /** @format uuid */
  default_team_id: string;
  display_name: string;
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

export interface WebhookAckResponse {
  /**
   * @format int32
   * @min 0
   */
  duplicates: number;
  /**
   * @format int32
   * @min 0
   */
  processed: number;
  /**
   * @format int32
   * @min 0
   */
  routing_exceptions: number;
  status: string;
}

export interface WebsiteChatRealtimeEventResponse {
  /** @format uuid */
  conversation_id: string;
  /** @format uuid */
  message_id: string;
}

export interface WebsiteChatRealtimeTicketResponse {
  expires_at: string;
  ticket: string;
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

export type ListChannelsData = ChannelConnectionResponse[];

export type ListChannelsError = ErrorResponse;

export type CreateChannelData = ChannelConnectionResponse;

export type CreateChannelError = ErrorResponse;

export type GetChannelData = ChannelConnectionResponse;

export type GetChannelError = ErrorResponse;

export type UpdateChannelData = ChannelConnectionResponse;

export type UpdateChannelError = ErrorResponse;

export type ActivateWebsiteChatData = ChannelConnectionResponse;

export type ActivateWebsiteChatError = ErrorResponse;

export type DisconnectChannelData = ChannelConnectionResponse;

export type DisconnectChannelError = ErrorResponse;

export type ChannelHealthData = ChannelHealthResponse;

export type ChannelHealthError = ErrorResponse;

export type ResumeChannelData = ChannelConnectionResponse;

export type ResumeChannelError = ErrorResponse;

export type SuspendChannelData = ChannelConnectionResponse;

export type SuspendChannelError = ErrorResponse;

export type StartVerificationData = StartVerificationResponse;

export type StartVerificationError = ErrorResponse;

export type ConfigureWebsiteChatData = ChannelConnectionResponse;

export type ConfigureWebsiteChatError = ErrorResponse;

export type ConfigureWhatsappData = ChannelConnectionResponse;

export type ConfigureWhatsappError = ErrorResponse;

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

export type ListConversationsData = ConversationResponse[];

export type ListConversationsError = ErrorResponse;

export type GetConversationData = ConversationDetailResponse;

export type GetConversationError = ErrorResponse;

export type AssignConversationData = ConversationResponse;

export type AssignConversationError = ErrorResponse;

export type ClaimConversationData = ConversationResponse;

export type ClaimConversationError = ErrorResponse;

export type ListConversationMessagesData = MessageResponse[];

export type ListConversationMessagesError = ErrorResponse;

export type SendConversationReplyData = MessageResponse;

export type SendConversationReplyError = ErrorResponse;

export type RetryOutboundMessageData = MessageResponse;

export type RetryOutboundMessageError = ErrorResponse;

export type SkipOutboundMessageData = MessageResponse;

export type SkipOutboundMessageError = ErrorResponse;

export type ReturnConversationToQueueData = ConversationResponse;

export type ReturnConversationToQueueError = ErrorResponse;

export type SetConversationStatusData = ConversationResponse;

export type SetConversationStatusError = ErrorResponse;

export type TransferConversationData = ConversationResponse;

export type TransferConversationError = ErrorResponse;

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

export type ListNotificationsData = NotificationListResponse;

export type ListNotificationsError = ErrorResponse;

export type MarkAllNotificationsReadData = MarkAllReadResponse;

export type MarkAllNotificationsReadError = ErrorResponse;

export type NotificationUnreadCountData = UnreadCountResponse;

export type NotificationUnreadCountError = ErrorResponse;

export type MarkNotificationReadData = NotificationResponse;

export type MarkNotificationReadError = ErrorResponse;

export type GetLiveOperationsData = OperationsLiveResponse;

export type GetLiveOperationsError = ErrorResponse;

export type GetOperationsSummaryData = OperationsSummaryResponse;

export type GetOperationsSummaryError = ErrorResponse;

export type CreateOrganizationData = OrganizationBootstrapResponse;

export type CreateOrganizationError = ErrorResponse;

export type VisitorRealtimeWsError = ErrorResponse;

export type PublicWidgetBootstrapData = PublicWidgetBootstrapResponse;

export type PublicWidgetBootstrapError = ErrorResponse;

export type PublicWidgetMessagesData = PublicWidgetMessagesResponse;

export type PublicWidgetMessagesError = ErrorResponse;

export type PublicWidgetSendMessageData = PublicWidgetSendMessageResponse;

export type PublicWidgetSendMessageError = ErrorResponse;

export type PublicWidgetRealtimeTicketData = WebsiteChatRealtimeTicketResponse;

export type PublicWidgetRealtimeTicketError = ErrorResponse;

export type PublicWidgetSessionData = PublicWidgetSessionResponse;

export type PublicWidgetSessionError = ErrorResponse;

export type GetRealtimeEventsData = RealtimeSyncResponse;

export type GetRealtimeEventsError = ErrorResponse;

export type RealtimeHealthData = RealtimeHealthResponse;

export type RealtimeHealthError = ErrorResponse;

export type StaffRealtimeWsError = ErrorResponse;

export type ListRoutingExceptionsData = RoutingExceptionResponse[];

export type ListRoutingExceptionsError = ErrorResponse;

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

export type VerifyWhatsappWebhookData = any;

export type VerifyWhatsappWebhookError = ErrorResponse;

export type ReceiveWhatsappWebhookData = WebhookAckResponse;

export type ReceiveWhatsappWebhookError = ErrorResponse;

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
   * @tags channels
   * @name ListChannels
   * @request GET:/api/v1/channels
   * @secure
   */
  export namespace ListChannels {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListChannelsData;
  }

  /**
   * No description
   * @tags channels
   * @name CreateChannel
   * @request POST:/api/v1/channels
   * @secure
   */
  export namespace CreateChannel {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = CreateChannelRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name GetChannel
   * @request GET:/api/v1/channels/{channel_id}
   * @secure
   */
  export namespace GetChannel {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name UpdateChannel
   * @request PATCH:/api/v1/channels/{channel_id}
   * @secure
   */
  export namespace UpdateChannel {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = UpdateChannelRequest;
    export type RequestHeaders = {};
    export type ResponseBody = UpdateChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name ActivateWebsiteChat
   * @request POST:/api/v1/channels/{channel_id}/activate
   * @secure
   */
  export namespace ActivateWebsiteChat {
    export type RequestParams = {
      /**
       * Website Chat Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ActivateWebsiteChatData;
  }

  /**
   * No description
   * @tags channels
   * @name DisconnectChannel
   * @request POST:/api/v1/channels/{channel_id}/disconnect
   * @secure
   */
  export namespace DisconnectChannel {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = ChannelReasonRequest;
    export type RequestHeaders = {};
    export type ResponseBody = DisconnectChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name ChannelHealth
   * @request GET:/api/v1/channels/{channel_id}/health
   * @secure
   */
  export namespace ChannelHealth {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ChannelHealthData;
  }

  /**
   * No description
   * @tags channels
   * @name ResumeChannel
   * @request POST:/api/v1/channels/{channel_id}/resume
   * @secure
   */
  export namespace ResumeChannel {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ResumeChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name SuspendChannel
   * @request POST:/api/v1/channels/{channel_id}/suspend
   * @secure
   */
  export namespace SuspendChannel {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = ChannelReasonRequest;
    export type RequestHeaders = {};
    export type ResponseBody = SuspendChannelData;
  }

  /**
   * No description
   * @tags channels
   * @name StartVerification
   * @request POST:/api/v1/channels/{channel_id}/verification
   * @secure
   */
  export namespace StartVerification {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = StartVerificationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = StartVerificationData;
  }

  /**
   * No description
   * @tags channels
   * @name ConfigureWebsiteChat
   * @request PUT:/api/v1/channels/{channel_id}/website-chat
   * @secure
   */
  export namespace ConfigureWebsiteChat {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = ConfigureWebsiteChatRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ConfigureWebsiteChatData;
  }

  /**
   * No description
   * @tags channels
   * @name ConfigureWhatsapp
   * @request PUT:/api/v1/channels/{channel_id}/whatsapp
   * @secure
   */
  export namespace ConfigureWhatsapp {
    export type RequestParams = {
      /**
       * Channel Connection identifier
       * @format uuid
       */
      channelId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = ConfigureWhatsAppRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ConfigureWhatsappData;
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
   * @tags conversations
   * @name ListConversations
   * @request GET:/api/v1/conversations
   * @secure
   */
  export namespace ListConversations {
    export type RequestParams = {};
    export type RequestQuery = {
      /** Filter by open, pending, or resolved */
      status?: string;
      /** Filter by whatsapp or website_chat */
      channel_type?: string;
      /**
       * Filter by Channel Connection
       * @format uuid
       */
      channel_connection_id?: string;
      /**
       * Filter by Team
       * @format uuid
       */
      team_id?: string;
      /**
       * Filter by Client Business
       * @format uuid
       */
      client_business_id?: string;
      /** Filter by assigned, unassigned, or mine */
      assignment?: string;
      /**
       * Maximum results (1-200, default 100)
       * @format int64
       */
      limit?: number;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListConversationsData;
  }

  /**
   * No description
   * @tags conversations
   * @name GetConversation
   * @request GET:/api/v1/conversations/{conversation_id}
   * @secure
   */
  export namespace GetConversation {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetConversationData;
  }

  /**
   * No description
   * @tags conversations
   * @name AssignConversation
   * @request POST:/api/v1/conversations/{conversation_id}/assign
   * @secure
   */
  export namespace AssignConversation {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = AssignConversationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = AssignConversationData;
  }

  /**
   * No description
   * @tags conversations
   * @name ClaimConversation
   * @request POST:/api/v1/conversations/{conversation_id}/claim
   * @secure
   */
  export namespace ClaimConversation {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ClaimConversationData;
  }

  /**
   * No description
   * @tags conversations
   * @name ListConversationMessages
   * @request GET:/api/v1/conversations/{conversation_id}/messages
   * @secure
   */
  export namespace ListConversationMessages {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListConversationMessagesData;
  }

  /**
   * No description
   * @tags conversations
   * @name SendConversationReply
   * @request POST:/api/v1/conversations/{conversation_id}/messages
   * @secure
   */
  export namespace SendConversationReply {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = SendReplyRequest;
    export type RequestHeaders = {};
    export type ResponseBody = SendConversationReplyData;
  }

  /**
   * No description
   * @tags conversations
   * @name RetryOutboundMessage
   * @request POST:/api/v1/conversations/{conversation_id}/messages/{message_id}/retry
   * @secure
   */
  export namespace RetryOutboundMessage {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
      /**
       * Failed or Delivery Unknown outbound message identifier
       * @format uuid
       */
      messageId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = RetryOutboundMessageData;
  }

  /**
   * No description
   * @tags conversations
   * @name SkipOutboundMessage
   * @request POST:/api/v1/conversations/{conversation_id}/messages/{message_id}/skip
   * @secure
   */
  export namespace SkipOutboundMessage {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
      /**
       * Failed or Delivery Unknown outbound message identifier
       * @format uuid
       */
      messageId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = SkipOutboundMessageData;
  }

  /**
   * No description
   * @tags conversations
   * @name ReturnConversationToQueue
   * @request POST:/api/v1/conversations/{conversation_id}/return-to-queue
   * @secure
   */
  export namespace ReturnConversationToQueue {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ReturnConversationToQueueData;
  }

  /**
   * No description
   * @tags conversations
   * @name SetConversationStatus
   * @request PATCH:/api/v1/conversations/{conversation_id}/status
   * @secure
   */
  export namespace SetConversationStatus {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = SetConversationStatusRequest;
    export type RequestHeaders = {};
    export type ResponseBody = SetConversationStatusData;
  }

  /**
   * No description
   * @tags conversations
   * @name TransferConversation
   * @request POST:/api/v1/conversations/{conversation_id}/transfer
   * @secure
   */
  export namespace TransferConversation {
    export type RequestParams = {
      /**
       * Conversation identifier
       * @format uuid
       */
      conversationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = TransferConversationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = TransferConversationData;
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
   * @tags notifications
   * @name ListNotifications
   * @request GET:/api/v1/notifications
   * @secure
   */
  export namespace ListNotifications {
    export type RequestParams = {};
    export type RequestQuery = {
      /**
       * Page size between 1 and 200, default 100
       * @format int64
       */
      limit?: number;
      /** Return only unread Notifications */
      unread_only?: boolean;
      /**
       * Keyset pagination cursor
       * @format uuid
       */
      before_notification_id?: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListNotificationsData;
  }

  /**
   * No description
   * @tags notifications
   * @name MarkAllNotificationsRead
   * @request POST:/api/v1/notifications/read-all
   * @secure
   */
  export namespace MarkAllNotificationsRead {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = MarkAllNotificationsReadData;
  }

  /**
   * No description
   * @tags notifications
   * @name NotificationUnreadCount
   * @request GET:/api/v1/notifications/unread-count
   * @secure
   */
  export namespace NotificationUnreadCount {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = NotificationUnreadCountData;
  }

  /**
   * No description
   * @tags notifications
   * @name MarkNotificationRead
   * @request POST:/api/v1/notifications/{notification_id}/read
   * @secure
   */
  export namespace MarkNotificationRead {
    export type RequestParams = {
      /**
       * Notification identifier
       * @format uuid
       */
      notificationId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = MarkNotificationReadData;
  }

  /**
   * No description
   * @tags operations
   * @name GetLiveOperations
   * @request GET:/api/v1/operations/live
   * @secure
   */
  export namespace GetLiveOperations {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetLiveOperationsData;
  }

  /**
   * No description
   * @tags operations
   * @name GetOperationsSummary
   * @request GET:/api/v1/operations/summary
   * @secure
   */
  export namespace GetOperationsSummary {
    export type RequestParams = {};
    export type RequestQuery = {
      /** Inclusive start date as YYYY-MM-DD, interpreted in each Client Business's IANA timezone */
      from: string;
      /** Inclusive end date as YYYY-MM-DD, interpreted in each Client Business's IANA timezone; the range may not exceed 366 days */
      to: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetOperationsSummaryData;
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
   * @tags public-website-chat
   * @name VisitorRealtimeWs
   * @request GET:/api/v1/public/website-chat/realtime
   */
  export namespace VisitorRealtimeWs {
    export type RequestParams = {};
    export type RequestQuery = {
      /** Short-lived single-use Visitor WebSocket ticket */
      ticket: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = any;
  }

  /**
   * No description
   * @tags public-website-chat
   * @name PublicWidgetBootstrap
   * @request GET:/api/v1/public/website-chat/{public_id}/bootstrap
   */
  export namespace PublicWidgetBootstrap {
    export type RequestParams = {
      /**
       * Public Website Chat connection identifier
       * @format uuid
       */
      publicId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {
      /** Top-level host page origin */
      "X-OMICX-Host-Origin": string;
    };
    export type ResponseBody = PublicWidgetBootstrapData;
  }

  /**
   * No description
   * @tags public-website-chat
   * @name PublicWidgetMessages
   * @request GET:/api/v1/public/website-chat/{public_id}/messages
   */
  export namespace PublicWidgetMessages {
    export type RequestParams = {
      /**
       * Public Website Chat connection identifier
       * @format uuid
       */
      publicId: string;
    };
    export type RequestQuery = {
      /**
       * Return messages after this message cursor
       * @format uuid
       */
      after_message_id?: string;
    };
    export type RequestBody = never;
    export type RequestHeaders = {
      /** Top-level host page origin */
      "X-OMICX-Host-Origin": string;
      /** Opaque Visitor Token */
      "X-OMICX-Visitor-Token": string;
    };
    export type ResponseBody = PublicWidgetMessagesData;
  }

  /**
   * No description
   * @tags public-website-chat
   * @name PublicWidgetSendMessage
   * @request POST:/api/v1/public/website-chat/{public_id}/messages
   */
  export namespace PublicWidgetSendMessage {
    export type RequestParams = {
      /**
       * Public Website Chat connection identifier
       * @format uuid
       */
      publicId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = PublicWidgetSendMessageRequest;
    export type RequestHeaders = {
      /** Top-level host page origin */
      "X-OMICX-Host-Origin": string;
      /** Opaque Visitor Token */
      "X-OMICX-Visitor-Token": string;
    };
    export type ResponseBody = PublicWidgetSendMessageData;
  }

  /**
   * No description
   * @tags public-website-chat
   * @name PublicWidgetRealtimeTicket
   * @request POST:/api/v1/public/website-chat/{public_id}/realtime-ticket
   */
  export namespace PublicWidgetRealtimeTicket {
    export type RequestParams = {
      /**
       * Public Website Chat connection identifier
       * @format uuid
       */
      publicId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {
      /** Top-level host page origin */
      "X-OMICX-Host-Origin": string;
      /** Opaque Visitor Token */
      "X-OMICX-Visitor-Token": string;
    };
    export type ResponseBody = PublicWidgetRealtimeTicketData;
  }

  /**
   * No description
   * @tags public-website-chat
   * @name PublicWidgetSession
   * @request POST:/api/v1/public/website-chat/{public_id}/session
   */
  export namespace PublicWidgetSession {
    export type RequestParams = {
      /**
       * Public Website Chat connection identifier
       * @format uuid
       */
      publicId: string;
    };
    export type RequestQuery = {};
    export type RequestBody = PublicWidgetSessionRequest;
    export type RequestHeaders = {
      /** Top-level host page origin */
      "X-OMICX-Host-Origin": string;
    };
    export type ResponseBody = PublicWidgetSessionData;
  }

  /**
   * No description
   * @tags realtime
   * @name GetRealtimeEvents
   * @request GET:/api/v1/realtime/events
   * @secure
   */
  export namespace GetRealtimeEvents {
    export type RequestParams = {};
    export type RequestQuery = {
      /**
       * Last processed per-Membership sequence; omit for resync_required
       * @format int64
       */
      after_sequence?: number;
      /**
       * Maximum events (1-200, default 100)
       * @format int64
       */
      limit?: number;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = GetRealtimeEventsData;
  }

  /**
   * No description
   * @tags realtime
   * @name RealtimeHealth
   * @request GET:/api/v1/realtime/health
   * @secure
   */
  export namespace RealtimeHealth {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = RealtimeHealthData;
  }

  /**
   * No description
   * @tags realtime
   * @name StaffRealtimeWs
   * @request GET:/api/v1/realtime/ws
   * @secure
   */
  export namespace StaffRealtimeWs {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = any;
  }

  /**
   * No description
   * @tags conversations
   * @name ListRoutingExceptions
   * @request GET:/api/v1/routing-exceptions
   * @secure
   */
  export namespace ListRoutingExceptions {
    export type RequestParams = {};
    export type RequestQuery = {
      /**
       * Maximum results (1-200, default 100)
       * @format int64
       */
      limit?: number;
    };
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = ListRoutingExceptionsData;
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

  /**
   * @description Meta WhatsApp Cloud API webhook verification handshake (hub.mode, hub.verify_token, hub.challenge).
   * @tags webhooks
   * @name VerifyWhatsappWebhook
   * @request GET:/api/v1/webhooks/whatsapp
   */
  export namespace VerifyWhatsappWebhook {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = VerifyWhatsappWebhookData;
  }

  /**
   * @description Receives signed Meta WhatsApp Cloud API webhook events. Signature verification uses X-Hub-Signature-256 over the raw request body; events are durably persisted before acknowledgement.
   * @tags webhooks
   * @name ReceiveWhatsappWebhook
   * @request POST:/api/v1/webhooks/whatsapp
   */
  export namespace ReceiveWhatsappWebhook {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = string;
    export type RequestHeaders = {
      /** Meta HMAC-SHA256 signature */
      "X-Hub-Signature-256": string;
    };
    export type ResponseBody = ReceiveWhatsappWebhookData;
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
