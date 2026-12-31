import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { StrictMode, useState } from 'react';
import { createMemoryRouter } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import { AuthProvider, useAuth } from './auth';
import { appRoutes } from './router';

interface RecordedRequest {
  path: string;
  method: string;
  body: unknown;
  credentials: RequestCredentials | undefined;
}

interface MockApiResponse {
  status: number;
  body: unknown;
}

type MockHandler = (
  request: RecordedRequest,
) => MockApiResponse | 'network-error' | Promise<MockApiResponse> | undefined;

function fakeResponse(status: number, body: unknown): Response {
  const text = JSON.stringify(body);
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => text,
  } as Response;
}

function installFetch(handler: MockHandler) {
  const requests: RecordedRequest[] = [];
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const path = typeof input === 'string' ? input : input.toString();
    const method = init?.method ?? 'GET';
    let body: unknown;
    if (typeof init?.body === 'string') {
      body = JSON.parse(init.body);
    }
    const request: RecordedRequest = {
      path,
      method,
      body,
      credentials: init?.credentials,
    };
    requests.push(request);
    const response = await handler(request);
    if (response === undefined) {
      throw new Error(`Unexpected fetch: ${method} ${path}`);
    }
    if (response === 'network-error') {
      throw new TypeError('Failed to fetch');
    }
    return fakeResponse(response.status, response.body);
  });
  vi.stubGlobal('fetch', fetchMock);
  return { requests, fetchMock };
}

function renderRoute(path: string, options: { strict?: boolean } = {}) {
  const router = createMemoryRouter(appRoutes, { initialEntries: [path] });
  const tree = <App router={router} />;
  render(options.strict ? <StrictMode>{tree}</StrictMode> : tree);
  return { router };
}

function SessionProbe() {
  const { state, refresh } = useAuth();
  const [returned, setReturned] = useState('idle');

  async function handleRefresh() {
    const next = await refresh();
    setReturned(next.status);
  }

  return (
    <div>
      <span data-testid="session-status">{state.status}</span>
      <span data-testid="session-email">{state.account?.email ?? 'none'}</span>
      <span data-testid="session-error">{state.sessionError ?? 'none'}</span>
      <span data-testid="session-returned">{returned}</span>
      <button type="button" onClick={() => void handleRefresh()}>
        Refresh session
      </button>
    </div>
  );
}

const unauthorized: MockApiResponse = {
  status: 401,
  body: { error: { code: 'unauthorized', message: 'Authentication required' } },
};

const verifiedAccount = {
  id: '11111111-1111-4111-8111-111111111111',
  email: 'owner@example.com',
  email_verified: true,
};

const activeMembership = {
  id: '22222222-2222-4222-8222-222222222222',
  organization: {
    id: '33333333-3333-4333-8333-333333333333',
    name: 'Northwind Support',
  },
  role: 'owner',
  state: 'active',
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('OMICX identity and organization dashboard', () => {
  it('restores an existing session and renders real server data', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: { account: verifiedAccount, membership: activeMembership },
        };
      }
      if (request.path === '/api/v1/notifications?limit=50') {
        return { status: 200, body: { notifications: [], unread_count: 0 } };
      }
      return undefined;
    });

    renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getAllByText('owner@example.com').length).toBeGreaterThan(0);
    expect(screen.getByText('Owner')).toBeInTheDocument();
    expect(screen.getByText('Active')).toBeInTheDocument();
    expect(screen.queryByText('Organization ID')).not.toBeInTheDocument();
    expect(screen.queryByText(activeMembership.organization.id)).not.toBeInTheDocument();
    await waitFor(() => expect(requests).toHaveLength(2));
    expect(requests[0]).toMatchObject({
      path: '/api/v1/me',
      method: 'GET',
      credentials: 'same-origin',
    });
    expect(requests[1]).toMatchObject({
      path: '/api/v1/notifications?limit=50',
      method: 'GET',
      credentials: 'same-origin',
    });
  });

  it('redirects anonymous visitors to sign in after session restoration fails', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/dashboard');

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
  });

  it('signs in with a server session and routes an account without a membership to onboarding', async () => {
    let signedIn = false;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        if (!signedIn) {
          return unauthorized;
        }
        return { status: 200, body: { account: verifiedAccount, membership: null } };
      }
      if (request.path === '/api/v1/auth/login' && request.method === 'POST') {
        signedIn = true;
        return { status: 200, body: { status: 'authenticated' } };
      }
      return undefined;
    });

    renderRoute('/login');

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'owner@example.com' },
    });
    fireEvent.change(screen.getByLabelText('Password'), {
      target: { value: 'Correct Password 42' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Create your BPO organization' }),
    ).toBeInTheDocument();
    const loginRequest = requests.find((request) => request.path === '/api/v1/auth/login');
    expect(loginRequest?.body).toEqual({
      email: 'owner@example.com',
      password: 'Correct Password 42',
    });
    expect(loginRequest?.credentials).toBe('same-origin');
  });

  it('shows a safe sign-in error for invalid credentials', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      if (request.path === '/api/v1/auth/login') {
        return {
          status: 401,
          body: { error: { code: 'invalid_credentials', message: 'Invalid email or password' } },
        };
      }
      return undefined;
    });

    renderRoute('/login');

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'owner@example.com' },
    });
    fireEvent.change(screen.getByLabelText('Password'), {
      target: { value: 'Wrong Password 99' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'We could not sign you in. Check your email and password',
    );
  });

  it('lets users reveal and hide their password', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/login');

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
    const passwordInput = screen.getByLabelText('Password');
    expect(passwordInput).toHaveAttribute('type', 'password');

    fireEvent.click(screen.getByRole('button', { name: 'Show password' }));
    expect(passwordInput).toHaveAttribute('type', 'text');

    fireEvent.click(screen.getByRole('button', { name: 'Hide password' }));
    expect(passwordInput).toHaveAttribute('type', 'password');
  });

  it('registers an account, shows check-your-inbox state, and resends verification', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      if (request.path === '/api/v1/auth/register' && request.method === 'POST') {
        return { status: 202, body: { status: 'accepted', message: 'Check your email' } };
      }
      if (request.path === '/api/v1/auth/resend-verification' && request.method === 'POST') {
        return { status: 202, body: { status: 'accepted', message: 'Check your email' } };
      }
      return undefined;
    });

    renderRoute('/register');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Start with OMICX' }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'new.owner@example.com' },
    });
    fireEvent.change(screen.getByLabelText('Password'), {
      target: { value: 'Correct Password 42' },
    });
    fireEvent.change(screen.getByLabelText('Confirm password'), {
      target: { value: 'Correct Password 42' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create account' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Check your inbox' }),
    ).toBeInTheDocument();
    expect(screen.getByText('new.owner@example.com')).toBeInTheDocument();
    expect(requests.find((request) => request.path === '/api/v1/auth/register')?.body).toEqual({
      email: 'new.owner@example.com',
      password: 'Correct Password 42',
    });

    fireEvent.click(screen.getByRole('button', { name: 'Resend verification email' }));
    expect(await screen.findByText('A new verification email has been sent.')).toBeInTheDocument();
    expect(
      requests.find((request) => request.path === '/api/v1/auth/resend-verification')?.body,
    ).toEqual({ email: 'new.owner@example.com' });
  });

  it('verifies an email token exactly once even under StrictMode and clears it from the URL', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      if (request.path === '/api/v1/auth/verify-email' && request.method === 'POST') {
        return { status: 200, body: { status: 'verified' } };
      }
      return undefined;
    });

    const { router } = renderRoute('/verify-email?token=verification-token', { strict: true });

    expect(
      await screen.findByText('Your email address is verified. You can sign in now.'),
    ).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/verify-email');
    expect(router.state.location.search).toBe('');
    expect(router.state.historyAction).toBe('REPLACE');
    const verificationRequests = requests.filter(
      (request) => request.path === '/api/v1/auth/verify-email',
    );
    expect(verificationRequests).toHaveLength(1);
    expect(verificationRequests[0].body).toEqual({ token: 'verification-token' });
  });

  it('handles verification links with a missing token without calling the API', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      return undefined;
    });

    renderRoute('/verify-email');

    expect(
      await screen.findByText('This verification link is missing its token. Request a new email.'),
    ).toBeInTheDocument();
    expect(requests.some((request) => request.path === '/api/v1/auth/verify-email')).toBe(false);
  });

  it('starts password recovery with a generic response', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      if (request.path === '/api/v1/auth/password/forgot' && request.method === 'POST') {
        return { status: 202, body: { status: 'accepted', message: 'Check your email' } };
      }
      return undefined;
    });

    renderRoute('/forgot-password');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Reset your password' }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'owner@example.com' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send reset link' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Check your inbox' }),
    ).toBeInTheDocument();
    expect(
      requests.find((request) => request.path === '/api/v1/auth/password/forgot')?.body,
    ).toEqual({ email: 'owner@example.com' });
  });

  it('resets a password with the token from the link', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return unauthorized;
      }
      if (request.path === '/api/v1/auth/password/reset' && request.method === 'POST') {
        return { status: 200, body: { status: 'password_reset' } };
      }
      return undefined;
    });

    const { router } = renderRoute('/reset-password?token=reset-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Choose a new password' }),
    ).toBeInTheDocument();
    expect(router.state.location.search).toBe('');
    expect(router.state.historyAction).toBe('REPLACE');
    fireEvent.change(screen.getByLabelText('New password'), {
      target: { value: 'Replacement Password 43' },
    });
    fireEvent.change(screen.getByLabelText('Confirm new password'), {
      target: { value: 'Replacement Password 43' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Update password' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Your password is ready' }),
    ).toBeInTheDocument();
    expect(
      requests.find((request) => request.path === '/api/v1/auth/password/reset')?.body,
    ).toEqual({ token: 'reset-token', new_password: 'Replacement Password 43' });
  });

  it('creates the initial organization and routes to the real owner dashboard', async () => {
    let organizationCreated = false;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: {
            account: verifiedAccount,
            membership: organizationCreated ? activeMembership : null,
          },
        };
      }
      if (request.path === '/api/v1/organizations' && request.method === 'POST') {
        organizationCreated = true;
        return {
          status: 201,
          body: {
            organization: activeMembership.organization,
            membership: activeMembership,
          },
        };
      }
      return undefined;
    });

    renderRoute('/onboarding');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Create your BPO organization' }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Organization name'), {
      target: { value: 'Northwind Support' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create organization' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByText('Owner')).toBeInTheDocument();
    expect(requests.find((request) => request.path === '/api/v1/organizations')?.body).toEqual({
      name: 'Northwind Support',
    });
  });

  it('offers sign out with error recovery on onboarding for accounts without a membership', async () => {
    let logoutAttempts = 0;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: { account: verifiedAccount, membership: null },
        };
      }
      if (request.path === '/api/v1/auth/logout' && request.method === 'POST') {
        logoutAttempts += 1;
        if (logoutAttempts === 1) {
          return {
            status: 500,
            body: { error: { code: 'internal_error', message: 'Server unavailable' } },
          };
        }
        return { status: 200, body: { status: 'logged_out' } };
      }
      return undefined;
    });

    renderRoute('/onboarding');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Create your BPO organization' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Sign out' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Server unavailable');
    expect(
      screen.getByRole('heading', { level: 1, name: 'Create your BPO organization' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Sign out' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
    expect(requests.filter((request) => request.path === '/api/v1/auth/logout')).toHaveLength(2);
  });

  it('keeps the protected route and offers retry when session restoration is temporarily unavailable', async () => {
    let meCalls = 0;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        meCalls += 1;
        if (meCalls === 1) {
          return {
            status: 503,
            body: { error: { code: 'unavailable', message: 'Service unavailable' } },
          };
        }
        return {
          status: 200,
          body: { account: verifiedAccount, membership: activeMembership, permissions: [] },
        };
      }
      return undefined;
    });

    const { router } = renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'We could not verify your session' }),
    ).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/dashboard');
    expect(screen.queryByRole('heading', { level: 1, name: 'Sign in' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Retry session check' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(requests.filter((request) => request.path === '/api/v1/me')).toHaveLength(2);
  });

  it('treats a network failure during session restoration as temporary, not anonymous', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return 'network-error';
      }
      return undefined;
    });

    const { router } = renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'We could not verify your session' }),
    ).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/dashboard');
    expect(screen.queryByRole('heading', { level: 1, name: 'Sign in' })).not.toBeInTheDocument();
    expect(
      screen.getByText('Unable to reach the server. Check your connection and try again.'),
    ).toBeInTheDocument();
  });

  it('preserves an authenticated session and returns authenticated when refresh fails temporarily', async () => {
    let meCalls = 0;
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        meCalls += 1;
        if (meCalls === 1) {
          return {
            status: 200,
            body: { account: verifiedAccount, membership: activeMembership, permissions: [] },
          };
        }
        return {
          status: 500,
          body: { error: { code: 'server_error', message: 'Temporary failure' } },
        };
      }
      return undefined;
    });
    const router = createMemoryRouter(
      [
        {
          path: '/probe',
          element: (
            <AuthProvider>
              <SessionProbe />
            </AuthProvider>
          ),
        },
      ],
      { initialEntries: ['/probe'] },
    );
    render(<App router={router} />);

    expect(await screen.findByTestId('session-status')).toHaveTextContent('authenticated');
    fireEvent.click(screen.getByRole('button', { name: 'Refresh session' }));

    expect(await screen.findByTestId('session-returned')).not.toHaveTextContent('idle');
    expect(screen.getByTestId('session-returned')).toHaveTextContent('authenticated');
    expect(screen.getByTestId('session-status')).toHaveTextContent('authenticated');
    expect(screen.getByTestId('session-email')).toHaveTextContent('owner@example.com');
    expect(screen.getByTestId('session-error')).not.toHaveTextContent('none');
  });

  it('clears the authenticated state only when refresh receives HTTP 401', async () => {
    let meCalls = 0;
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        meCalls += 1;
        if (meCalls === 1) {
          return {
            status: 200,
            body: { account: verifiedAccount, membership: activeMembership, permissions: [] },
          };
        }
        return unauthorized;
      }
      return undefined;
    });
    const router = createMemoryRouter(
      [
        {
          path: '/probe',
          element: (
            <AuthProvider>
              <SessionProbe />
            </AuthProvider>
          ),
        },
      ],
      { initialEntries: ['/probe'] },
    );
    render(<App router={router} />);

    expect(await screen.findByTestId('session-status')).toHaveTextContent('authenticated');
    fireEvent.click(screen.getByRole('button', { name: 'Refresh session' }));

    expect(await screen.findByTestId('session-returned')).toHaveTextContent('anonymous');
    expect(screen.getByTestId('session-status')).toHaveTextContent('anonymous');
    expect(screen.getByTestId('session-email')).toHaveTextContent('none');
  });

  it('signs out through the server and returns to the sign-in page', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: { account: verifiedAccount, membership: activeMembership },
        };
      }
      if (request.path === '/api/v1/auth/logout' && request.method === 'POST') {
        return { status: 200, body: { status: 'logged_out' } };
      }
      return undefined;
    });

    renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Sign out' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in' })).toBeInTheDocument();
    expect(requests.some((request) => request.path === '/api/v1/auth/logout')).toBe(true);
  });
});
