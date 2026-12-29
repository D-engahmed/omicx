import { API_ROUTES, type NotificationResponse } from '@omicx/api-client';
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  listNotifications,
  markAllNotificationsRead as markAllNotificationsReadRequest,
  markNotificationRead as markNotificationReadRequest,
} from '../api';
import { useAuth } from '../auth';
import { describeError } from '../validation';
import { getOrCreateTabId, loadRealtimeCursor, saveRealtimeCursor } from './cursorStore';
import {
  invalidationForEvents,
  parseStaffServerFrameText,
  type RealtimeInvalidation,
  type StaffServerFrame,
  validateContiguousEvents,
} from './protocol';

export type RealtimeStatus =
  | 'disabled'
  | 'connecting'
  | 'live'
  | 'reconnecting'
  | 'resyncing'
  | 'unavailable'
  | 'unauthorized'
  | 'authorization_changed';

interface RealtimeContextValue {
  status: RealtimeStatus;
  lastSyncedAt: string | null;
  notifications: NotificationResponse[];
  unreadCount: number;
  notificationsLoading: boolean;
  notificationsError: string | null;
  actionError: string | null;
  pendingReadIds: ReadonlySet<string>;
  markingAllRead: boolean;
  refreshNotifications: () => Promise<void>;
  markNotificationRead: (notificationId: string) => Promise<void>;
  markAllNotificationsRead: () => Promise<void>;
  clearNotificationActionError: () => void;
  subscribeInvalidation: (listener: (invalidation: RealtimeInvalidation) => void) => () => void;
}

const RealtimeContext = createContext<RealtimeContextValue | null>(null);
const NOTIFICATION_PAGE_LIMIT = 50;
const RECONNECT_BASE_MS = 1000;
const RECONNECT_MAX_MS = 15000;
const HANDSHAKE_TIMEOUT_MS = 10000;
const MAX_RESYNC_ATTEMPTS = 5;
const MAX_BROADCAST_CONVERSATION_IDS = 50;

function hasInvalidation(invalidation: RealtimeInvalidation): boolean {
  return (
    invalidation.notifications || invalidation.inbox || invalidation.conversationIds.length > 0
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function parseBroadcastInvalidation(
  data: unknown,
  membershipId: string,
): RealtimeInvalidation | null {
  if (!isRecord(data) || data.type !== 'omicx-realtime-invalidate') return null;
  if (data.membershipId !== membershipId || !isRecord(data.invalidation)) return null;
  const raw = data.invalidation;
  if (typeof raw.notifications !== 'boolean' || typeof raw.inbox !== 'boolean') return null;
  if (!Array.isArray(raw.conversationIds)) return null;
  const conversationIds: string[] = [];
  for (const value of raw.conversationIds) {
    if (typeof value !== 'string' || value.length === 0) return null;
    if (
      conversationIds.length < MAX_BROADCAST_CONVERSATION_IDS &&
      !conversationIds.includes(value)
    ) {
      conversationIds.push(value);
    }
  }
  return {
    notifications: raw.notifications,
    inbox: raw.inbox,
    conversationIds,
  };
}

function parseBroadcastStatus(data: unknown, membershipId: string): RealtimeStatus | null {
  if (!isRecord(data) || data.type !== 'omicx-realtime-status') return null;
  if (data.membershipId !== membershipId) return null;
  if (
    data.status === 'live' ||
    data.status === 'reconnecting' ||
    data.status === 'resyncing' ||
    data.status === 'connecting'
  ) {
    return data.status;
  }
  return null;
}

function buildRealtimeWebSocketUrl(): string {
  const configured = (import.meta.env.VITE_API_BASE_URL as string | undefined)?.replace(/\/$/, '');
  const base =
    configured !== undefined && configured !== ''
      ? new URL(configured, window.location.origin)
      : new URL(window.location.origin);
  const protocol = base.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${base.host}${API_ROUTES.realtimeWebsocket}`;
}

function waitForAbort(signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    signal.addEventListener('abort', () => resolve(), { once: true });
  });
}

function nextReconnectDelay(attempt: number): number {
  const base = Math.min(RECONNECT_MAX_MS, RECONNECT_BASE_MS * 2 ** Math.min(attempt, 4));
  return base + Math.floor(Math.random() * Math.min(500, Math.max(100, Math.floor(base / 4))));
}

export function RealtimeProvider({
  membershipId,
  children,
}: {
  membershipId: string | null;
  children: ReactNode;
}) {
  const { refresh: refreshAuth } = useAuth();
  const [status, setStatus] = useState<RealtimeStatus>(
    membershipId === null ? 'disabled' : 'connecting',
  );
  const [lastSyncedAt, setLastSyncedAt] = useState<string | null>(null);
  const [notifications, setNotifications] = useState<NotificationResponse[]>([]);
  const [unreadCount, setUnreadCount] = useState(0);
  const [notificationsLoading, setNotificationsLoading] = useState(false);
  const [notificationsError, setNotificationsError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pendingReadIds, setPendingReadIds] = useState<ReadonlySet<string>>(new Set());
  const [markingAllRead, setMarkingAllRead] = useState(false);

  const mountedRef = useRef(true);
  const membershipIdRef = useRef(membershipId);
  const notificationsRef = useRef<NotificationResponse[]>([]);
  const refreshChainRef = useRef<Promise<void>>(Promise.resolve());
  const pendingReadRef = useRef(new Set<string>());
  const markingAllReadRef = useRef(false);
  const mutationVersionRef = useRef(0);
  const listenersRef = useRef(new Set<(invalidation: RealtimeInvalidation) => void>());
  const refreshNotificationsRef = useRef<(() => Promise<void>) | null>(null);
  const refreshAuthRef = useRef(refreshAuth);

  membershipIdRef.current = membershipId;
  refreshAuthRef.current = refreshAuth;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    void membershipId;
    refreshChainRef.current = Promise.resolve();
    mutationVersionRef.current = 0;
  }, [membershipId]);

  const fetchNotifications = useCallback(async (): Promise<void> => {
    const requestMembershipId = membershipIdRef.current;
    if (requestMembershipId === null) return;
    const versionAtStart = mutationVersionRef.current;
    try {
      const response = await listNotifications({ limit: NOTIFICATION_PAGE_LIMIT });
      if (
        !mountedRef.current ||
        membershipIdRef.current !== requestMembershipId ||
        versionAtStart !== mutationVersionRef.current
      ) {
        return;
      }
      notificationsRef.current = response.notifications;
      setNotifications(response.notifications);
      setUnreadCount(response.unread_count);
      setNotificationsError(null);
    } catch (error) {
      if (!mountedRef.current || membershipIdRef.current !== requestMembershipId) return;
      setNotificationsError(
        describeError(error, 'Unable to load notifications. Please try again.'),
      );
      throw error;
    }
  }, []);

  const refreshNotifications = useCallback((): Promise<void> => {
    if (membershipId === null) return Promise.resolve();
    const previous = refreshChainRef.current.catch(() => undefined);
    const operation = previous.then(() => fetchNotifications());
    refreshChainRef.current = operation;
    return operation;
  }, [fetchNotifications, membershipId]);

  refreshNotificationsRef.current = refreshNotifications;

  useEffect(() => {
    setLastSyncedAt(null);
    setActionError(null);
    pendingReadRef.current = new Set();
    setPendingReadIds(new Set());
    markingAllReadRef.current = false;
    setMarkingAllRead(false);
    if (membershipId === null) {
      notificationsRef.current = [];
      setNotifications([]);
      setUnreadCount(0);
      setNotificationsError(null);
      setNotificationsLoading(false);
      return;
    }

    let active = true;
    setNotificationsLoading(true);
    setNotificationsError(null);
    void refreshNotifications()
      .catch(() => undefined)
      .finally(() => {
        if (active) setNotificationsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [membershipId, refreshNotifications]);

  const subscribeInvalidation = useCallback(
    (listener: (invalidation: RealtimeInvalidation) => void) => {
      listenersRef.current.add(listener);
      return () => {
        listenersRef.current.delete(listener);
      };
    },
    [],
  );

  const markNotificationRead = useCallback(async (notificationId: string): Promise<void> => {
    const requestMembershipId = membershipIdRef.current;
    if (requestMembershipId === null || pendingReadRef.current.has(notificationId)) return;
    pendingReadRef.current.add(notificationId);
    setPendingReadIds(new Set(pendingReadRef.current));
    setActionError(null);
    try {
      const existing = notificationsRef.current.find((item) => item.id === notificationId);
      const wasUnread = existing !== undefined && !existing.is_read;
      const updated = await markNotificationReadRequest(notificationId);
      if (!mountedRef.current || membershipIdRef.current !== requestMembershipId) return;
      mutationVersionRef.current += 1;
      const next = notificationsRef.current.map((item) =>
        item.id === updated.id ? updated : item,
      );
      notificationsRef.current = next;
      setNotifications(next);
      if (wasUnread && updated.is_read) {
        setUnreadCount((count) => Math.max(0, count - 1));
      }
    } catch (error) {
      if (mountedRef.current && membershipIdRef.current === requestMembershipId) {
        setActionError(
          describeError(error, 'Unable to mark the notification as read. Please try again.'),
        );
      }
    } finally {
      pendingReadRef.current.delete(notificationId);
      if (mountedRef.current) setPendingReadIds(new Set(pendingReadRef.current));
    }
  }, []);

  const markAllNotificationsRead = useCallback(async (): Promise<void> => {
    const requestMembershipId = membershipIdRef.current;
    if (requestMembershipId === null || markingAllReadRef.current) return;
    markingAllReadRef.current = true;
    setMarkingAllRead(true);
    setActionError(null);
    try {
      const response = await markAllNotificationsReadRequest();
      if (!mountedRef.current || membershipIdRef.current !== requestMembershipId) return;
      mutationVersionRef.current += 1;
      const readAt = new Date().toISOString();
      const next = notificationsRef.current.map((item) =>
        item.is_read ? item : { ...item, is_read: true, read_at: item.read_at ?? readAt },
      );
      notificationsRef.current = next;
      setNotifications(next);
      setUnreadCount(response.unread_count);
    } catch (error) {
      if (mountedRef.current && membershipIdRef.current === requestMembershipId) {
        setActionError(
          describeError(error, 'Unable to mark notifications as read. Please try again.'),
        );
      }
    } finally {
      markingAllReadRef.current = false;
      if (mountedRef.current) setMarkingAllRead(false);
    }
  }, []);

  const clearNotificationActionError = useCallback(() => {
    setActionError(null);
  }, []);

  useEffect(() => {
    if (membershipId === null) {
      setStatus('disabled');
      return;
    }

    const signalController = new AbortController();
    const { signal } = signalController;
    let stopped = false;
    let socket: WebSocket | null = null;
    let reconnectTimer: number | null = null;
    let connectTimeout: number | null = null;
    let messageChain: Promise<void> = Promise.resolve();
    let reconnectAttempt = 0;
    let resyncAttempts = 0;
    let cursor: number | null = null;
    let leaderActive = false;
    let currentStatus: RealtimeStatus = 'connecting';
    let channel: BroadcastChannel | null = null;

    const lockName = `omicx-staff-realtime-leader:${membershipId}`;
    const hasWebLocks =
      typeof navigator !== 'undefined' &&
      typeof navigator.locks === 'object' &&
      navigator.locks !== null &&
      typeof navigator.locks.request === 'function';
    if (typeof BroadcastChannel !== 'undefined') {
      try {
        channel = new BroadcastChannel(`omicx-staff-realtime:${membershipId}`);
      } catch {
        channel = null;
      }
    }
    const coordinated = hasWebLocks && channel !== null;
    if (!coordinated && channel !== null) {
      channel.close();
      channel = null;
    }

    const cursorKey = coordinated
      ? `membership:${membershipId}:shared`
      : `membership:${membershipId}:tab:${getOrCreateTabId()}`;

    function notifyListeners(invalidation: RealtimeInvalidation) {
      if (!hasInvalidation(invalidation)) return;
      for (const listener of [...listenersRef.current]) {
        try {
          listener(invalidation);
        } catch {
          // A page listener must never break the realtime stream.
        }
      }
    }

    function postChannelInvalidation(invalidation: RealtimeInvalidation) {
      if (!coordinated || channel === null || !hasInvalidation(invalidation)) return;
      try {
        channel.postMessage({
          type: 'omicx-realtime-invalidate',
          membershipId,
          invalidation: {
            notifications: invalidation.notifications,
            inbox: invalidation.inbox,
            conversationIds: invalidation.conversationIds.slice(0, MAX_BROADCAST_CONVERSATION_IDS),
          },
        });
      } catch {
        // Cross-tab delivery is best effort; the durable stream still protects this tab.
      }
    }

    function postChannelStatus(nextStatus: RealtimeStatus) {
      if (!leaderActive || !coordinated || channel === null) return;
      try {
        channel.postMessage({
          type: 'omicx-realtime-status',
          membershipId,
          status: nextStatus,
        });
      } catch {
        // Ignore channel closure during unload.
      }
    }

    function updateStatus(nextStatus: RealtimeStatus) {
      if (stopped) return;
      currentStatus = nextStatus;
      setStatus((previous) => (previous === nextStatus ? previous : nextStatus));
      postChannelStatus(nextStatus);
    }

    function handleExternalInvalidation(invalidation: RealtimeInvalidation) {
      notifyListeners(invalidation);
      if (invalidation.notifications) {
        void refreshNotificationsRef.current?.().catch(() => undefined);
      }
    }

    async function applyOwnInvalidation(
      invalidation: RealtimeInvalidation,
      notificationsAlreadyRefreshed: boolean,
    ) {
      if (invalidation.notifications && !notificationsAlreadyRefreshed) {
        await refreshNotificationsRef.current?.();
      }
      if (stopped) return;
      notifyListeners(invalidation);
      postChannelInvalidation(invalidation);
    }

    function clearConnectTimeout() {
      if (connectTimeout !== null) {
        window.clearTimeout(connectTimeout);
        connectTimeout = null;
      }
    }

    function clearReconnectTimer() {
      if (reconnectTimer !== null) {
        window.clearTimeout(reconnectTimer);
        reconnectTimer = null;
      }
    }

    function scheduleReconnect(overrideDelay?: number) {
      if (stopped || reconnectTimer !== null) return;
      const delay = overrideDelay ?? nextReconnectDelay(reconnectAttempt);
      reconnectAttempt += 1;
      updateStatus('reconnecting');
      reconnectTimer = window.setTimeout(() => {
        reconnectTimer = null;
        connect();
      }, delay);
    }

    function abortSocket(target: WebSocket) {
      if (socket === target) socket = null;
      target.onopen = null;
      target.onmessage = null;
      target.onclose = null;
      target.onerror = null;
      try {
        target.close();
      } catch {
        // Closing a socket that never opened can throw in some browsers.
      }
      clearConnectTimeout();
      scheduleReconnect();
    }

    function handleAuthorizationClosed(code: number) {
      if (code === 4401) {
        updateStatus('unauthorized');
      } else {
        updateStatus('authorization_changed');
        void applyOwnInvalidation(
          { notifications: true, inbox: true, conversationIds: [] },
          false,
        ).catch(() => undefined);
      }
      void refreshAuthRef
        .current()
        .then((authState) => {
          if (stopped) return;
          if (
            authState.status === 'authenticated' &&
            authState.membership?.id === membershipId &&
            (code === 4403 || authState.membership.state === 'active')
          ) {
            scheduleReconnect(code === 4403 ? 500 : 3000);
          }
        })
        .catch(() => undefined);
    }

    function handleSocketClosed(target: WebSocket, event: CloseEvent, opened: boolean) {
      if (socket !== target) return;
      socket = null;
      clearConnectTimeout();
      if (stopped) return;
      if (opened && (event.code === 4401 || event.code === 4403)) {
        handleAuthorizationClosed(event.code);
        return;
      }
      scheduleReconnect();
    }

    async function handleResync(highWatermark: number) {
      resyncAttempts += 1;
      if (resyncAttempts > MAX_RESYNC_ATTEMPTS) {
        throw new Error('realtime_resync_attempts_exhausted');
      }
      updateStatus('resyncing');
      await refreshNotificationsRef.current?.();
      if (stopped) return;
      await applyOwnInvalidation({ notifications: true, inbox: true, conversationIds: [] }, true);
      if (stopped) return;
      cursor = highWatermark;
      await saveRealtimeCursor(cursorKey, highWatermark);
      if (stopped || socket === null || socket.readyState !== WebSocket.OPEN) return;
      socket.send(JSON.stringify({ type: 'sync', cursor: highWatermark }));
    }

    async function processFrame(target: WebSocket, frame: StaffServerFrame) {
      if (stopped || socket !== target) return;
      if (frame.type === 'error') {
        throw new Error(`realtime_error:${frame.code}`);
      }

      if (frame.resync_required) {
        await handleResync(frame.high_watermark);
        return;
      }
      if (cursor === null) {
        await handleResync(frame.high_watermark);
        return;
      }

      let nextCursor = cursor;
      if (frame.events.length === 0) {
        if (frame.high_watermark !== cursor) {
          await handleResync(frame.high_watermark);
          return;
        }
      } else {
        const contiguous = validateContiguousEvents(frame.events, cursor);
        if (!contiguous.ok) {
          await handleResync(frame.high_watermark);
          return;
        }
        nextCursor = contiguous.cursor;
        if (!frame.has_more && nextCursor !== frame.high_watermark) {
          await handleResync(frame.high_watermark);
          return;
        }
      }
      if (frame.events.length === 0 && frame.has_more) {
        throw new Error('realtime_empty_page_with_more');
      }

      const invalidation = invalidationForEvents(frame.events);
      await applyOwnInvalidation(invalidation, false);
      if (stopped || socket !== target) return;

      if (nextCursor !== cursor || frame.events.length > 0) {
        cursor = nextCursor;
        await saveRealtimeCursor(cursorKey, nextCursor);
      }
      if (stopped || socket !== target) return;

      resyncAttempts = 0;
      reconnectAttempt = 0;
      if (target.readyState === WebSocket.OPEN) {
        target.send(JSON.stringify({ type: 'ack', cursor: nextCursor }));
        if (frame.has_more) {
          target.send(JSON.stringify({ type: 'sync', cursor: nextCursor }));
        }
      }
      setLastSyncedAt(new Date().toISOString());
      updateStatus('live');
    }

    function connect() {
      if (stopped || socket !== null) return;
      if (typeof WebSocket === 'undefined') {
        updateStatus('unavailable');
        return;
      }

      updateStatus('connecting');
      let target: WebSocket;
      try {
        target = new WebSocket(buildRealtimeWebSocketUrl());
      } catch {
        scheduleReconnect();
        return;
      }
      socket = target;
      let opened = false;

      connectTimeout = window.setTimeout(() => {
        if (socket === target && !opened) {
          abortSocket(target);
        }
      }, HANDSHAKE_TIMEOUT_MS);

      target.onopen = () => {
        if (stopped || socket !== target) return;
        opened = true;
        clearConnectTimeout();
        const subscribeFrame: { type: 'subscribe'; cursor?: number } = { type: 'subscribe' };
        if (cursor !== null) subscribeFrame.cursor = cursor;
        target.send(JSON.stringify(subscribeFrame));
      };

      target.onmessage = (event) => {
        if (stopped || socket !== target) return;
        if (typeof event.data !== 'string') return;
        const text = event.data;
        messageChain = messageChain
          .then(async () => {
            if (stopped || socket !== target) return;
            const frame = parseStaffServerFrameText(text);
            if (frame === null) throw new Error('realtime_invalid_frame');
            await processFrame(target, frame);
          })
          .catch(() => {
            if (stopped || socket !== target) return;
            abortSocket(target);
          });
      };

      target.onclose = (event) => {
        handleSocketClosed(target, event, opened);
      };

      target.onerror = () => {
        // The close event performs cleanup and bounded reconnect scheduling.
      };
    }

    function requestSyncCatchUp() {
      if (stopped) return;
      if (socket === null) {
        clearReconnectTimer();
        reconnectAttempt = 0;
        connect();
        return;
      }
      if (socket.readyState === WebSocket.OPEN && cursor !== null) {
        socket.send(JSON.stringify({ type: 'sync', cursor }));
      }
    }

    function handleOnline() {
      if (stopped) return;
      requestSyncCatchUp();
    }

    function handleOffline() {
      if (stopped) return;
      if (socket !== null) updateStatus('reconnecting');
    }

    function handleVisibilityChange() {
      if (stopped || document.visibilityState !== 'visible') return;
      requestSyncCatchUp();
    }

    window.addEventListener('online', handleOnline);
    window.addEventListener('offline', handleOffline);
    document.addEventListener('visibilitychange', handleVisibilityChange);

    if (coordinated && channel !== null) {
      channel.onmessage = (event: MessageEvent<unknown>) => {
        if (stopped) return;
        const invalidation = parseBroadcastInvalidation(event.data, membershipId);
        if (invalidation !== null) {
          handleExternalInvalidation(invalidation);
          return;
        }
        const remoteStatus = parseBroadcastStatus(event.data, membershipId);
        if (remoteStatus !== null) {
          updateStatus(remoteStatus);
          return;
        }
        if (
          isRecord(event.data) &&
          event.data.type === 'omicx-realtime-hello' &&
          event.data.membershipId === membershipId &&
          leaderActive
        ) {
          postChannelStatus(currentStatus);
        }
      };
    }

    async function startConnection() {
      const stored = await loadRealtimeCursor(cursorKey);
      if (stopped) return;
      cursor = stored;
      connect();
    }

    async function runLeader(isFailover: boolean) {
      leaderActive = true;
      updateStatus('connecting');
      if (isFailover) {
        try {
          await refreshNotificationsRef.current?.();
          if (stopped) return;
          await applyOwnInvalidation(
            { notifications: true, inbox: true, conversationIds: [] },
            true,
          );
        } catch {
          // The reconnect/catch-up path still runs; the panel exposes the refresh error.
        }
      }
      await startConnection();
      await waitForAbort(signal);
    }

    async function runCoordinated() {
      if (!hasWebLocks || channel === null) return;
      const lockManager = navigator.locks;
      const attempt = await lockManager.request(
        lockName,
        { mode: 'exclusive', ifAvailable: true },
        async (lock) => {
          if (signal.aborted) return 'aborted';
          if (lock === null) return 'busy';
          await runLeader(false);
          return 'released';
        },
      );
      if (attempt === 'busy' && !signal.aborted) {
        updateStatus('connecting');
        try {
          channel.postMessage({
            type: 'omicx-realtime-hello',
            membershipId,
          });
        } catch {
          // Ignore channel errors; the lock wait still continues.
        }
        await lockManager.request(lockName, { mode: 'exclusive' }, async (lock) => {
          if (signal.aborted) return 'aborted';
          if (lock === null) return 'busy';
          await runLeader(true);
          return 'released';
        });
      }
    }

    async function runIndependent() {
      await startConnection();
      await waitForAbort(signal);
    }

    if (coordinated) {
      void runCoordinated().catch(() => {
        if (!stopped) updateStatus('reconnecting');
      });
    } else {
      void runIndependent().catch(() => {
        if (!stopped) updateStatus('reconnecting');
      });
    }

    return () => {
      stopped = true;
      leaderActive = false;
      signalController.abort();
      window.removeEventListener('online', handleOnline);
      window.removeEventListener('offline', handleOffline);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      clearReconnectTimer();
      clearConnectTimeout();
      if (socket !== null) {
        const target = socket;
        socket = null;
        target.onopen = null;
        target.onmessage = null;
        target.onclose = null;
        target.onerror = null;
        try {
          target.close(1000, 'client_unmount');
        } catch {
          // Ignore close failures during unmount.
        }
      }
      if (channel !== null) {
        channel.onmessage = null;
        channel.close();
        channel = null;
      }
    };
  }, [membershipId]);

  const value = useMemo<RealtimeContextValue>(
    () => ({
      status,
      lastSyncedAt,
      notifications,
      unreadCount,
      notificationsLoading,
      notificationsError,
      actionError,
      pendingReadIds,
      markingAllRead,
      refreshNotifications,
      markNotificationRead,
      markAllNotificationsRead,
      clearNotificationActionError,
      subscribeInvalidation,
    }),
    [
      status,
      lastSyncedAt,
      notifications,
      unreadCount,
      notificationsLoading,
      notificationsError,
      actionError,
      pendingReadIds,
      markingAllRead,
      refreshNotifications,
      markNotificationRead,
      markAllNotificationsRead,
      clearNotificationActionError,
      subscribeInvalidation,
    ],
  );

  return <RealtimeContext.Provider value={value}>{children}</RealtimeContext.Provider>;
}

export function useRealtime(): RealtimeContextValue {
  const context = useContext(RealtimeContext);
  if (context === null) {
    throw new Error('useRealtime must be used inside RealtimeProvider');
  }
  return context;
}

export function useRealtimeInvalidation(
  listener: (invalidation: RealtimeInvalidation) => void,
): void {
  const { subscribeInvalidation } = useRealtime();
  const listenerRef = useRef(listener);
  listenerRef.current = listener;
  useEffect(
    () => subscribeInvalidation((invalidation) => listenerRef.current(invalidation)),
    [subscribeInvalidation],
  );
}
