import { render } from '@testing-library/react';
import { createMemoryRouter } from 'react-router';
import { vi } from 'vitest';
import { App } from '../App';
import { appRoutes } from '../router';

export interface RecordedRequest {
  path: string;
  method: string;
  body: unknown;
}

export interface MockApiResponse {
  status: number;
  body: unknown;
}

export type MockHandler = (
  request: RecordedRequest,
) => MockApiResponse | Promise<MockApiResponse> | undefined;

export const ORG_ID = '33333333-3333-4333-8333-333333333333';
export const OWNER_MEMBERSHIP_ID = '22222222-2222-4222-8222-222222222222';
export const SUPPORT_MEMBERSHIP_ID = '44444444-4444-4444-8444-444444444444';
export const SUPERVISOR_MEMBERSHIP_ID = '55555555-5555-4555-8555-555555555555';
export const BUSINESS_ID = '66666666-6666-4666-8666-666666666666';
export const TEAM_ID = '77777777-7777-4777-8777-777777777777';
export const TEAM_MEMBERSHIP_ID = '88888888-8888-4888-8888-888888888888';
export const INVITATION_ID = '99999999-9999-4999-8999-999999999999';

export const OWNER_ACCOUNT = {
  id: '11111111-1111-4111-8111-111111111111',
  email: 'owner@example.com',
  email_verified: true,
};

export const OWNER_MEMBERSHIP_SUMMARY = {
  id: OWNER_MEMBERSHIP_ID,
  organization: { id: ORG_ID, name: 'Northwind Support' },
  role: 'owner',
  state: 'active',
};

export const ALL_PERMISSIONS = [
  'view_workspace',
  'view_client_businesses',
  'manage_client_businesses',
  'view_teams',
  'manage_teams',
  'view_team_memberships',
  'manage_team_memberships',
  'view_memberships',
  'manage_membership_role',
  'manage_membership_state',
  'view_invitations',
  'manage_invitations',
  'manage_supervisor_assignments',
  'accept_invitation',
  'view_channels',
  'manage_channels',
  'view_inbox',
  'view_routing_exceptions',
  'view_operations',
];

export const OWNER_ME: MockApiResponse = {
  status: 200,
  body: {
    account: OWNER_ACCOUNT,
    membership: OWNER_MEMBERSHIP_SUMMARY,
    permissions: ALL_PERMISSIONS,
  },
};

export const unauthorized: MockApiResponse = {
  status: 401,
  body: { error: { code: 'unauthorized', message: 'Authentication required' } },
};

export function fakeResponse(status: number, body: unknown): Response {
  const text = JSON.stringify(body);
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => text,
  } as Response;
}

export function installFetch(handler: MockHandler) {
  const requests: RecordedRequest[] = [];
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const path = typeof input === 'string' ? input : input.toString();
    const method = init?.method ?? 'GET';
    let body: unknown;
    if (typeof init?.body === 'string') {
      body = JSON.parse(init.body);
    }
    const request: RecordedRequest = { path, method, body };
    requests.push(request);
    const response = await handler(request);
    if (response === undefined) {
      throw new Error(`Unexpected fetch: ${method} ${path}`);
    }
    return fakeResponse(response.status, response.body);
  });
  vi.stubGlobal('fetch', fetchMock);
  return { requests, fetchMock };
}

export function renderRoute(path: string) {
  const router = createMemoryRouter(appRoutes, { initialEntries: [path] });
  render(<App router={router} />);
  return { router };
}

export function business(overrides: Record<string, unknown> = {}) {
  return {
    id: BUSINESS_ID,
    organization_id: ORG_ID,
    name: 'Acme',
    timezone: 'Africa/Cairo',
    lifecycle_state: 'active',
    created_at: '2026-12-21T10:00:00Z',
    updated_at: '2026-12-21T10:00:00Z',
    ...overrides,
  };
}

export function team(overrides: Record<string, unknown> = {}) {
  return {
    id: TEAM_ID,
    organization_id: ORG_ID,
    client_business_id: BUSINESS_ID,
    name: 'Support',
    lifecycle_state: 'active',
    created_at: '2026-12-21T10:00:00Z',
    updated_at: '2026-12-21T10:00:00Z',
    ...overrides,
  };
}

export function organizationMember(id: string, email: string, role: string, state = 'active') {
  return {
    id,
    organization_id: ORG_ID,
    user_account_id: `aaaaaaaa-aaaa-4aaa-8aaa-${id.slice(-12)}`,
    email,
    role,
    state,
    updated_at: '2026-12-21T10:00:00Z',
  };
}
