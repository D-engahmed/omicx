import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import {
  invalidationForEvents,
  parseStaffServerFrameText,
  validateContiguousEvents,
} from './realtime/protocol';
import { appRoutes } from './router';
import { installFetch, ORG_ID, OWNER_ME, OWNER_MEMBERSHIP_ID, renderRoute } from './test/workspace';

const NOTIFICATION_ONE_ID = 'a1111111-1111-4111-8111-111111111111';
const NOTIFICATION_TWO_ID = 'b2222222-2222-4222-8222-222222222222';
const CONVERSATION_ID = 'c3333333-3333-4333-8333-333333333333';

function notification(
  id: string,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  return {
    id,
    notification_type: 'conversation_queue',
    entity_type: 'conversation',
    entity_id: CONVERSATION_ID,
    metadata: { conversation_id: CONVERSATION_ID },
    is_read: false,
    read_at: null,
    created_at: '2026-12-28T10:00:00Z',
    ...overrides,
  };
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

class FakeBroadcastChannel {
  static channels = new Set<FakeBroadcastChannel>();
  readonly name: string;
  onmessage: ((event: MessageEvent) => void) | null = null;

  constructor(name: string) {
    this.name = name;
    FakeBroadcastChannel.channels.add(this);
  }

  postMessage(data: unknown) {
    for (const channel of FakeBroadcastChannel.channels) {
      if (channel !== this && channel.name === this.name) {
        channel.onmessage?.({ data } as MessageEvent);
      }
    }
  }

  close() {
    FakeBroadcastChannel.channels.delete(this);
    this.onmessage = null;
  }
}

class FakeLockManager {
  private held = false;
  private waiters: Array<() => void> = [];

  async request(
    _name: string,
    options: { ifAvailable?: boolean },
    callback: (lock: { name: string; mode: string } | null) => Promise<unknown>,
  ): Promise<unknown> {
    if (options.ifAvailable) {
      if (this.held) return callback(null);
      this.held = true;
      try {
        return await callback({ name: _name, mode: 'exclusive' });
      } finally {
        this.release();
      }
    }
    return new Promise((resolve) => {
      const run = async () => {
        this.held = true;
        try {
          resolve(await callback({ name: _name, mode: 'exclusive' }));
        } finally {
          this.release();
        }
      };
      if (!this.held) void run();
      else this.waiters.push(run);
    });
  }

  private release() {
    const next = this.waiters.shift();
    if (next) void next();
    else this.held = false;
  }
}

const originalLocks = Object.getOwnPropertyDescriptor(navigator, 'locks');

function forceSingleTabWithoutSocket() {
  vi.stubGlobal('WebSocket', undefined);
  vi.stubGlobal('BroadcastChannel', undefined);
  Object.defineProperty(navigator, 'locks', { configurable: true, value: undefined });
}

beforeEach(() => {
  FakeWebSocket.instances = [];
  FakeBroadcastChannel.channels.clear();
  window.localStorage.clear();
  window.sessionStorage.clear();
});

afterEach(() => {
  vi.unstubAllGlobals();
  if (originalLocks) {
    Object.defineProperty(navigator, 'locks', originalLocks);
  } else {
    Reflect.deleteProperty(navigator, 'locks');
  }
  window.localStorage.clear();
  window.sessionStorage.clear();
});

describe('staff realtime protocol', () => {
  it('parses sync frames, rejects malformed frames, and detects gaps or reordering', () => {
    const event = {
      event_id: 'e1111111-1111-4111-8111-111111111111',
      organization_id: ORG_ID,
      sequence: 4,
      event_type: 'conversation_queue',
      entity_type: 'conversation',
      entity_id: CONVERSATION_ID,
      entity_version: null,
      payload: { conversation_id: CONVERSATION_ID },
      created_at: '2026-12-28T10:00:00Z',
    };
    const frame = parseStaffServerFrameText(
      JSON.stringify({
        type: 'sync',
        events: [event],
        high_watermark: 4,
        has_more: false,
        resync_required: false,
      }),
    );
    expect(frame).toMatchObject({ type: 'sync', high_watermark: 4 });
    if (frame?.type !== 'sync') throw new Error('expected sync frame');
    expect(validateContiguousEvents(frame.events, 3)).toEqual({ ok: true, cursor: 4 });
    expect(validateContiguousEvents(frame.events, 4)).toEqual({
      ok: false,
      reason: 'out_of_order',
    });
    expect(validateContiguousEvents(frame.events, 2)).toEqual({ ok: false, reason: 'gap' });
    expect(invalidationForEvents(frame.events)).toEqual({
      notifications: true,
      inbox: true,
      conversationIds: [CONVERSATION_ID],
    });

    expect(parseStaffServerFrameText('not-json')).toBeNull();
    expect(parseStaffServerFrameText(JSON.stringify({ type: 'sync', events: [] }))).toBeNull();
    expect(
      parseStaffServerFrameText(JSON.stringify({ ...frame, events: [{ ...event, sequence: -1 }] })),
    ).toBeNull();
  });
});

describe('dashboard notifications and realtime', () => {
  it('lists notifications, updates the unread badge, and marks one and all read', async () => {
    forceSingleTabWithoutSocket();
    let items = [
      notification(NOTIFICATION_ONE_ID),
      notification(NOTIFICATION_TWO_ID, { notification_type: 'inbound_message' }),
    ];
    const { requests } = installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') {
        return {
          status: 200,
          body: {
            notifications: items,
            unread_count: items.filter((item) => !item.is_read).length,
          },
        };
      }
      if (request.path === `/api/v1/notifications/${NOTIFICATION_ONE_ID}/read`) {
        items = items.map((item) =>
          item.id === NOTIFICATION_ONE_ID
            ? { ...item, is_read: true, read_at: '2026-12-28T10:05:00Z' }
            : item,
        );
        return { status: 200, body: items[0] };
      }
      if (request.path === '/api/v1/notifications/read-all') {
        items = items.map((item) =>
          item.is_read ? item : { ...item, is_read: true, read_at: '2026-12-28T10:06:00Z' },
        );
        return { status: 200, body: { updated: 2, unread_count: 0 } };
      }
      return undefined;
    });

    renderRoute('/dashboard');

    const bell = await screen.findByRole('button', { name: 'Notifications, 2 unread' });
    expect(screen.getByText('2')).toBeInTheDocument();
    fireEvent.click(bell);
    expect(await screen.findByRole('dialog', { name: 'Notifications' })).toBeInTheDocument();
    expect(await screen.findByText('Conversation waiting in queue')).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole('button', { name: 'Mark Conversation waiting in queue as read' }),
    );
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Notifications, 1 unread' })).toBeInTheDocument();
    });
    expect(
      requests.some(
        (request) =>
          request.path === `/api/v1/notifications/${NOTIFICATION_ONE_ID}/read` &&
          request.method === 'POST',
      ),
    ).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: 'Mark all read' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Notifications' })).toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: 'Mark all read' })).toBeDisabled();
    expect(screen.queryByText('2')).not.toBeInTheDocument();
    expect(screen.getAllByText('Read').length).toBeGreaterThanOrEqual(2);
  });

  it('shows notification loading errors with a retry action', async () => {
    forceSingleTabWithoutSocket();
    let fail = true;
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') {
        if (fail) {
          return {
            status: 503,
            body: { error: { code: 'unavailable', message: 'Notifications unavailable' } },
          };
        }
        return { status: 200, body: { notifications: [], unread_count: 0 } };
      }
      return undefined;
    });

    renderRoute('/dashboard');
    fireEvent.click(await screen.findByRole('button', { name: 'Notifications' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The service is temporarily unavailable. Please try again shortly.',
    );

    fail = false;
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText("You're all caught up.")).toBeInTheDocument();
  });

  it('resyncs snapshots, applies live events contiguously, and recovers from gaps', async () => {
    vi.stubGlobal('WebSocket', FakeWebSocket);
    vi.stubGlobal('BroadcastChannel', undefined);
    Object.defineProperty(navigator, 'locks', { configurable: true, value: undefined });

    let items = [notification(NOTIFICATION_ONE_ID)];
    let notificationFetches = 0;
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') {
        notificationFetches += 1;
        return {
          status: 200,
          body: {
            notifications: items,
            unread_count: items.filter((item) => !item.is_read).length,
          },
        };
      }
      return undefined;
    });

    renderRoute('/dashboard');
    expect(
      await screen.findByRole('button', { name: 'Notifications, 1 unread' }),
    ).toBeInTheDocument();
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(1));
    const socket = FakeWebSocket.instances[0];
    socket.open();
    expect(JSON.parse(socket.sent[0])).toEqual({ type: 'subscribe' });

    socket.receive({
      type: 'sync',
      events: [],
      high_watermark: 7,
      has_more: false,
      resync_required: true,
    });
    await waitFor(() => {
      expect(socket.sent.some((raw) => raw === JSON.stringify({ type: 'sync', cursor: 7 }))).toBe(
        true,
      );
    });
    await waitFor(() => expect(notificationFetches).toBeGreaterThanOrEqual(2));
    const persistedAfterResync = Object.entries(window.localStorage).find(([key]) =>
      key.startsWith(`omicx:realtime-cursor:membership:${OWNER_MEMBERSHIP_ID}`),
    );
    expect(persistedAfterResync?.[1]).toBe('7');

    items = [notification(NOTIFICATION_TWO_ID), ...items];
    socket.receive({
      type: 'sync',
      events: [
        {
          event_id: 'e2222222-2222-4222-8222-222222222222',
          organization_id: ORG_ID,
          sequence: 8,
          event_type: 'conversation_queue',
          entity_type: 'notification',
          entity_id: NOTIFICATION_TWO_ID,
          entity_version: null,
          payload: { notification_id: NOTIFICATION_TWO_ID, conversation_id: CONVERSATION_ID },
          created_at: '2026-12-28T10:01:00Z',
        },
      ],
      high_watermark: 8,
      has_more: false,
      resync_required: false,
    });
    expect(
      await screen.findByRole('button', { name: 'Notifications, 2 unread' }),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(socket.sent.at(-1)).toBe(JSON.stringify({ type: 'ack', cursor: 8 }));
    });

    const fetchesBeforeGap = notificationFetches;
    socket.receive({
      type: 'sync',
      events: [
        {
          event_id: 'e3333333-3333-4333-8333-333333333333',
          organization_id: ORG_ID,
          sequence: 10,
          event_type: 'conversation_queue',
          entity_type: 'notification',
          entity_id: NOTIFICATION_TWO_ID,
          entity_version: null,
          payload: { notification_id: NOTIFICATION_TWO_ID, conversation_id: CONVERSATION_ID },
          created_at: '2026-12-28T10:02:00Z',
        },
      ],
      high_watermark: 10,
      has_more: false,
      resync_required: false,
    });
    await waitFor(() => {
      expect(notificationFetches).toBeGreaterThanOrEqual(fetchesBeforeGap + 1);
      expect(socket.sent.some((raw) => raw === JSON.stringify({ type: 'sync', cursor: 10 }))).toBe(
        true,
      );
    });
  });

  it('elects one tab leader, broadcasts follower updates, and fails over on the shared cursor', async () => {
    vi.stubGlobal('WebSocket', FakeWebSocket);
    vi.stubGlobal('BroadcastChannel', FakeBroadcastChannel);
    const lockManager = new FakeLockManager();
    Object.defineProperty(navigator, 'locks', {
      configurable: true,
      value: lockManager,
    });

    let items: Record<string, unknown>[] = [];
    let notificationFetches = 0;
    installFetch((request) => {
      if (request.path === '/api/v1/me') return OWNER_ME;
      if (request.path === '/api/v1/notifications?limit=50') {
        notificationFetches += 1;
        return {
          status: 200,
          body: {
            notifications: items,
            unread_count: items.filter((item) => !item.is_read).length,
          },
        };
      }
      return undefined;
    });

    const first = render(
      <App
        router={createMemoryRouter(appRoutes, {
          initialEntries: ['/dashboard'],
        })}
      />,
    );
    await waitFor(() => expect(notificationFetches).toBe(1));
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(1));
    const leaderSocket = FakeWebSocket.instances[0];
    leaderSocket.open();
    expect(JSON.parse(leaderSocket.sent[0])).toEqual({ type: 'subscribe' });
    leaderSocket.receive({
      type: 'sync',
      events: [],
      high_watermark: 3,
      has_more: false,
      resync_required: true,
    });
    await waitFor(() => {
      expect(leaderSocket.sent).toContain(JSON.stringify({ type: 'sync', cursor: 3 }));
    });
    leaderSocket.receive({
      type: 'sync',
      events: [],
      high_watermark: 3,
      has_more: false,
      resync_required: false,
    });
    await waitFor(() => {
      expect(leaderSocket.sent).toContain(JSON.stringify({ type: 'ack', cursor: 3 }));
    });

    const second = render(
      <App
        router={createMemoryRouter(appRoutes, {
          initialEntries: ['/dashboard'],
        })}
      />,
    );
    await waitFor(() => expect(notificationFetches).toBe(2));
    expect(FakeWebSocket.instances).toHaveLength(1);

    items = [notification(NOTIFICATION_ONE_ID)];
    leaderSocket.receive({
      type: 'sync',
      events: [
        {
          event_id: 'e4444444-4444-4444-8444-444444444444',
          organization_id: ORG_ID,
          sequence: 4,
          event_type: 'conversation_queue',
          entity_type: 'notification',
          entity_id: NOTIFICATION_ONE_ID,
          entity_version: null,
          payload: { notification_id: NOTIFICATION_ONE_ID, conversation_id: CONVERSATION_ID },
          created_at: '2026-12-28T10:03:00Z',
        },
      ],
      high_watermark: 4,
      has_more: false,
      resync_required: false,
    });
    await waitFor(() => {
      expect(screen.getAllByRole('button', { name: 'Notifications, 1 unread' })).toHaveLength(2);
    });
    const cursorKey = `omicx:realtime-cursor:membership:${OWNER_MEMBERSHIP_ID}:shared`;
    await waitFor(() => expect(window.localStorage.getItem(cursorKey)).toBe('4'));

    first.unmount();
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(2));
    const failedOverSocket = FakeWebSocket.instances[1];
    failedOverSocket.open();
    expect(JSON.parse(failedOverSocket.sent[0])).toEqual({
      type: 'subscribe',
      cursor: 4,
    });
    expect(second.container).toBeTruthy();
  });
});
