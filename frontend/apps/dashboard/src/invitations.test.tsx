import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BUSINESS_ID,
  business,
  INVITATION_ID,
  installFetch,
  ORG_ID,
  OWNER_ME,
  renderRoute,
  TEAM_ID,
  team,
  unauthorized,
} from './test/workspace';

afterEach(() => {
  vi.unstubAllGlobals();
});

function invitation(overrides: Record<string, unknown> = {}) {
  return {
    id: INVITATION_ID,
    organization_id: ORG_ID,
    invited_email: 'invitee@example.com',
    role: 'support_agent',
    status: 'pending',
    client_business_ids: [],
    team_ids: [TEAM_ID],
    expires_at: '2026-12-28T10:00:00Z',
    created_at: '2026-12-21T10:00:00Z',
    updated_at: '2026-12-21T10:00:00Z',
    accepted_at: null,
    revoked_at: null,
    ...overrides,
  };
}

function preview(overrides: Record<string, unknown> = {}) {
  return {
    organization_name: 'Northwind Support',
    invited_email: 'invitee@example.com',
    role: 'support_agent',
    status: 'pending',
    expires_at: '2026-12-28T10:00:00Z',
    ...overrides,
  };
}

describe('OMICX invitation management', () => {
  it('creates role-scoped invitations and resends or revokes pending invitations', async () => {
    let invitations: Record<string, unknown>[] = [
      invitation({ invited_email: 'existing@example.com', role: 'administrator', team_ids: [] }),
    ];
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/invitations' && request.method === 'GET') {
        return { status: 200, body: invitations };
      }
      if (request.path === '/api/v1/invitations' && request.method === 'POST') {
        const input = request.body as {
          email: string;
          role: string;
          client_business_ids: string[];
          team_ids: string[];
        };
        const created = invitation({
          id: `99999999-9999-4999-8999-${String(invitations.length + 1).padStart(12, '0')}`,
          invited_email: input.email,
          role: input.role,
          client_business_ids: input.client_business_ids,
          team_ids: input.team_ids,
        });
        invitations = [...invitations, created];
        return { status: 201, body: created };
      }
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        return { status: 200, body: [business()] };
      }
      if (request.path === '/api/v1/teams' && request.method === 'GET') {
        return { status: 200, body: [team()] };
      }
      if (
        request.path === `/api/v1/invitations/${INVITATION_ID}/resend` &&
        request.method === 'POST'
      ) {
        return { status: 200, body: invitations[0] };
      }
      if (
        request.path === `/api/v1/invitations/${INVITATION_ID}/revoke` &&
        request.method === 'POST'
      ) {
        invitations = [
          { ...invitations[0], status: 'revoked', revoked_at: '2026-12-21T10:05:00Z' },
        ];
        return { status: 200, body: invitations[0] };
      }
      return undefined;
    });

    renderRoute('/workspace/invitations');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Invitations' }),
    ).toBeInTheDocument();
    expect(
      await screen.findByRole('heading', { level: 2, name: 'existing@example.com' }),
    ).toBeInTheDocument();
    expect((await screen.findAllByText('pending')).length).toBeGreaterThan(0);

    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'support@example.com' },
    });
    fireEvent.click(screen.getByLabelText('Support'));
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));

    await waitFor(() => {
      const createRequest = requests.find(
        (request) => request.path === '/api/v1/invitations' && request.method === 'POST',
      );
      expect(createRequest?.body).toEqual({
        email: 'support@example.com',
        role: 'support_agent',
        client_business_ids: [],
        team_ids: [TEAM_ID],
      });
    });

    fireEvent.change(screen.getByLabelText('Role'), { target: { value: 'supervisor' } });
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'supervisor@example.com' },
    });
    fireEvent.click(screen.getByLabelText('Acme'));
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));

    await waitFor(() => {
      const createRequests = requests.filter(
        (request) => request.path === '/api/v1/invitations' && request.method === 'POST',
      );
      expect(createRequests).toHaveLength(2);
      expect(createRequests[1]?.body).toEqual({
        email: 'supervisor@example.com',
        role: 'supervisor',
        client_business_ids: [BUSINESS_ID],
        team_ids: [],
      });
    });

    const existingRow = () =>
      screen
        .getByRole('heading', { level: 2, name: 'existing@example.com' })
        .closest('article') as HTMLElement;
    fireEvent.click(within(existingRow()).getByRole('button', { name: 'Resend' }));
    await waitFor(() =>
      expect(
        requests.some(
          (request) =>
            request.path === `/api/v1/invitations/${INVITATION_ID}/resend` &&
            request.method === 'POST',
        ),
      ).toBe(true),
    );

    fireEvent.click(within(existingRow()).getByRole('button', { name: 'Revoke' }));
    await waitFor(() =>
      expect(
        requests.some(
          (request) =>
            request.path === `/api/v1/invitations/${INVITATION_ID}/revoke` &&
            request.method === 'POST',
        ),
      ).toBe(true),
    );
    expect(await within(existingRow()).findByText('revoked')).toBeInTheDocument();
    await waitFor(() =>
      expect(
        within(existingRow()).queryByRole('button', { name: 'Resend' }),
      ).not.toBeInTheDocument(),
    );
  });

  it('validates invitation scope locally and surfaces server conflicts', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/invitations' && request.method === 'GET') {
        return { status: 200, body: [] };
      }
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        return { status: 200, body: [business()] };
      }
      if (request.path === '/api/v1/teams' && request.method === 'GET') {
        return { status: 200, body: [team()] };
      }
      if (request.path === '/api/v1/invitations' && request.method === 'POST') {
        return {
          status: 409,
          body: {
            error: {
              code: 'invitation_pending_exists',
              message: 'A pending invitation already exists',
            },
          },
        };
      }
      return undefined;
    });

    renderRoute('/workspace/invitations');

    expect(await screen.findByText('No Invitations yet.')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'supervisor@example.com' },
    });
    fireEvent.change(screen.getByLabelText('Role'), { target: { value: 'supervisor' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));
    expect(
      screen.getByText('Select at least one Client Business for a Supervisor invitation.'),
    ).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Role'), { target: { value: 'support_agent' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));
    expect(
      screen.getByText('Select at least one Team for a Support Agent invitation.'),
    ).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Role'), { target: { value: 'administrator' } });
    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'not-an-email' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));
    expect(screen.getByText('Enter a valid email address.')).toBeInTheDocument();
    expect(
      requests.filter(
        (request) => request.path === '/api/v1/invitations' && request.method === 'POST',
      ),
    ).toHaveLength(0);

    fireEvent.change(screen.getByLabelText('Email address'), {
      target: { value: 'existing@example.com' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create invitation' }));
    expect(
      await screen.findByText(
        'A pending invitation already exists for this email. Resend or revoke it instead.',
      ),
    ).toBeInTheDocument();
  });

  it('shows safe errors for expired and invalid invitation previews', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') return unauthorized;
      if (request.path === '/api/v1/invitations/preview' && request.method === 'POST') {
        return {
          status: 410,
          body: {
            error: {
              code: 'invitation_expired',
              message: 'Invitation expired',
            },
          },
        };
      }
      return undefined;
    });

    renderRoute('/accept-invitation?token=expired-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'This invitation cannot be used' }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'This invitation has expired. Ask an Owner or Administrator to send a new one.',
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Back to sign in' })).toBeInTheDocument();
  });

  it('accepts an invitation for a new account after validating the password', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return unauthorized;
      if (request.path === '/api/v1/invitations/preview' && request.method === 'POST') {
        return { status: 200, body: preview() };
      }
      if (request.path === '/api/v1/invitations/accept' && request.method === 'POST') {
        return {
          status: 201,
          body: {
            membership_id: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
            organization_id: ORG_ID,
            organization_name: 'Northwind Support',
            role: 'support_agent',
            state: 'active',
            status: 'accepted',
          },
        };
      }
      return undefined;
    });

    renderRoute('/accept-invitation?token=new-user-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Join Northwind Support' }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Create a password'), {
      target: { value: 'CorrectHorse1' },
    });
    fireEvent.change(screen.getByLabelText('Confirm password'), {
      target: { value: 'CorrectHorse2' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Accept invitation' }));
    expect(screen.getByText('The passwords do not match.')).toBeInTheDocument();
    expect(
      requests.filter(
        (request) => request.path === '/api/v1/invitations/accept' && request.method === 'POST',
      ),
    ).toHaveLength(0);

    fireEvent.change(screen.getByLabelText('Confirm password'), {
      target: { value: 'CorrectHorse1' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Accept invitation' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Welcome to Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByText('You joined as Support agent (active).')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Sign in to continue' })).toBeInTheDocument();
    const acceptRequest = requests.find(
      (request) => request.path === '/api/v1/invitations/accept' && request.method === 'POST',
    );
    expect(acceptRequest?.body).toEqual({
      token: 'new-user-token',
      new_password: 'CorrectHorse1',
    });
  });

  it('accepts an invitation for an authenticated matching account without a password', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/invitations/preview' && request.method === 'POST') {
        return {
          status: 200,
          body: preview({ invited_email: 'owner@example.com', role: 'administrator' }),
        };
      }
      if (request.path === '/api/v1/invitations/accept' && request.method === 'POST') {
        return {
          status: 201,
          body: {
            membership_id: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
            organization_id: ORG_ID,
            organization_name: 'Northwind Support',
            role: 'administrator',
            state: 'active',
            status: 'accepted',
          },
        };
      }
      return undefined;
    });

    renderRoute('/accept-invitation?token=existing-user-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Join Northwind Support' }),
    ).toBeInTheDocument();
    expect(
      screen.getByText('Signed in as owner@example.com. The invited email must match.'),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('Create a password')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Accept invitation' }));

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Welcome to Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open workspace' })).toBeInTheDocument();
    const acceptRequest = requests.find(
      (request) => request.path === '/api/v1/invitations/accept' && request.method === 'POST',
    );
    expect(acceptRequest?.body).toEqual({ token: 'existing-user-token' });
  });

  it('rejects acceptance when the signed-in email does not match the invitation', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/invitations/preview' && request.method === 'POST') {
        return { status: 200, body: preview({ invited_email: 'someone-else@example.com' }) };
      }
      if (request.path === '/api/v1/invitations/accept' && request.method === 'POST') {
        return {
          status: 403,
          body: {
            error: {
              code: 'invitation_email_mismatch',
              message: 'Invitation belongs to a different email',
            },
          },
        };
      }
      return undefined;
    });

    renderRoute('/accept-invitation?token=mismatch-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Join Northwind Support' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Accept invitation' }));
    expect(
      await screen.findByText(
        'This invitation belongs to a different email address. Sign in with the invited account.',
      ),
    ).toBeInTheDocument();
  });

  it('renders terminal invitation states without offering acceptance', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') return unauthorized;
      if (request.path === '/api/v1/invitations/preview' && request.method === 'POST') {
        return { status: 200, body: preview({ status: 'accepted' }) };
      }
      return undefined;
    });

    renderRoute('/accept-invitation?token=used-token');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'This invitation is no longer active' }),
    ).toBeInTheDocument();
    expect(
      screen.getByText('This invitation is accepted. Ask for a new invitation.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Accept invitation' })).not.toBeInTheDocument();
  });
});
