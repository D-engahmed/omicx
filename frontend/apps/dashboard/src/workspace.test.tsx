import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BUSINESS_ID,
  business,
  installFetch,
  ORG_ID,
  OWNER_ACCOUNT,
  OWNER_ME,
  OWNER_MEMBERSHIP_ID,
  OWNER_MEMBERSHIP_SUMMARY,
  organizationMember,
  renderRoute,
  SUPERVISOR_MEMBERSHIP_ID,
  SUPPORT_MEMBERSHIP_ID,
  TEAM_ID,
  TEAM_MEMBERSHIP_ID,
  team,
} from './test/workspace';

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('OMICX workspace data management', () => {
  it('lists, creates with duplicate-submit protection, reads, and edits Client Businesses', async () => {
    let currentBusiness = business();
    let businesses: Record<string, unknown>[] = [];
    const pendingCreate: {
      resolve: ((response: { status: number; body: unknown }) => void) | null;
    } = { resolve: null };
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        return { status: 200, body: businesses };
      }
      if (request.path === '/api/v1/client-businesses' && request.method === 'POST') {
        return new Promise((resolve) => {
          pendingCreate.resolve = resolve;
        });
      }
      if (request.path === `/api/v1/client-businesses/${BUSINESS_ID}`) {
        if (request.method === 'GET') return { status: 200, body: currentBusiness };
        if (request.method === 'PATCH') {
          currentBusiness = { ...currentBusiness, ...(request.body as Record<string, unknown>) };
          businesses = [currentBusiness];
          return { status: 200, body: currentBusiness };
        }
      }
      if (
        request.path === `/api/v1/teams?client_business_id=${BUSINESS_ID}` &&
        request.method === 'GET'
      ) {
        return { status: 200, body: [] };
      }
      return undefined;
    });

    renderRoute('/workspace/client-businesses');

    expect(
      await screen.findByText('No Client Businesses are visible to your membership.'),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Client Business name'), {
      target: { value: 'Acme' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create Client Business' }));

    await waitFor(() => expect(pendingCreate.resolve).not.toBeNull());
    const createButton = screen.getByRole('button', { name: /Creating/ });
    expect(createButton).toBeDisabled();
    fireEvent.click(createButton);
    expect(
      requests.filter(
        (request) => request.path === '/api/v1/client-businesses' && request.method === 'POST',
      ),
    ).toHaveLength(1);
    businesses = [currentBusiness];
    pendingCreate.resolve?.({ status: 201, body: currentBusiness });

    expect(await screen.findByRole('link', { name: 'Acme' })).toBeInTheDocument();
    const createRequest = requests.find(
      (request) => request.path === '/api/v1/client-businesses' && request.method === 'POST',
    );
    expect(createRequest?.body).toEqual({ name: 'Acme', timezone: 'Africa/Cairo' });

    fireEvent.click(screen.getByRole('link', { name: 'Acme' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Acme' })).toBeInTheDocument();
    expect(screen.getByText('No Teams exist for this Client Business.')).toBeInTheDocument();
    expect(screen.queryByText('Organization ID')).not.toBeInTheDocument();
    expect(screen.queryByText(ORG_ID)).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Client Business name'), {
      target: { value: 'Acme Updated' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));

    expect(await screen.findByText('Client Business saved.')).toBeInTheDocument();
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Acme Updated' }),
    ).toBeInTheDocument();
    const updateRequest = requests.find((request) => request.method === 'PATCH');
    expect(updateRequest?.path).toBe(`/api/v1/client-businesses/${BUSINESS_ID}`);
    expect(updateRequest?.body).toEqual({ name: 'Acme Updated', timezone: 'Africa/Cairo' });
  });

  it('shows loading, error, and retry states for workspace data', async () => {
    let businessCalls = 0;
    const pendingFirst: {
      resolve: ((response: { status: number; body: unknown }) => void) | null;
    } = { resolve: null };
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        businessCalls += 1;
        if (businessCalls === 1) {
          return new Promise((resolve) => {
            pendingFirst.resolve = resolve;
          });
        }
        return { status: 200, body: [] };
      }
      return undefined;
    });

    renderRoute('/workspace/client-businesses');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Client Businesses' }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Loading Client Businesses/)).toBeInTheDocument();
    await waitFor(() => expect(pendingFirst.resolve).not.toBeNull());
    pendingFirst.resolve?.({
      status: 503,
      body: { error: { code: 'unavailable', message: 'Service unavailable' } },
    });

    expect(
      await screen.findByText('The service is temporarily unavailable. Please try again shortly.'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));

    expect(
      await screen.findByText('No Client Businesses are visible to your membership.'),
    ).toBeInTheDocument();
    expect(
      requests.filter(
        (request) => request.path === '/api/v1/client-businesses' && request.method === 'GET',
      ),
    ).toHaveLength(2);
  });

  it('creates Teams under a Client Business and manages Team Memberships', async () => {
    const currentTeam = team();
    let teams: Record<string, unknown>[] = [];
    let teamMemberships: Record<string, unknown>[] = [];
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/teams' && request.method === 'GET') {
        return { status: 200, body: teams };
      }
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        return { status: 200, body: [business()] };
      }
      if (
        request.path === `/api/v1/client-businesses/${BUSINESS_ID}/teams` &&
        request.method === 'POST'
      ) {
        teams = [currentTeam];
        return { status: 201, body: currentTeam };
      }
      if (request.path === `/api/v1/teams/${TEAM_ID}`) {
        if (request.method === 'GET') return { status: 200, body: currentTeam };
        if (request.method === 'PATCH') {
          Object.assign(currentTeam, request.body as Record<string, unknown>);
          teams = [currentTeam];
          return { status: 200, body: currentTeam };
        }
      }
      if (request.path === `/api/v1/teams/${TEAM_ID}/memberships` && request.method === 'GET') {
        return { status: 200, body: teamMemberships };
      }
      if (request.path === `/api/v1/teams/${TEAM_ID}/memberships` && request.method === 'POST') {
        const created = {
          id: TEAM_MEMBERSHIP_ID,
          organization_id: ORG_ID,
          team_id: TEAM_ID,
          membership_id: SUPPORT_MEMBERSHIP_ID,
          state: 'active',
          created_at: '2026-12-21T10:05:00Z',
          updated_at: '2026-12-21T10:05:00Z',
          ended_at: null,
          end_reason: null,
        };
        teamMemberships = [created];
        return { status: 201, body: created };
      }
      if (
        request.path === `/api/v1/team-memberships/${TEAM_MEMBERSHIP_ID}/deactivate` &&
        request.method === 'POST'
      ) {
        teamMemberships = [
          {
            ...teamMemberships[0],
            state: 'inactive',
            ended_at: '2026-12-21T10:10:00Z',
            end_reason: 'deactivated',
          },
        ];
        return { status: 200, body: teamMemberships[0] };
      }
      if (request.path === '/api/v1/memberships' && request.method === 'GET') {
        return {
          status: 200,
          body: [
            organizationMember(OWNER_MEMBERSHIP_ID, 'owner@example.com', 'owner'),
            organizationMember(SUPPORT_MEMBERSHIP_ID, 'support@example.com', 'support_agent'),
          ],
        };
      }
      return undefined;
    });

    renderRoute('/workspace/teams');

    expect(await screen.findByRole('heading', { level: 1, name: 'Teams' })).toBeInTheDocument();
    expect(await screen.findByRole('option', { name: 'Acme' })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Team name'), { target: { value: 'Support' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create Team' }));

    expect(await screen.findByRole('link', { name: 'Support' })).toBeInTheDocument();
    const createTeamRequest = requests.find(
      (request) =>
        request.path === `/api/v1/client-businesses/${BUSINESS_ID}/teams` &&
        request.method === 'POST',
    );
    expect(createTeamRequest?.body).toEqual({ name: 'Support' });

    fireEvent.click(screen.getByRole('link', { name: 'Support' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Support' })).toBeInTheDocument();
    expect(await screen.findByText('No Team Memberships yet.')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Team name'), { target: { value: 'Support Team' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save Team' }));
    expect(await screen.findByText('Team saved.')).toBeInTheDocument();
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Support Team' }),
    ).toBeInTheDocument();

    const memberSelect = await screen.findByLabelText('Active Organization Member');
    fireEvent.change(memberSelect, { target: { value: SUPPORT_MEMBERSHIP_ID } });
    fireEvent.click(screen.getByRole('button', { name: 'Add to Team' }));

    await waitFor(() =>
      expect(
        requests.find(
          (request) =>
            request.path === `/api/v1/teams/${TEAM_ID}/memberships` && request.method === 'POST',
        )?.body,
      ).toEqual({ membership_id: SUPPORT_MEMBERSHIP_ID }),
    );
    expect(await screen.findByRole('button', { name: 'Deactivate' })).toBeInTheDocument();
    expect(screen.getByText(`Membership ${SUPPORT_MEMBERSHIP_ID}`)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Deactivate' }));
    await waitFor(() =>
      expect(
        requests.some(
          (request) =>
            request.path === `/api/v1/team-memberships/${TEAM_MEMBERSHIP_ID}/deactivate` &&
            request.method === 'POST',
        ),
      ).toBe(true),
    );
    expect((await screen.findAllByText(/inactive/)).length).toBeGreaterThan(0);
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: 'Deactivate' })).not.toBeInTheDocument(),
    );
  });

  it('renders navigation only from server permissions', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: {
            account: OWNER_ACCOUNT,
            membership: { ...OWNER_MEMBERSHIP_SUMMARY, role: 'support_agent' },
            permissions: [
              'view_workspace',
              'view_client_businesses',
              'view_teams',
              'view_team_memberships',
              'accept_invitation',
            ],
          },
        };
      }
      return undefined;
    });

    renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Client Businesses' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Teams' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Members' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Invitations' })).not.toBeInTheDocument();
  });

  it('updates Member roles and states and surfaces last-Owner conflicts', async () => {
    let members = [
      organizationMember(OWNER_MEMBERSHIP_ID, 'owner@example.com', 'owner'),
      organizationMember(SUPPORT_MEMBERSHIP_ID, 'support@example.com', 'support_agent'),
    ];
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/memberships' && request.method === 'GET') {
        return { status: 200, body: members };
      }
      if (
        request.path === `/api/v1/memberships/${OWNER_MEMBERSHIP_ID}/role` &&
        request.method === 'PATCH'
      ) {
        return {
          status: 409,
          body: {
            error: {
              code: 'last_active_owner',
              message: 'At least one active owner is required',
            },
          },
        };
      }
      if (request.path === `/api/v1/memberships/${SUPPORT_MEMBERSHIP_ID}/role`) {
        members = members.map((member) =>
          member.id === SUPPORT_MEMBERSHIP_ID
            ? { ...member, role: (request.body as { role: string }).role }
            : member,
        );
        return {
          status: 200,
          body: members.find((member) => member.id === SUPPORT_MEMBERSHIP_ID),
        };
      }
      if (
        request.path === `/api/v1/memberships/${SUPPORT_MEMBERSHIP_ID}/state` &&
        request.method === 'PATCH'
      ) {
        members = members.map((member) =>
          member.id === SUPPORT_MEMBERSHIP_ID
            ? { ...member, state: (request.body as { state: string }).state }
            : member,
        );
        return {
          status: 200,
          body: members.find((member) => member.id === SUPPORT_MEMBERSHIP_ID),
        };
      }
      return undefined;
    });

    renderRoute('/workspace/members');

    expect(await screen.findByRole('heading', { level: 1, name: 'Members' })).toBeInTheDocument();
    const ownerRole = await screen.findByLabelText('Role for owner@example.com');
    fireEvent.change(ownerRole, { target: { value: 'administrator' } });
    expect(
      await screen.findByText('The Organization must keep at least one active Owner.'),
    ).toBeInTheDocument();

    const supportArticle = () =>
      screen
        .getByRole('heading', { name: 'support@example.com' })
        .closest('article') as HTMLElement;
    const supportRole = screen.getByLabelText('Role for support@example.com');
    fireEvent.change(supportRole, { target: { value: 'supervisor' } });

    await waitFor(() =>
      expect(
        requests.find(
          (request) =>
            request.path === `/api/v1/memberships/${SUPPORT_MEMBERSHIP_ID}/role` &&
            request.method === 'PATCH',
        )?.body,
      ).toEqual({ role: 'supervisor' }),
    );
    expect(await within(supportArticle()).findByText(/Supervisor/)).toBeInTheDocument();

    fireEvent.click(within(supportArticle()).getByRole('button', { name: 'Suspend' }));
    await waitFor(() =>
      expect(
        requests.find(
          (request) =>
            request.path === `/api/v1/memberships/${SUPPORT_MEMBERSHIP_ID}/state` &&
            request.method === 'PATCH',
        )?.body,
      ).toEqual({ state: 'suspended' }),
    );
    expect(
      await within(supportArticle()).findByRole('button', { name: 'Reactivate' }),
    ).toBeInTheDocument();
    expect(within(supportArticle()).getByText('Suspended')).toBeInTheDocument();

    fireEvent.click(within(supportArticle()).getByRole('button', { name: 'Reactivate' }));
    expect(
      await within(supportArticle()).findByRole('button', { name: 'Suspend' }),
    ).toBeInTheDocument();
    expect(within(supportArticle()).getByText('Active')).toBeInTheDocument();
  });

  it('assigns and removes Supervisor Client Business assignments', async () => {
    let assignments: Record<string, unknown>[] = [];
    const assignment = {
      id: 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',
      organization_id: ORG_ID,
      membership_id: SUPERVISOR_MEMBERSHIP_ID,
      client_business_id: BUSINESS_ID,
      created_at: '2026-12-21T10:00:00Z',
      removed_at: null,
    };
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/supervisor-assignments' && request.method === 'GET') {
        return { status: 200, body: assignments };
      }
      if (request.path === '/api/v1/client-businesses' && request.method === 'GET') {
        return { status: 200, body: [business()] };
      }
      if (request.path === '/api/v1/memberships' && request.method === 'GET') {
        return {
          status: 200,
          body: [
            organizationMember(OWNER_MEMBERSHIP_ID, 'owner@example.com', 'owner'),
            organizationMember(SUPERVISOR_MEMBERSHIP_ID, 'supervisor@example.com', 'supervisor'),
          ],
        };
      }
      if (request.path === '/api/v1/supervisor-assignments' && request.method === 'POST') {
        assignments = [assignment];
        return { status: 201, body: assignment };
      }
      if (
        request.path ===
          `/api/v1/supervisor-assignments/${SUPERVISOR_MEMBERSHIP_ID}/${BUSINESS_ID}` &&
        request.method === 'DELETE'
      ) {
        assignments = [];
        return { status: 200, body: { status: 'removed' } };
      }
      return undefined;
    });

    renderRoute('/workspace/supervisors');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Supervisor assignments' }),
    ).toBeInTheDocument();
    expect(await screen.findByText('No active Supervisor assignments.')).toBeInTheDocument();
    await screen.findByRole('option', { name: 'supervisor@example.com' });

    fireEvent.click(screen.getByRole('button', { name: 'Assign Supervisor' }));
    expect(await screen.findByText(`Membership ${SUPERVISOR_MEMBERSHIP_ID}`)).toBeInTheDocument();
    const assignRequest = requests.find(
      (request) => request.path === '/api/v1/supervisor-assignments' && request.method === 'POST',
    );
    expect(assignRequest?.body).toEqual({
      membership_id: SUPERVISOR_MEMBERSHIP_ID,
      client_business_id: BUSINESS_ID,
    });

    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    expect(await screen.findByText('No active Supervisor assignments.')).toBeInTheDocument();
    expect(
      requests.some(
        (request) =>
          request.path ===
            `/api/v1/supervisor-assignments/${SUPERVISOR_MEMBERSHIP_ID}/${BUSINESS_ID}` &&
          request.method === 'DELETE',
      ),
    ).toBe(true);
  });
});
