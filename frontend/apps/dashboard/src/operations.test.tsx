import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BUSINESS_ID,
  installFetch,
  OWNER_ACCOUNT,
  OWNER_ME,
  OWNER_MEMBERSHIP_SUMMARY,
  renderRoute,
  SUPPORT_MEMBERSHIP_ID,
  TEAM_ID,
} from './test/workspace';

const SECOND_BUSINESS_ID = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const CONVERSATION_A = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const CONVERSATION_B = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
const QUEUE_BASE = {
  client_business_id: BUSINESS_ID,
  client_business_name: 'Acme',
  client_business_timezone: 'Africa/Cairo',
  team_id: TEAM_ID,
  team_name: 'Support',
  open_count: 5,
  pending_count: 2,
  unassigned_open_count: 1,
  delayed_open_count: 2,
};
const WORKLOAD_BASE = {
  client_business_id: BUSINESS_ID,
  client_business_name: 'Acme',
  membership_id: SUPPORT_MEMBERSHIP_ID,
  email: 'agent@example.com',
  role: 'support_agent',
  open_count: 3,
  pending_count: 1,
  total_count: 4,
};

afterEach(() => {
  vi.unstubAllGlobals();
});

function conversation(overrides: Record<string, unknown> = {}) {
  return {
    conversation_id: CONVERSATION_A,
    client_business_id: BUSINESS_ID,
    client_business_name: 'Acme',
    client_business_timezone: 'Africa/Cairo',
    team_id: TEAM_ID,
    team_name: 'Support',
    channel_type: 'whatsapp',
    assigned_membership_id: null,
    assigned_to_email: null,
    created_at: '2026-12-30T08:00:00Z',
    unassigned_since: '2026-12-30T08:20:00Z',
    latest_qualifying_inbound_at: '2026-12-30T08:15:00Z',
    is_unassigned: true,
    is_delayed: true,
    delayed_unassigned: true,
    delayed_unanswered: false,
    ...overrides,
  };
}

const UNANSWERED_CONVERSATION = conversation({
  conversation_id: CONVERSATION_B,
  channel_type: 'website_chat',
  assigned_membership_id: SUPPORT_MEMBERSHIP_ID,
  assigned_to_email: 'agent@example.com',
  created_at: '2026-12-30T07:30:00Z',
  unassigned_since: null,
  latest_qualifying_inbound_at: '2026-12-30T07:45:00Z',
  is_unassigned: false,
  is_delayed: true,
  delayed_unassigned: false,
  delayed_unanswered: true,
});

function liveResponse(overrides: Record<string, unknown> = {}) {
  return {
    generated_at: '2026-12-30T12:00:00Z',
    queues: [QUEUE_BASE],
    unassigned_conversations: [conversation()],
    delayed_conversations: [conversation(), UNANSWERED_CONVERSATION],
    agent_workload: [WORKLOAD_BASE],
    truncated: false,
    ...overrides,
  };
}

function summaryResponse(overrides: Record<string, unknown> = {}) {
  return {
    period: { from: '2026-12-23', to: '2026-12-29' },
    generated_at: '2026-12-30T12:00:00Z',
    client_businesses: [
      {
        client_business_id: BUSINESS_ID,
        client_business_name: 'Acme',
        timezone: 'Africa/Cairo',
        lifecycle_state: 'active',
        period_start: '2026-12-22T22:00:00Z',
        period_end: '2026-12-29T21:59:59Z',
        conversation_count: 10,
        answered_conversation_count: 8,
        unanswered_conversation_count: 2,
        average_first_response_time_seconds: 125,
        delayed_conversation_count: 2,
        agent_workload: [WORKLOAD_BASE],
      },
      {
        client_business_id: SECOND_BUSINESS_ID,
        client_business_name: 'Old Brand',
        timezone: 'Asia/Tokyo',
        lifecycle_state: 'archived',
        period_start: '2026-12-22T15:00:00Z',
        period_end: '2026-12-29T14:59:59Z',
        conversation_count: 0,
        answered_conversation_count: 0,
        unanswered_conversation_count: 0,
        average_first_response_time_seconds: null,
        delayed_conversation_count: 0,
        agent_workload: [],
      },
    ],
    ...overrides,
  };
}

function notificationsResponse() {
  return { status: 200, body: { notifications: [], unread_count: 0 } };
}

function summaryQuery(path: string): URLSearchParams {
  return new URLSearchParams(path.split('?')[1] ?? '');
}

describe('Step 06 supervisor operations and reporting', () => {
  it('loads live queues, overlapping unassigned/delayed lists, workload, and per-business summary with manual and focus refresh', async () => {
    let liveCalls = 0;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') return notificationsResponse();
      if (request.path === '/api/v1/operations/live') {
        liveCalls += 1;
        return {
          status: 200,
          body:
            liveCalls === 1
              ? liveResponse()
              : liveResponse({
                  generated_at: '2026-12-30T12:01:00Z',
                  queues: [{ ...QUEUE_BASE, open_count: 6 }],
                }),
        };
      }
      if (request.path.startsWith('/api/v1/operations/summary?')) {
        return { status: 200, body: summaryResponse() };
      }
      return undefined;
    });

    renderRoute('/operations');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Operations' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Operations' })).toHaveAttribute(
      'aria-current',
      'page',
    );

    const queueTable = await screen.findByRole('table', {
      name: /Current Open and Pending Team queues/,
    });
    const queueRow = within(queueTable).getByText('Support').closest('tr');
    expect(queueRow).not.toBeNull();
    const queueCells = within(queueRow as HTMLElement).getAllByRole('cell');
    expect(within(queueCells[0] as HTMLElement).getByText('Acme')).toBeInTheDocument();
    expect(within(queueCells[0] as HTMLElement).getByText('Africa/Cairo')).toBeInTheDocument();
    expect(queueCells[2]?.textContent).toBe('5');
    expect(queueCells[3]?.textContent).toBe('2');
    expect(queueCells[4]?.textContent).toBe('1');
    expect(queueCells[5]?.textContent).toBe('2');

    const unassignedList = screen.getByRole('list', { name: 'Unassigned Open Conversations' });
    expect(within(unassignedList).getByText('Delayed: unassigned > 15 min')).toBeInTheDocument();
    expect(
      within(unassignedList).getByRole('link', {
        name: `Open conversation ${CONVERSATION_A} in Inbox`,
      }),
    ).toHaveAttribute('href', `/inbox/${CONVERSATION_A}`);

    const delayedList = screen.getByRole('list', { name: 'Delayed Open Conversations' });
    expect(
      within(delayedList).getByRole('link', {
        name: `Open conversation ${CONVERSATION_A} in Inbox`,
      }),
    ).toBeInTheDocument();
    expect(within(delayedList).getByText('Delayed: unanswered > 60 min')).toBeInTheDocument();
    expect(within(delayedList).getByText('agent@example.com')).toBeInTheDocument();

    const workloadTable = screen.getByRole('table', {
      name: 'Current Agent workload for authorized Client Businesses',
    });
    const workloadRow = within(workloadTable).getByText('agent@example.com').closest('tr');
    expect(workloadRow).not.toBeNull();
    expect(
      within(workloadRow as HTMLElement)
        .getAllByRole('cell')
        .map((cell) => cell.textContent),
    ).toEqual(['Acme', 'agent@example.com', 'Support agent', '3', '1', '4']);

    expect(await screen.findByText('2m 5s')).toBeInTheDocument();
    const acmeSummary = screen.getByRole('article', { name: 'Acme' });
    expect(within(acmeSummary).getByText('10')).toBeInTheDocument();
    expect(within(acmeSummary).getByText('8')).toBeInTheDocument();
    expect(within(acmeSummary).getByText('Africa/Cairo')).toBeInTheDocument();
    const archivedSummary = screen.getByRole('article', { name: 'Old Brand' });
    expect(within(archivedSummary).getByText('Archived')).toBeInTheDocument();
    expect(within(archivedSummary).getByText('Asia/Tokyo')).toBeInTheDocument();
    expect(within(archivedSummary).getByText('—')).toBeInTheDocument();
    expect(
      within(archivedSummary).getByText('No answered Conversations in selected period'),
    ).toBeInTheDocument();
    expect(
      within(archivedSummary).getByText(
        'No active handlers with individually assigned Open or Pending Conversations.',
      ),
    ).toBeInTheDocument();

    const summaryRequest = requests.find((request) =>
      request.path.startsWith('/api/v1/operations/summary?'),
    );
    expect(summaryRequest).toBeDefined();
    const initialParams = summaryQuery(summaryRequest?.path ?? '');
    expect(initialParams.get('from')).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(initialParams.get('to')).toMatch(/^\d{4}-\d{2}-\d{2}$/);

    fireEvent.click(screen.getByRole('button', { name: 'Refresh live view' }));
    await waitFor(() => expect(liveCalls).toBeGreaterThanOrEqual(2));
    await waitFor(() => {
      const refreshedTable = screen.getByRole('table', {
        name: /Current Open and Pending Team queues/,
      });
      const refreshedRow = within(refreshedTable).getByText('Support').closest('tr');
      const cells = within(refreshedRow as HTMLElement).getAllByRole('cell');
      expect(cells[2]?.textContent).toBe('6');
    });

    window.dispatchEvent(new Event('focus'));
    await waitFor(() => expect(liveCalls).toBeGreaterThanOrEqual(3));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('shows a restricted state without fetching reporting data when view_operations is absent', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') {
        return {
          status: 200,
          body: {
            account: OWNER_ACCOUNT,
            membership: { ...OWNER_MEMBERSHIP_SUMMARY, role: 'support_agent' },
            permissions: ['view_workspace', 'view_inbox'],
          },
        };
      }
      if (request.path === '/api/v1/notifications?limit=50') return notificationsResponse();
      return undefined;
    });

    renderRoute('/operations');

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Operations reporting is restricted' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Operations' })).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Live operations' })).not.toBeInTheDocument();
    expect(requests.some((request) => request.path.startsWith('/api/v1/operations'))).toBe(false);
  });

  it('validates the summary period, preserves prior data on failure, and retries the requested period', async () => {
    let summaryCalls = 0;
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') return notificationsResponse();
      if (request.path === '/api/v1/operations/live') {
        return { status: 200, body: liveResponse() };
      }
      if (request.path.startsWith('/api/v1/operations/summary?')) {
        summaryCalls += 1;
        if (summaryCalls === 1) {
          return { status: 200, body: summaryResponse() };
        }
        if (summaryCalls === 2) {
          return {
            status: 503,
            body: { error: { code: 'service_unavailable', message: 'Service unavailable' } },
          };
        }
        const base = summaryResponse({ period: { from: '2026-12-01', to: '2026-12-07' } });
        const updatedBusiness = {
          ...base.client_businesses[0],
          conversation_count: 42,
          answered_conversation_count: 12,
          unanswered_conversation_count: 30,
          average_first_response_time_seconds: 95,
          delayed_conversation_count: 3,
        };
        return {
          status: 200,
          body: { ...base, client_businesses: [updatedBusiness, base.client_businesses[1]] },
        };
      }
      return undefined;
    });

    renderRoute('/operations');
    expect(await screen.findByText('2m 5s')).toBeInTheDocument();
    expect(summaryCalls).toBe(1);

    const fromInput = screen.getByLabelText('From date');
    const toInput = screen.getByLabelText('To date');

    fireEvent.change(fromInput, { target: { value: '2026-12-08' } });
    fireEvent.change(toInput, { target: { value: '2026-12-07' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply period' }));
    expect(
      await screen.findByText('The start date must be on or before the end date.'),
    ).toBeInTheDocument();
    expect(summaryCalls).toBe(1);

    fireEvent.change(fromInput, { target: { value: '2025-01-01' } });
    fireEvent.change(toInput, { target: { value: '2026-12-31' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply period' }));
    expect(
      await screen.findByText('The selected period must not exceed 366 days.'),
    ).toBeInTheDocument();
    expect(summaryCalls).toBe(1);

    fireEvent.change(fromInput, { target: { value: '2026-12-01' } });
    fireEvent.change(toInput, { target: { value: '2026-12-07' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply period' }));
    await waitFor(() => expect(summaryCalls).toBe(2));
    expect(
      await screen.findByText('The service is temporarily unavailable. Please try again shortly.'),
    ).toBeInTheDocument();
    expect(screen.getByText('2m 5s')).toBeInTheDocument();

    const requestedSummary = [...requests]
      .reverse()
      .find((request) => request.path.startsWith('/api/v1/operations/summary?'));
    expect(requestedSummary).toBeDefined();
    expect(summaryQuery(requestedSummary?.path ?? '').get('from')).toBe('2026-12-01');
    expect(summaryQuery(requestedSummary?.path ?? '').get('to')).toBe('2026-12-07');

    fireEvent.click(screen.getByRole('button', { name: 'Retry summary' }));
    await waitFor(() => expect(summaryCalls).toBe(3));
    expect(await screen.findByText('1m 35s')).toBeInTheDocument();
    expect(
      within(screen.getByRole('article', { name: 'Acme' })).getByText('42'),
    ).toBeInTheDocument();
    expect(
      screen.queryByText('The service is temporarily unavailable. Please try again shortly.'),
    ).not.toBeInTheDocument();
    const retriedSummary = [...requests]
      .reverse()
      .find((request) => request.path.startsWith('/api/v1/operations/summary?'));
    expect(summaryQuery(retriedSummary?.path ?? '').get('from')).toBe('2026-12-01');
    expect(summaryQuery(retriedSummary?.path ?? '').get('to')).toBe('2026-12-07');
  });

  it('recovers from a live error with retry and renders truncation and empty states', async () => {
    let liveCalls = 0;
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') return notificationsResponse();
      if (request.path === '/api/v1/operations/live') {
        liveCalls += 1;
        if (liveCalls === 1) {
          return {
            status: 503,
            body: { error: { code: 'service_unavailable', message: 'Service unavailable' } },
          };
        }
        return {
          status: 200,
          body: liveResponse({
            truncated: true,
            queues: [],
            unassigned_conversations: [],
            delayed_conversations: [],
            agent_workload: [],
          }),
        };
      }
      if (request.path.startsWith('/api/v1/operations/summary?')) {
        return { status: 200, body: summaryResponse({ client_businesses: [] }) };
      }
      return undefined;
    });

    renderRoute('/operations');

    expect(
      await screen.findByText('The service is temporarily unavailable. Please try again shortly.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Retry live view' }));
    await waitFor(() => expect(liveCalls).toBe(2));

    expect(
      await screen.findByText(/Showing a bounded subset of Conversations/),
    ).toBeInTheDocument();
    expect(screen.getByText('No active Team queues in your authorized scope.')).toBeInTheDocument();
    expect(
      screen.getByText('No unassigned Open Conversations in your authorized scope.'),
    ).toBeInTheDocument();
    expect(
      screen.getByText('No delayed Open Conversations in your authorized scope.'),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'No active handlers with individually assigned Open or Pending Conversations.',
      ),
    ).toBeInTheDocument();
    expect(
      await screen.findByText('No Client Businesses are authorized for your Membership scope.'),
    ).toBeInTheDocument();
    expect(
      screen.queryByText('The service is temporarily unavailable. Please try again shortly.'),
    ).not.toBeInTheDocument();
  });
});
