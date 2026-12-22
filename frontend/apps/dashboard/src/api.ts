import type {
  AcceptedResponse,
  AcceptInvitationRequest,
  AcceptInvitationResponse,
  AssignSupervisorRequest,
  AssignTeamMembershipRequest,
  ClientBusinessResponse,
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
  MeData,
  MembershipResponse,
  MembershipRole,
  MembershipState,
  RegisterRequest,
  ResendVerificationRequest,
  ResetPasswordRequest,
  StatusResponse,
  SupervisorAssignmentResponse,
  TeamMembershipResponse,
  TeamResponse,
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
