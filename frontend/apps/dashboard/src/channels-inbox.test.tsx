import { fireEvent, screen, waitFor } from '@testing-library/react';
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
  renderRoute,
  SUPPORT_MEMBERSHIP_ID,
  TEAM_ID,
  team,
} from './test/workspace';

const CHANNEL_ID = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
const WHATSAPP_ID = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
const CONVERSATION_ID = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const MESSAGE_ID = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';

afterEach(() => {
  vi.unstubAllGlobals();
});

function websiteChannel(overrides: Record<string, unknown> = {}) {
  return {
    id: CHANNEL_ID,
    organization_id: ORG_ID,
    client_business_id: BUSINESS_ID,
    channel_type: 'website_chat',
    lifecycle_state: 'active',
    display_name: 'Website Chat',
    default_team_id: TEAM_ID,
    health_state: 'healthy',
    health_issues: [],
    has_credentials: false,
    allowed_origins: ['https://shop.example'],
    public_id: '2f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7081',
    widget_display_name: 'Acme Support',
    widget_primary_color: '#2457C5',
    widget_welcome_message: 'Welcome',
    widget_logo_url: null,
    created_at: '2026-12-25T09:00:00Z',
    updated_at: '2026-12-25T09:00:00Z',
    latest_activation_test: null,
    ...overrides,
  };
}

function whatsappChannel(overrides: Record<string, unknown> = {}) {
  return {
    id: WHATSAPP_ID,
    organization_id: ORG_ID,
    client_business_id: BUSINESS_ID,
    channel_type: 'whatsapp',
    lifecycle_state: 'pending_verification',
    display_name: 'WhatsApp Sales',
    default_team_id: TEAM_ID,
    health_state: 'degraded',
    health_issues: ['verification_pending'],
    has_credentials: true,
    allowed_origins: [],
    public_id: null,
    whatsapp_phone_number_id: '123456789',
    whatsapp_waba_id: '987654321',
    created_at: '2026-12-25T09:00:00Z',
    updated_at: '2026-12-25T09:30:00Z',
    latest_activation_test: null,
    ...overrides,
  };
}

describe('OMICX channels, inbox, and routing exception operations', () => {
  it('renders navigation only from server permissions for Step 04 pages', async () => {
    installFetch((request) => {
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
      return undefined;
    });
    renderRoute('/dashboard');

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Northwind Support' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Inbox' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Channels' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Routing exceptions' })).not.toBeInTheDocument();
  });

  it('configures Website Chat, runs WhatsApp verification with a one-time code, and gates disconnect by reason', async () => {
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/channels' && request.method === 'GET') {
        return { status: 200, body: [websiteChannel(), whatsappChannel()] };
      }
      if (request.path === '/api/v1/client-businesses') {
        return { status: 200, body: [business()] };
      }
      if (request.path === '/api/v1/teams') {
        return { status: 200, body: [team()] };
      }
      if (
        request.path === `/api/v1/channels/${CHANNEL_ID}/website-chat` &&
        request.method === 'PUT'
      ) {
        return { status: 200, body: websiteChannel() };
      }
      if (
        request.path === `/api/v1/channels/${WHATSAPP_ID}/verification` &&
        request.method === 'POST'
      ) {
        return {
          status: 200,
          body: {
            activation_test_id: 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
            channel_type: 'whatsapp',
            lifecycle_state: 'pending_verification',
            expires_at: '2026-12-25T10:10:00Z',
            activation_code: '01234567',
            test_recipient_phone: '201001234567',
          },
        };
      }
      if (request.path.startsWith('/api/v1/channels/') && request.method === 'GET') {
        return { status: 200, body: [websiteChannel(), whatsappChannel()] };
      }
      return undefined;
    });
    renderRoute('/channels');

    expect(await screen.findByRole('heading', { name: 'Website Chat' })).toBeInTheDocument();
    expect(screen.getByText('Stored (never returned)')).toBeInTheDocument();
    expect(screen.queryByDisplayValue(/access token/i)).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Widget display name'), {
      target: { value: 'Acme Help' },
    });
    fireEvent.change(screen.getByLabelText(/Allowed HTTPS origins/), {
      target: { value: 'https://shop.example\nhttps://help.example' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save Website Chat configuration' }));

    await waitFor(() => {
      const call = requests.find(
        (request) =>
          request.path === `/api/v1/channels/${CHANNEL_ID}/website-chat` &&
          request.method === 'PUT',
      );
      expect(call?.body).toMatchObject({
        widget_display_name: 'Acme Help',
        allowed_origins: ['https://shop.example', 'https://help.example'],
      });
    });

    fireEvent.change(screen.getByLabelText('Authorized test recipient number'), {
      target: { value: '+201001234567' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Start WhatsApp verification' }));

    expect(await screen.findByText('01234567')).toBeInTheDocument();
    expect(screen.getByText(/WhatsApp activation code \(shown once\)/)).toBeInTheDocument();

    const disconnectButtons = screen.getAllByRole('button', { name: 'Disconnect channel' });
    for (const button of disconnectButtons) {
      expect(button).toBeDisabled();
    }
    fireEvent.change(screen.getAllByLabelText(/Reason for suspension or disconnection/)[1], {
      target: { value: 'operator_request' },
    });
    expect(screen.getAllByRole('button', { name: 'Disconnect channel' })[1]).toBeEnabled();
  });

  it('blocks replies outside the WhatsApp window and requires explicit retry confirmation for Delivery Unknown', async () => {
    const message = {
      id: MESSAGE_ID,
      conversation_id: CONVERSATION_ID,
      direction: 'outbound',
      author_type: 'agent',
      author_email: 'owner@example.com',
      body: 'Your order is ready.',
      delivery_status: 'delivery_unknown',
      attempt_count: 1,
      last_error_code: 'provider_network_timeout',
      queue_released_at: null,
      queue_release_reason: null,
      can_retry: true,
      can_skip: true,
      created_at: '2026-12-25T09:40:00Z',
      updated_at: '2026-12-25T09:40:05Z',
    };
    const detail = {
      conversation: {
        id: CONVERSATION_ID,
        organization_id: ORG_ID,
        client_business_id: BUSINESS_ID,
        channel_connection_id: WHATSAPP_ID,
        channel_type: 'whatsapp',
        channel_display_name: 'WhatsApp Sales',
        channel_lifecycle_state: 'active',
        team_id: TEAM_ID,
        team_name: 'Support',
        participant_type: 'customer',
        participant_detail: '+201001234567',
        assigned_membership_id: OWNER_MEMBERSHIP_ID,
        assigned_to_email: 'owner@example.com',
        status: 'open',
        is_activation_test: false,
        whatsapp_window_open: false,
        whatsapp_reply_window_expires_at: '2026-12-25T09:00:00Z',
        last_inbound_at: '2026-12-24T09:00:00Z',
        last_message_at: '2026-12-25T09:40:00Z',
        last_message_body: 'Your order is ready.',
        last_message_direction: 'outbound',
        created_at: '2026-12-24T09:00:00Z',
        updated_at: '2026-12-25T09:40:05Z',
        version: 2,
      },
      messages: [message],
      attempts: [
        {
          id: 'ffffffff-ffff-4fff-8fff-ffffffffffff',
          message_id: MESSAGE_ID,
          attempt_no: 1,
          state: 'delivery_unknown',
          provider_message_id: null,
          error_code: 'provider_network_timeout',
          started_at: '2026-12-25T09:40:00Z',
          provider_accepted_at: null,
          finished_at: '2026-12-25T09:40:05Z',
          updated_at: '2026-12-25T09:40:05Z',
        },
      ],
      transferable_teams: [],
      eligible_handlers: [
        {
          membership_id: OWNER_MEMBERSHIP_ID,
          email: 'owner@example.com',
          role: 'owner',
        },
        {
          membership_id: SUPPORT_MEMBERSHIP_ID,
          email: 'support@example.com',
          role: 'support_agent',
        },
      ],
    };
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === `/api/v1/conversations/${CONVERSATION_ID}`) {
        return { status: 200, body: detail };
      }
      if (request.path === `/api/v1/teams?client_business_id=${BUSINESS_ID}`) {
        return { status: 200, body: [team()] };
      }
      if (request.path === '/api/v1/memberships') {
        return { status: 200, body: [] };
      }
      if (
        request.path === `/api/v1/conversations/${CONVERSATION_ID}/messages/${MESSAGE_ID}/retry` &&
        request.method === 'POST'
      ) {
        return { status: 201, body: { ...message, can_retry: false, can_skip: false } };
      }
      return undefined;
    });
    renderRoute(`/inbox/${CONVERSATION_ID}`);

    expect(await screen.findByText('Your order is ready.')).toBeInTheDocument();
    expect(screen.getByText('Delivery Unknown')).toBeInTheDocument();
    expect(screen.getByText(/OMICX will not resend automatically/)).toBeInTheDocument();
    expect(screen.getByLabelText('Message body')).toBeDisabled();
    expect(screen.getByText(/WhatsApp 24-hour service window is closed/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Retry as new attempt' }));
    expect(requests.some((request) => request.path.endsWith('/retry'))).toBe(false);
    const confirmButton = screen.getByRole('button', {
      name: 'Confirm retry as new attempt (may duplicate)',
    });
    expect(confirmButton).toBeInTheDocument();

    fireEvent.click(confirmButton);

    await waitFor(() => {
      const retryCall = requests.find((request) => request.path.endsWith('/retry'));
      expect(retryCall?.method).toBe('POST');
    });
  });

  it('lists terminal routing exceptions without replay controls', async () => {
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/routing-exceptions') {
        return {
          status: 200,
          body: [
            {
              id: '12121212-1212-4121-8121-121212121212',
              organization_id: ORG_ID,
              client_business_id: BUSINESS_ID,
              channel_connection_id: WHATSAPP_ID,
              event_id: null,
              reason_code: 'unknown_channel',
              diagnostic: 'No channel connection matched the inbound phone number ID.',
              created_at: '2026-12-25T09:00:00Z',
              payload_purge_after: '2027-01-24T09:00:00Z',
            },
          ],
        };
      }
      return undefined;
    });
    renderRoute('/routing-exceptions');

    expect(await screen.findByRole('heading', { name: 'Unknown channel' })).toBeInTheDocument();
    expect(screen.getByText(/never auto-replay/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Replay/i })).not.toBeInTheDocument();
  });
});
