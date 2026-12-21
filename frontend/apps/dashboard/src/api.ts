import type {
  AcceptedResponse,
  CreateOrganizationData,
  CreateOrganizationRequest,
  ErrorResponse,
  ForgotPasswordRequest,
  LoginData,
  LoginRequest,
  LogoutData,
  MeData,
  RegisterRequest,
  ResendVerificationRequest,
  ResetPasswordRequest,
  StatusResponse,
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
