import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import {
  BRIDGE_PROTOCOL,
  isValidVisitorToken,
  parseExplicitOrigin,
  validateBridgeResponse,
} from './bridge';
import i18n from './i18n';

const PUBLIC_ID = '2f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7081';
const HOST_ORIGIN = 'https://shop.example';
const VISITOR_TOKEN = 'A'.repeat(43);

function jsonResponse(status: number, body: unknown) {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
  } as Response;
}

function bootstrapBody(overrides: Record<string, unknown> = {}) {
  return {
    public_id: PUBLIC_ID,
    status: 'active',
    lifecycle_state: 'active',
    reason: null,
    display_name: 'Acme Support',
    primary_color: '#2457C5',
    welcome_message: 'Welcome to Acme Support.',
    logo_url: null,
    allowed_origins: [HOST_ORIGIN],
    ...overrides,
  };
}

function setLocation(hostOrigin: string | null = HOST_ORIGIN, publicId = PUBLIC_ID) {
  const params = new URLSearchParams({ public_id: publicId });
  if (hostOrigin !== null) params.set('host_origin', hostOrigin);
  window.history.replaceState({}, '', `/?${params.toString()}`);
}

class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: FakeWebSocket[] = [];

  readonly url: string;
  readyState = FakeWebSocket.CONNECTING;
  sent: string[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(url: string) {
    this.url = url;
    FakeWebSocket.instances.push(this);
  }

  send(data: string) {
    this.sent.push(String(data));
  }

  close(code = 1000, reason = '') {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.({ code, reason } as CloseEvent);
  }

  open() {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.();
  }

  receive(frame: unknown) {
    this.onmessage?.({ data: JSON.stringify(frame) } as MessageEvent);
  }

  serverClose(code: number, reason = '') {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.({ code, reason } as CloseEvent);
  }
}

function installWidgetFetch(handlers: {
  bootstrap?: () => Response;
  session?: () => Response;
  messages?: (init?: RequestInit, url?: string) => Response;
  send?: (body: unknown, headers: Headers) => Response;
  realtimeTicket?: (headers: Headers) => Response;
}) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === 'string' ? input : input.toString();
    const headers = new Headers(init?.headers);
    if (url.endsWith('/bootstrap')) {
      return (handlers.bootstrap ?? (() => jsonResponse(200, bootstrapBody())))();
    }
    if (url.endsWith('/session')) {
      return (
        handlers.session ??
        (() =>
          jsonResponse(200, {
            visitor_token: VISITOR_TOKEN,
            created: true,
            is_test: false,
            expires_at: '2027-01-24T00:00:00Z',
            conversation_id: '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082',
            conversation_status: 'open',
            is_activation_test: false,
          }))
      )();
    }
    if (url.endsWith('/realtime-ticket') && init?.method === 'POST') {
      return (
        handlers.realtimeTicket ??
        (() =>
          jsonResponse(503, {
            error: { code: 'temporarily_unavailable', message: 'Realtime unavailable' },
          }))
      )(headers);
    }
    if (url.includes('/messages') && (init?.method ?? 'GET') === 'GET') {
      return (
        handlers.messages ??
        (() =>
          jsonResponse(200, {
            conversation_id: null,
            conversation_status: null,
            is_activation_test: false,
            messages: [],
          }))
      )(init, url);
    }
    if (url.includes('/messages') && init?.method === 'POST') {
      const body = JSON.parse(String(init.body)) as { body: string };
      if (handlers.send) return handlers.send(body, headers);
      return jsonResponse(201, {
        conversation_id: '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082',
        conversation_status: 'open',
        is_activation_test: false,
        message: {
          id: '4f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7083',
          direction: 'inbound',
          author_type: 'visitor',
          body: body.body,
          delivery_status: null,
          created_at: '2026-12-25T10:00:00Z',
        },
      });
    }
    throw new Error(`Unexpected request ${init?.method ?? 'GET'} ${url}`);
  });
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

describe('OMICX Website Chat widget', () => {
  afterEach(async () => {
    vi.unstubAllGlobals();
    await i18n.changeLanguage('en');
    document.documentElement.lang = 'en';
    document.documentElement.dir = 'ltr';
    document.title = 'OMICX Website Chat';
    window.history.replaceState({}, '', '/');
  });

  it('renders configured branding in English and switches to Arabic RTL', async () => {
    setLocation();
    installWidgetFetch({});
    render(<App />);

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Acme Support' }),
    ).toBeInTheDocument();
    expect(screen.getByText('Welcome to Acme Support.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'English' })).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() => {
      expect(document.documentElement).toHaveAttribute('lang', 'en');
      expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    });

    fireEvent.click(screen.getByRole('button', { name: 'العربية' }));

    await waitFor(() => {
      expect(document.documentElement).toHaveAttribute('lang', 'ar');
      expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    });
    expect(screen.getByLabelText('الرسالة')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'العربية' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('sends visitor messages with the first-party session token and displays agent replies', async () => {
    setLocation();
    let visitorMessageSent = false;
    const fetchMock = installWidgetFetch({
      messages: () =>
        jsonResponse(200, {
          conversation_id: '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082',
          conversation_status: 'open',
          is_activation_test: false,
          messages: visitorMessageSent
            ? [
                {
                  id: '4f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7083',
                  direction: 'inbound',
                  author_type: 'visitor',
                  body: 'Hello',
                  delivery_status: null,
                  created_at: '2026-12-25T10:00:00Z',
                },
                {
                  id: '5f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7084',
                  direction: 'outbound',
                  author_type: 'agent',
                  body: 'مرحبًا بك',
                  delivery_status: 'delivered',
                  created_at: '2026-12-25T10:01:00Z',
                },
              ]
            : [],
        }),
      send: (body, headers) => {
        visitorMessageSent = true;
        expect(body).toEqual({ body: '  Hello  '.trim() });
        expect(headers.get('X-OMICX-Visitor-Token')).toBe(VISITOR_TOKEN);
        expect(headers.get('X-OMICX-Host-Origin')).toBe(HOST_ORIGIN);
        return jsonResponse(201, {
          conversation_id: '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082',
          conversation_status: 'open',
          is_activation_test: false,
          message: {
            id: '4f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7083',
            direction: 'inbound',
            author_type: 'visitor',
            body: 'Hello',
            delivery_status: null,
            created_at: '2026-12-25T10:00:00Z',
          },
        });
      },
    });
    render(<App />);

    const input = await screen.findByLabelText('Message');
    fireEvent.change(input, { target: { value: '  Hello  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByText('مرحبًا بك')).toBeInTheDocument();
    expect(screen.getByText('You')).toBeInTheDocument();
    expect(screen.getByText('Support')).toBeInTheDocument();
    await waitFor(() => {
      const sessionCall = fetchMock.mock.calls.find(([url]) => String(url).endsWith('/session'));
      expect(sessionCall?.[1]?.headers).toMatchObject({ 'X-OMICX-Host-Origin': HOST_ORIGIN });
    });
  });

  it('shows a generic unavailable state without leaking widget configuration when suspended', async () => {
    setLocation();
    installWidgetFetch({
      bootstrap: () =>
        jsonResponse(
          200,
          bootstrapBody({
            status: 'unavailable',
            lifecycle_state: 'suspended',
            reason: 'channel_suspended',
            display_name: null,
            primary_color: null,
            welcome_message: null,
            logo_url: null,
            allowed_origins: [],
          }),
        ),
    });
    render(<App />);

    expect(await screen.findByRole('heading', { name: 'Chat is unavailable' })).toBeInTheDocument();
    expect(screen.queryByText('Acme Support')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Message')).not.toBeInTheDocument();
  });

  it('recovers from an expired visitor session only through an explicit new chat', async () => {
    setLocation();
    let sessionCalls = 0;
    let firstMessagesCall = true;
    installWidgetFetch({
      session: () => {
        sessionCalls += 1;
        return jsonResponse(200, {
          visitor_token: VISITOR_TOKEN,
          created: true,
          is_test: false,
          expires_at: '2027-01-24T00:00:00Z',
          conversation_id: null,
          conversation_status: null,
          is_activation_test: false,
        });
      },
      messages: () => {
        if (firstMessagesCall) {
          firstMessagesCall = false;
          return jsonResponse(401, {
            error: { code: 'visitor_session_invalid', message: 'expired' },
          });
        }
        return jsonResponse(200, {
          conversation_id: '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082',
          conversation_status: 'open',
          is_activation_test: false,
          messages: [],
        });
      },
    });
    render(<App />);

    expect(
      await screen.findByRole('heading', { name: 'Your chat session expired' }),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('Message')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Start a new chat' }));

    expect(await screen.findByLabelText('Message')).toBeInTheDocument();
    expect(sessionCalls).toBe(2);
  });

  it('issues a single-use realtime ticket, subscribes from the canonical cursor, and deduplicates events', async () => {
    FakeWebSocket.instances = [];
    setLocation();
    vi.stubGlobal('WebSocket', FakeWebSocket);
    const conversationId = '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082';
    const firstMessageId = '4f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7083';
    const replyMessageId = '5f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7084';
    const ticketRequest: { headers: Headers | null } = { headers: null };
    const messageUrls: string[] = [];
    const fetchMock = installWidgetFetch({
      messages: (_init, url = '') => {
        messageUrls.push(url);
        const parsed = new URL(url, 'http://localhost');
        const after = parsed.searchParams.get('after_message_id');
        const messages = [
          {
            id: firstMessageId,
            direction: 'inbound',
            author_type: 'visitor',
            body: 'Hello',
            delivery_status: null,
            created_at: '2026-12-25T10:00:00Z',
          },
          {
            id: replyMessageId,
            direction: 'outbound',
            author_type: 'agent',
            body: 'Agent reply',
            delivery_status: 'delivered',
            created_at: '2026-12-25T10:01:00Z',
          },
        ];
        return jsonResponse(200, {
          conversation_id: conversationId,
          conversation_status: 'open',
          is_activation_test: false,
          messages:
            after === null ? [messages[0]] : after === firstMessageId ? messages : [messages[1]],
        });
      },
      realtimeTicket: (headers) => {
        ticketRequest.headers = headers;
        return jsonResponse(200, {
          ticket: 'B'.repeat(43),
          expires_at: '2026-12-28T10:01:00Z',
        });
      },
    });

    render(<App />);
    expect(await screen.findByText('Hello')).toBeInTheDocument();
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(1));
    const socket = FakeWebSocket.instances[0];
    expect(socket.url).toContain(`/api/v1/public/website-chat/realtime?ticket=${'B'.repeat(43)}`);
    expect(socket.url).not.toContain(VISITOR_TOKEN);
    const ticketCall = fetchMock.mock.calls.find(([url]) =>
      String(url).endsWith('/realtime-ticket'),
    );
    expect(ticketCall?.[1]?.method).toBe('POST');
    expect(ticketRequest.headers?.get('X-OMICX-Visitor-Token')).toBe(VISITOR_TOKEN);
    expect(ticketRequest.headers?.get('X-OMICX-Host-Origin')).toBe(HOST_ORIGIN);

    socket.open();
    expect(JSON.parse(socket.sent[0])).toEqual({
      type: 'subscribe',
      after_message_id: firstMessageId,
    });
    expect(await screen.findByText('Live updates connected')).toBeInTheDocument();

    socket.receive({ conversation_id: conversationId, message_id: replyMessageId });
    expect(await screen.findByText('Agent reply')).toBeInTheDocument();
    await waitFor(() => {
      expect(messageUrls.some((url) => url.includes(`after_message_id=${firstMessageId}`))).toBe(
        true,
      );
    });

    socket.receive({ conversation_id: conversationId, message_id: replyMessageId });
    await waitFor(() => {
      expect(messageUrls.some((url) => url.includes(`after_message_id=${replyMessageId}`))).toBe(
        true,
      );
    });
    expect(screen.getAllByText('Agent reply')).toHaveLength(1);
    expect(screen.getAllByText('Hello')).toHaveLength(1);
  });

  it('closes a resolved conversation and an expired visitor session without reconnecting', async () => {
    FakeWebSocket.instances = [];
    setLocation();
    vi.stubGlobal('WebSocket', FakeWebSocket);
    const conversationId = '3f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7082';
    installWidgetFetch({
      messages: () =>
        jsonResponse(200, {
          conversation_id: conversationId,
          conversation_status: 'open',
          is_activation_test: false,
          messages: [
            {
              id: '4f0c1b6a-7d8e-4f10-9a2b-3c4d5e6f7083',
              direction: 'inbound',
              author_type: 'visitor',
              body: 'Hello',
              delivery_status: null,
              created_at: '2026-12-25T10:00:00Z',
            },
          ],
        }),
      realtimeTicket: () =>
        jsonResponse(200, {
          ticket: 'C'.repeat(43),
          expires_at: '2026-12-28T10:01:00Z',
        }),
    });

    const { unmount } = render(<App />);
    expect(await screen.findByText('Hello')).toBeInTheDocument();
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(1));
    const resolvedSocket = FakeWebSocket.instances[0];
    resolvedSocket.open();
    resolvedSocket.serverClose(4409, 'conversation_resolved');
    expect(await screen.findByText(/This conversation was resolved/)).toBeInTheDocument();
    expect(FakeWebSocket.instances).toHaveLength(1);
    unmount();

    FakeWebSocket.instances = [];
    render(<App />);
    expect(await screen.findByText('Hello')).toBeInTheDocument();
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(1));
    const expiredSocket = FakeWebSocket.instances[0];
    expiredSocket.open();
    expiredSocket.serverClose(4401, 'visitor_session_invalid');
    expect(
      await screen.findByRole('heading', { name: 'Your chat session expired' }),
    ).toBeInTheDocument();
    expect(FakeWebSocket.instances).toHaveLength(1);
  });

  it('rejects forged, mismatched, wildcard, and wrong-scope bridge messages', () => {
    const parent = window;
    const expected = {
      publicId: PUBLIC_ID,
      requestId: 'request-1',
      eventOrigin: HOST_ORIGIN,
      eventSource: parent as MessageEventSource,
      parentSource: parent,
    };
    const valid = {
      protocol: BRIDGE_PROTOCOL,
      type: 'visitor-token-response',
      public_id: PUBLIC_ID,
      request_id: 'request-1',
      host_origin: HOST_ORIGIN,
      token: VISITOR_TOKEN,
    };
    expect(validateBridgeResponse(valid, expected)).toEqual({
      hostOrigin: HOST_ORIGIN,
      token: VISITOR_TOKEN,
    });
    expect(validateBridgeResponse(valid, { ...expected, eventSource: null })).toBeNull();
    expect(validateBridgeResponse(valid, { ...expected, parentSource: null })).toBeNull();
    expect(
      validateBridgeResponse({ ...valid, host_origin: 'https://evil.example' }, expected),
    ).toBeNull();
    expect(validateBridgeResponse({ ...valid, request_id: 'other' }, expected)).toBeNull();
    expect(validateBridgeResponse({ ...valid, public_id: 'other' }, expected)).toBeNull();
    expect(validateBridgeResponse({ ...valid, protocol: 'other' }, expected)).toBeNull();
    expect(validateBridgeResponse({ ...valid, token: 'short' }, expected)).toBeNull();
    expect(validateBridgeResponse({ ...valid, token: undefined }, expected)).toEqual({
      hostOrigin: HOST_ORIGIN,
      token: null,
    });
    expect(isValidVisitorToken(VISITOR_TOKEN)).toBe(true);
    expect(isValidVisitorToken('*'.repeat(43))).toBe(false);
    expect(parseExplicitOrigin('https://shop.example')).toBe(HOST_ORIGIN);
    expect(parseExplicitOrigin('https://shop.example/path')).toBeNull();
    expect(parseExplicitOrigin('http://shop.example')).toBeNull();
    expect(parseExplicitOrigin('*')).toBeNull();
  });
});
