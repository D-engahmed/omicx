import type {
  AcceptedResponse,
  AcceptInvitationRequest,
  AcceptInvitationResponse,
  AssignConversationRequest,
  AssignSupervisorRequest,
  AssignTeamMembershipRequest,
  ChannelConnectionResponse,
  ChannelHealthResponse,
  ClientBusinessResponse,
  ConfigureWebsiteChatRequest,
  ConfigureWhatsAppRequest,
  ConversationDetailResponse,
  ConversationResponse,
  CreateChannelRequest,
  CreateClientBusinessRequest,
  CreateInvitationRequest,
  CreateOrganizationData,
  CreateOrganizationRequest,
  CreateTeamRequest,
  ErrorResponse,
  ForgotPasswordRequest,
  InvitationPreviewResponse,
  InvitationResponse,
  LoginData,
  LoginRequest,
  LogoutData,
  MarkAllReadResponse,
  MeData,
  MembershipResponse,
  MembershipRole,
  MembershipState,
  MessageResponse,
  NotificationListResponse,
  NotificationResponse,
  OperationsLiveResponse,
  OperationsSummaryResponse,
  RealtimeSyncResponse,
  RegisterRequest,
  ResendVerificationRequest,
  ResetPasswordRequest,
  RoutingExceptionResponse,
  SendReplyRequest,
  SetConversationStatusRequest,
  StartVerificationRequest,
  StartVerificationResponse,
  StatusResponse,
  SupervisorAssignmentResponse,
  TeamMembershipResponse,
  TeamResponse,
  TransferConversationRequest,
  UnreadCountResponse,
  UpdateChannelRequest,
  UpdateClientBusinessRequest,
  UpdateMembershipRoleRequest,
  UpdateMembershipStateRequest,
  UpdateTeamRequest,
  VerifyEmailRequest,
} from '@omicx/api-client';
import { API_ROUTES } from '@omicx/api-client';

export class ApiClientError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = 'ApiClientError';
    this.status = status;
    this.code = code;
  }
}

function isErrorResponse(value: unknown): value is ErrorResponse {
  if (typeof value !== 'object' || value === null || !('error' in value)) {
    return false;
  }

  const error = value.error;
  return (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    typeof error.code === 'string' &&
    'message' in error &&
    typeof error.message === 'string'
  );
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('Accept', 'application/json');
  if (init.body !== undefined) {
    headers.set('Content-Type', 'application/json');
  }

  let response: Response;
  try {
    response = await fetch(path, {
      ...init,
      headers,
      credentials: 'same-origin',
    });
  } catch {
    throw new ApiClientError(
      0,
      'network_error',
      'Unable to reach the server. Check your connection and try again.',
    );
  }

  const text = await response.text();
  let payload: unknown = null;
  if (text.length > 0) {
    try {
      payload = JSON.parse(text);
    } catch {
      payload = null;
    }
  }

  if (!response.ok) {
    if (isErrorResponse(payload)) {
      throw new ApiClientError(response.status, payload.error.code, payload.error.message);
    }
    throw new ApiClientError(
      response.status,
      'request_failed',
      'The server could not complete the request. Please try again.',
    );
  }

  return payload as T;
}

function post<T>(path: string, body?: unknown): Promise<T> {
  return request<T>(path, {
    method: 'POST',
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

function send<T>(method: string, path: string, body?: unknown): Promise<T> {
  return request<T>(path, {
    method,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

export function registerAccount(input: RegisterRequest): Promise<AcceptedResponse> {
  return post<AcceptedResponse>(API_ROUTES.register, input);
}

export function verifyEmail(input: VerifyEmailRequest): Promise<StatusResponse> {
  return post<StatusResponse>(API_ROUTES.verifyEmail, input);
}

export function resendVerification(input: ResendVerificationRequest): Promise<AcceptedResponse> {
  return post<AcceptedResponse>(API_ROUTES.resendVerification, input);
}

export function login(input: LoginRequest): Promise<LoginData> {
  return post<LoginData>(API_ROUTES.login, input);
}

export function logout(): Promise<LogoutData> {
  return post<LogoutData>(API_ROUTES.logout);
}

export function getCurrentAccount(): Promise<MeData> {
  return request<MeData>(API_ROUTES.me);
}

export function forgotPassword(input: ForgotPasswordRequest): Promise<AcceptedResponse> {
  return post<AcceptedResponse>(API_ROUTES.forgotPassword, input);
}

export function resetPassword(input: ResetPasswordRequest): Promise<StatusResponse> {
  return post<StatusResponse>(API_ROUTES.resetPassword, input);
}

export function createOrganization(
  input: CreateOrganizationRequest,
): Promise<CreateOrganizationData> {
  return post<CreateOrganizationData>(API_ROUTES.organizations, input);
}

export function listClientBusinesses(): Promise<ClientBusinessResponse[]> {
  return request<ClientBusinessResponse[]>(API_ROUTES.clientBusinesses);
}

export function createClientBusiness(
  input: CreateClientBusinessRequest,
): Promise<ClientBusinessResponse> {
  return post<ClientBusinessResponse>(API_ROUTES.clientBusinesses, input);
}

export function getClientBusiness(id: string): Promise<ClientBusinessResponse> {
  return request<ClientBusinessResponse>(`${API_ROUTES.clientBusinesses}/${id}`);
}

export function updateClientBusiness(
  id: string,
  input: UpdateClientBusinessRequest,
): Promise<ClientBusinessResponse> {
  return send<ClientBusinessResponse>('PATCH', `${API_ROUTES.clientBusinesses}/${id}`, input);
}

export function listTeams(clientBusinessId?: string): Promise<TeamResponse[]> {
  const query = clientBusinessId
    ? `?client_business_id=${encodeURIComponent(clientBusinessId)}`
    : '';
  return request<TeamResponse[]>(`${API_ROUTES.teams}${query}`);
}

export function createTeam(
  clientBusinessId: string,
  input: CreateTeamRequest,
): Promise<TeamResponse> {
  return post<TeamResponse>(`${API_ROUTES.clientBusinesses}/${clientBusinessId}/teams`, input);
}

export function getTeam(id: string): Promise<TeamResponse> {
  return request<TeamResponse>(`${API_ROUTES.teams}/${id}`);
}

export function updateTeam(id: string, input: UpdateTeamRequest): Promise<TeamResponse> {
  return send<TeamResponse>('PATCH', `${API_ROUTES.teams}/${id}`, input);
}

export function listTeamMemberships(teamId: string): Promise<TeamMembershipResponse[]> {
  return request<TeamMembershipResponse[]>(`${API_ROUTES.teams}/${teamId}/memberships`);
}

export function assignTeamMembership(
  teamId: string,
  input: AssignTeamMembershipRequest,
): Promise<TeamMembershipResponse> {
  return post<TeamMembershipResponse>(`${API_ROUTES.teams}/${teamId}/memberships`, input);
}

export function deactivateTeamMembership(id: string): Promise<TeamMembershipResponse> {
  return post<TeamMembershipResponse>(`${API_ROUTES.teamMemberships}/${id}/deactivate`);
}

export function listMemberships(): Promise<MembershipResponse[]> {
  return request<MembershipResponse[]>(API_ROUTES.memberships);
}

export function updateMembershipRole(
  membershipId: string,
  role: MembershipRole,
): Promise<MembershipResponse> {
  const input: UpdateMembershipRoleRequest = { role };
  return send<MembershipResponse>('PATCH', `${API_ROUTES.memberships}/${membershipId}/role`, input);
}

export function updateMembershipState(
  membershipId: string,
  state: MembershipState,
): Promise<MembershipResponse> {
  const input: UpdateMembershipStateRequest = { state };
  return send<MembershipResponse>(
    'PATCH',
    `${API_ROUTES.memberships}/${membershipId}/state`,
    input,
  );
}

export function listInvitations(): Promise<InvitationResponse[]> {
  return request<InvitationResponse[]>(API_ROUTES.invitations);
}

export function createInvitation(input: CreateInvitationRequest): Promise<InvitationResponse> {
  return post<InvitationResponse>(API_ROUTES.invitations, input);
}

export function resendInvitation(id: string): Promise<InvitationResponse> {
  return post<InvitationResponse>(`${API_ROUTES.invitations}/${id}/resend`);
}

export function revokeInvitation(id: string): Promise<InvitationResponse> {
  return post<InvitationResponse>(`${API_ROUTES.invitations}/${id}/revoke`);
}

export function previewInvitation(token: string): Promise<InvitationPreviewResponse> {
  return post<InvitationPreviewResponse>(API_ROUTES.invitationPreview, { token });
}

export function acceptInvitation(
  input: AcceptInvitationRequest,
): Promise<AcceptInvitationResponse> {
  return post<AcceptInvitationResponse>(API_ROUTES.invitationAccept, input);
}

export function listSupervisorAssignments(): Promise<SupervisorAssignmentResponse[]> {
  return request<SupervisorAssignmentResponse[]>(API_ROUTES.supervisorAssignments);
}

export function assignSupervisor(
  input: AssignSupervisorRequest,
): Promise<SupervisorAssignmentResponse> {
  return post<SupervisorAssignmentResponse>(API_ROUTES.supervisorAssignments, input);
}

export function removeSupervisorAssignment(
  membershipId: string,
  clientBusinessId: string,
): Promise<{ status: string }> {
  return send<{ status: string }>(
    'DELETE',
    `${API_ROUTES.supervisorAssignments}/${membershipId}/${clientBusinessId}`,
  );
}

export function listChannels(): Promise<ChannelConnectionResponse[]> {
  return request<ChannelConnectionResponse[]>(API_ROUTES.channels);
}

export function createChannel(input: CreateChannelRequest): Promise<ChannelConnectionResponse> {
  return post<ChannelConnectionResponse>(API_ROUTES.channels, input);
}

export function updateChannel(
  channelId: string,
  input: UpdateChannelRequest,
): Promise<ChannelConnectionResponse> {
  return send<ChannelConnectionResponse>('PATCH', `${API_ROUTES.channels}/${channelId}`, input);
}

export function configureWebsiteChat(
  channelId: string,
  input: ConfigureWebsiteChatRequest,
): Promise<ChannelConnectionResponse> {
  return send<ChannelConnectionResponse>(
    'PUT',
    `${API_ROUTES.channels}/${channelId}/website-chat`,
    input,
  );
}

export function configureWhatsApp(
  channelId: string,
  input: ConfigureWhatsAppRequest,
): Promise<ChannelConnectionResponse> {
  return send<ChannelConnectionResponse>(
    'PUT',
    `${API_ROUTES.channels}/${channelId}/whatsapp`,
    input,
  );
}

export function startChannelVerification(
  channelId: string,
  input: StartVerificationRequest,
): Promise<StartVerificationResponse> {
  return post<StartVerificationResponse>(`${API_ROUTES.channels}/${channelId}/verification`, input);
}

export function activateWebsiteChat(channelId: string): Promise<ChannelConnectionResponse> {
  return post<ChannelConnectionResponse>(`${API_ROUTES.channels}/${channelId}/activate`);
}

export function suspendChannel(
  channelId: string,
  reasonCode: string,
): Promise<ChannelConnectionResponse> {
  return post<ChannelConnectionResponse>(`${API_ROUTES.channels}/${channelId}/suspend`, {
    reason_code: reasonCode,
  });
}

export function resumeChannel(channelId: string): Promise<ChannelConnectionResponse> {
  return post<ChannelConnectionResponse>(`${API_ROUTES.channels}/${channelId}/resume`);
}

export function disconnectChannel(
  channelId: string,
  reasonCode: string,
): Promise<ChannelConnectionResponse> {
  return post<ChannelConnectionResponse>(`${API_ROUTES.channels}/${channelId}/disconnect`, {
    reason_code: reasonCode,
  });
}

export function getChannelHealth(channelId: string): Promise<ChannelHealthResponse> {
  return request<ChannelHealthResponse>(`${API_ROUTES.channels}/${channelId}/health`);
}

export interface ConversationListQuery {
  status?: string;
  channel_type?: string;
  client_business_id?: string;
  team_id?: string;
  limit?: number;
}

export function listConversations(
  query: ConversationListQuery = {},
): Promise<ConversationResponse[]> {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== '') params.set(key, String(value));
  }
  const suffix = params.size > 0 ? `?${params.toString()}` : '';
  return request<ConversationResponse[]>(`${API_ROUTES.conversations}${suffix}`);
}

export function getConversation(conversationId: string): Promise<ConversationDetailResponse> {
  return request<ConversationDetailResponse>(`${API_ROUTES.conversations}/${conversationId}`);
}

export function claimConversation(conversationId: string): Promise<ConversationDetailResponse> {
  return post<ConversationDetailResponse>(`${API_ROUTES.conversations}/${conversationId}/claim`);
}

export function assignConversation(
  conversationId: string,
  input: AssignConversationRequest,
): Promise<ConversationDetailResponse> {
  return post<ConversationDetailResponse>(
    `${API_ROUTES.conversations}/${conversationId}/assign`,
    input,
  );
}

export function returnConversationToQueue(
  conversationId: string,
): Promise<ConversationDetailResponse> {
  return post<ConversationDetailResponse>(
    `${API_ROUTES.conversations}/${conversationId}/return-to-queue`,
  );
}

export function transferConversation(
  conversationId: string,
  input: TransferConversationRequest,
): Promise<ConversationDetailResponse> {
  return post<ConversationDetailResponse>(
    `${API_ROUTES.conversations}/${conversationId}/transfer`,
    input,
  );
}

export function setConversationStatus(
  conversationId: string,
  input: SetConversationStatusRequest,
): Promise<ConversationDetailResponse> {
  return send<ConversationDetailResponse>(
    'PATCH',
    `${API_ROUTES.conversations}/${conversationId}/status`,
    input,
  );
}

export function sendConversationReply(
  conversationId: string,
  input: SendReplyRequest,
): Promise<MessageResponse> {
  return post<MessageResponse>(`${API_ROUTES.conversations}/${conversationId}/messages`, input);
}

export function retryOutboundMessage(
  conversationId: string,
  messageId: string,
): Promise<MessageResponse> {
  return post<MessageResponse>(
    `${API_ROUTES.conversations}/${conversationId}/messages/${messageId}/retry`,
  );
}

export function skipOutboundMessage(
  conversationId: string,
  messageId: string,
): Promise<MessageResponse> {
  return post<MessageResponse>(
    `${API_ROUTES.conversations}/${conversationId}/messages/${messageId}/skip`,
  );
}

export function listRoutingExceptions(): Promise<RoutingExceptionResponse[]> {
  return request<RoutingExceptionResponse[]>(API_ROUTES.routingExceptions);
}

export function getOperationsLive(): Promise<OperationsLiveResponse> {
  return request<OperationsLiveResponse>(API_ROUTES.operationsLive);
}

export interface OperationsSummaryQuery {
  from: string;
  to: string;
}

export function getOperationsSummary(
  query: OperationsSummaryQuery,
): Promise<OperationsSummaryResponse> {
  const params = new URLSearchParams({ from: query.from, to: query.to });
  return request<OperationsSummaryResponse>(`${API_ROUTES.operationsSummary}?${params.toString()}`);
}

export interface NotificationListQuery {
  limit?: number;
  unread_only?: boolean;
  before_notification_id?: string;
}

export function listNotifications(
  query: NotificationListQuery = {},
): Promise<NotificationListResponse> {
  const params = new URLSearchParams();
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  if (query.unread_only !== undefined) params.set('unread_only', String(query.unread_only));
  if (query.before_notification_id !== undefined) {
    params.set('before_notification_id', query.before_notification_id);
  }
  const suffix = params.size > 0 ? `?${params.toString()}` : '';
  return request<NotificationListResponse>(`${API_ROUTES.notifications}${suffix}`);
}

export function getUnreadNotificationCount(): Promise<UnreadCountResponse> {
  return request<UnreadCountResponse>(API_ROUTES.notificationsUnreadCount);
}

export function markNotificationRead(notificationId: string): Promise<NotificationResponse> {
  return post<NotificationResponse>(
    `${API_ROUTES.notifications}/${encodeURIComponent(notificationId)}/read`,
  );
}

export function markAllNotificationsRead(): Promise<MarkAllReadResponse> {
  return post<MarkAllReadResponse>(API_ROUTES.notificationsReadAll);
}

export interface RealtimeEventsQuery {
  after_sequence?: number;
  limit?: number;
}

export function listRealtimeEvents(query: RealtimeEventsQuery = {}): Promise<RealtimeSyncResponse> {
  const params = new URLSearchParams();
  if (query.after_sequence !== undefined) {
    params.set('after_sequence', String(query.after_sequence));
  }
  if (query.limit !== undefined) params.set('limit', String(query.limit));
  const suffix = params.size > 0 ? `?${params.toString()}` : '';
  return request<RealtimeSyncResponse>(`${API_ROUTES.realtimeEvents}${suffix}`);
}
