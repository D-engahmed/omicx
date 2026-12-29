import { PRODUCT_NAME, SUPPORTED_LOCALES, type SupportedLocale } from '@omicx/shared';
import {
  type CSSProperties,
  type FormEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  BridgeClient,
  HOST_ORIGIN_HEADER,
  isValidPublicId,
  isValidVisitorToken,
  parseExplicitOrigin,
  VISITOR_TOKEN_HEADER,
} from './bridge';
import i18n, { normalizeLocale } from './i18n';

const API_BASE =
  (import.meta.env.VITE_API_BASE_URL as string | undefined)?.replace(/\/$/, '') ?? '';
const POLL_INTERVAL_MS = 4000;
const REALTIME_RECONNECT_BASE_MS = 1000;
const REALTIME_RECONNECT_MAX_MS = 15000;
const REALTIME_HANDSHAKE_TIMEOUT_MS = 10000;
const TICKET_PATTERN = /^[A-Za-z0-9_-]{43}$/;
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type Phase =
  'loading' | 'ready' | 'unavailable' | 'origin_rejected' | 'bridge_error' | 'error' | 'expired';
type RealtimeMode = 'inactive' | 'connecting' | 'live' | 'fallback';

interface PublicWidgetMessage {
  id: string;
  direction: string;
  author_type: string;
  body: string;
  delivery_status?: string | null;
  created_at: string;
}

interface PublicWidgetMessagesResponse {
  conversation_id?: string | null;
  conversation_status?: string | null;
  is_activation_test: boolean;
  messages: PublicWidgetMessage[];
}

interface PublicWidgetSessionResponse {
  visitor_token?: string | null;
  created: boolean;
  is_test: boolean;
  expires_at: string;
  conversation_id?: string | null;
  conversation_status?: string | null;
  is_activation_test: boolean;
}

interface PublicWidgetBootstrapResponse {
  public_id: string;
  status: string;
  lifecycle_state: string;
  reason?: string | null;
  display_name?: string | null;
  primary_color?: string | null;
  welcome_message?: string | null;
  logo_url?: string | null;
  allowed_origins: string[];
}

interface PublicWidgetSendMessageResponse {
  conversation_id: string;
  conversation_status: string;
  is_activation_test: boolean;
  message: PublicWidgetMessage;
}

interface PublicWidgetRealtimeTicketResponse {
  ticket: string;
  expires_at: string;
}

interface PublicWidgetRealtimeEvent {
  conversation_id: string;
  message_id: string;
}

interface WidgetConfig {
  displayName: string;
  primaryColor: string | null;
  welcomeMessage: string;
  logoUrl: string | null;
  status: string;
}

interface ApiErrorBody {
  error?: { code?: string; message?: string };
}

async function parseError(response: Response): Promise<{ code: string; message: string }> {
  try {
    const body = (await response.json()) as ApiErrorBody;
    return {
      code: body.error?.code ?? '',
      message: body.error?.message ?? '',
    };
  } catch {
    return { code: '', message: '' };
  }
}

function formatTime(value: string, locale: SupportedLocale): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return '';
  try {
    return new Intl.DateTimeFormat(locale === 'ar' ? 'ar' : 'en', {
      hour: 'numeric',
      minute: '2-digit',
    }).format(date);
  } catch {
    return date.toLocaleTimeString();
  }
}

function messageClass(message: PublicWidgetMessage): string {
  return message.direction === 'inbound' ? 'chat-message chat-message-visitor' : 'chat-message';
}

function messageTime(value: string): number {
  const timestamp = Date.parse(value);
  return Number.isNaN(timestamp) ? 0 : timestamp;
}

function mergeMessages(
  current: PublicWidgetMessage[],
  incoming: PublicWidgetMessage[],
): PublicWidgetMessage[] {
  const byId = new Map<string, PublicWidgetMessage>();
  for (const message of current) byId.set(message.id, message);
  for (const message of incoming) byId.set(message.id, message);
  return [...byId.values()].sort((left, right) => {
    const difference = messageTime(left.created_at) - messageTime(right.created_at);
    if (difference !== 0) return difference;
    return left.id.localeCompare(right.id);
  });
}

function buildVisitorRealtimeUrl(ticket: string): string {
  const base =
    API_BASE !== '' ? new URL(API_BASE, window.location.origin) : new URL(window.location.origin);
  const protocol = base.protocol === 'https:' ? 'wss:' : 'ws:';
  const basePath = base.pathname.replace(/\/$/, '');
  return `${protocol}//${base.host}${basePath}/api/v1/public/website-chat/realtime?ticket=${encodeURIComponent(ticket)}`;
}

function nextReconnectDelay(attempt: number): number {
  const base = Math.min(
    REALTIME_RECONNECT_MAX_MS,
    REALTIME_RECONNECT_BASE_MS * 2 ** Math.min(attempt, 4),
  );
  return base + Math.floor(Math.random() * Math.min(500, Math.max(100, Math.floor(base / 4))));
}

function parseRealtimeEventFrame(text: string): PublicWidgetRealtimeEvent | null {
  let decoded: unknown;
  try {
    decoded = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof decoded !== 'object' || decoded === null || Array.isArray(decoded)) return null;
  const frame = decoded as Record<string, unknown>;
  if (
    typeof frame.conversation_id !== 'string' ||
    !UUID_PATTERN.test(frame.conversation_id) ||
    typeof frame.message_id !== 'string' ||
    !UUID_PATTERN.test(frame.message_id)
  ) {
    return null;
  }
  return { conversation_id: frame.conversation_id, message_id: frame.message_id };
}

export function App() {
  const { t } = useTranslation();
  const [locale, setLocale] = useState<SupportedLocale>(() =>
    normalizeLocale(i18n.resolvedLanguage ?? i18n.language),
  );
  const [phase, setPhase] = useState<Phase>('loading');
  const [config, setConfig] = useState<WidgetConfig | null>(null);
  const [messages, setMessages] = useState<PublicWidgetMessage[]>([]);
  const [conversationStatus, setConversationStatus] = useState<string | null>(null);
  const [isActivationTest, setIsActivationTest] = useState(false);
  const [composerValue, setComposerValue] = useState('');
  const [sending, setSending] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);
  const [runKey, setRunKey] = useState(0);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [realtimeMode, setRealtimeMode] = useState<RealtimeMode>('inactive');
  const hostOriginRef = useRef<string | null>(null);
  const tokenRef = useRef<string | null>(null);
  const bridgeRef = useRef<BridgeClient | null>(null);
  const pollBusyRef = useRef(false);
  const mountedRef = useRef(true);
  const conversationIdRef = useRef<string | null>(null);
  const messagesRef = useRef<PublicWidgetMessage[]>([]);
  const latestMessageIdRef = useRef<string | null>(null);
  const syncChainRef = useRef<Promise<void>>(Promise.resolve());
  const sessionEpochRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const params = new URLSearchParams(window.location.search);
  const publicId = params.get('public_id')?.trim() ?? '';
  const explicitHostOrigin = params.get('host_origin');

  useEffect(() => {
    document.title = `${PRODUCT_NAME} - ${t('documentTitle')}`;
  }, [t]);

  useEffect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'ar' ? 'rtl' : 'ltr';
  }, [locale]);

  const fetchMessages = useCallback(
    async (
      publicIdValue: string,
      hostOrigin: string,
      token: string,
      afterMessageId: string | null = null,
    ): Promise<
      | { expired: true }
      | { expired: false; ok: false; code: string }
      | { expired: false; ok: true; body: PublicWidgetMessagesResponse }
    > => {
      const cursorQuery =
        afterMessageId === null ? '' : `?after_message_id=${encodeURIComponent(afterMessageId)}`;
      const response = await fetch(
        `${API_BASE}/api/v1/public/website-chat/${publicIdValue}/messages${cursorQuery}`,
        {
          headers: {
            [HOST_ORIGIN_HEADER]: hostOrigin,
            [VISITOR_TOKEN_HEADER]: token,
          },
          credentials: 'omit',
          cache: 'no-store',
        },
      );
      if (response.status === 401) {
        return { expired: true };
      }
      if (!response.ok) {
        const error = await parseError(response);
        return { expired: false, ok: false, code: error.code };
      }
      const body = (await response.json()) as PublicWidgetMessagesResponse;
      return { expired: false, ok: true, body };
    },
    [],
  );

  const openSession = useCallback(
    async (
      publicIdValue: string,
      hostOrigin: string,
      existingToken: string | null,
      bridge: BridgeClient | null,
    ) => {
      const response = await fetch(
        `${API_BASE}/api/v1/public/website-chat/${publicIdValue}/session`,
        {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            [HOST_ORIGIN_HEADER]: hostOrigin,
          },
          credentials: 'omit',
          cache: 'no-store',
          body: JSON.stringify({ visitor_token: existingToken }),
        },
      );
      if (!response.ok) {
        const error = await parseError(response);
        return { ok: false as const, status: response.status, code: error.code };
      }
      const session = (await response.json()) as PublicWidgetSessionResponse;
      let token = existingToken;
      if (session.created) {
        if (!session.visitor_token || !isValidVisitorToken(session.visitor_token)) {
          return { ok: false as const, status: 500, code: 'visitor_token_missing' };
        }
        token = session.visitor_token;
        bridge?.setToken(hostOrigin, token);
      }
      if (!token) {
        return { ok: false as const, status: 401, code: 'visitor_session_invalid' };
      }
      tokenRef.current = token;
      if (session.conversation_id) {
        conversationIdRef.current = session.conversation_id;
        setConversationId(session.conversation_id);
      }
      setConversationStatus(session.conversation_status ?? null);
      setIsActivationTest(session.is_activation_test);
      return { ok: true as const, token };
    },
    [],
  );

  const markExpired = useCallback(() => {
    if (!mountedRef.current) return;
    setPhase('expired');
    if (bridgeRef.current && hostOriginRef.current) {
      bridgeRef.current.clearToken(hostOriginRef.current);
    }
    tokenRef.current = null;
  }, []);

  const markUnavailable = useCallback(() => {
    if (!mountedRef.current) return;
    setConfig(null);
    setPhase('unavailable');
  }, []);

  const applyCanonicalMessages = useCallback((body: PublicWidgetMessagesResponse) => {
    if (!mountedRef.current) return;
    const previousConversationId = conversationIdRef.current;
    const responseConversationId = body.conversation_id ?? null;
    const changedConversation =
      responseConversationId !== null && responseConversationId !== previousConversationId;

    let nextMessages: PublicWidgetMessage[] = messagesRef.current;
    if (changedConversation) {
      nextMessages =
        body.messages.length > 0 ? mergeMessages([], body.messages) : messagesRef.current;
    } else if (body.messages.length > 0) {
      nextMessages = mergeMessages(messagesRef.current, body.messages);
    }

    if (responseConversationId !== null) {
      conversationIdRef.current = responseConversationId;
      setConversationId(responseConversationId);
    }
    if (changedConversation || body.messages.length > 0) {
      messagesRef.current = nextMessages;
      setMessages(nextMessages);
      latestMessageIdRef.current =
        nextMessages.length > 0 ? nextMessages[nextMessages.length - 1].id : null;
    }
    if (body.conversation_status) {
      setConversationStatus(body.conversation_status);
    }
    if (body.messages.length > 0) {
      setIsActivationTest(body.is_activation_test);
    }
  }, []);

  const requestCanonicalSync = useCallback(
    (forceFull = false): Promise<void> => {
      const epoch = sessionEpochRef.current;
      const task = syncChainRef.current
        .catch(() => undefined)
        .then(async () => {
          if (!mountedRef.current || sessionEpochRef.current !== epoch) return;
          const token = tokenRef.current;
          const hostOrigin = hostOriginRef.current;
          if (!token || !hostOrigin) return;
          const afterMessageId = forceFull ? null : latestMessageIdRef.current;
          const result = await fetchMessages(publicId, hostOrigin, token, afterMessageId);
          if (!mountedRef.current || sessionEpochRef.current !== epoch) return;
          if (result.expired) {
            markExpired();
            return;
          }
          if (!result.ok) {
            if (result.code === 'channel_suspended' || result.code === 'channel_unavailable') {
              markUnavailable();
            }
            return;
          }
          applyCanonicalMessages(result.body);
        });
      syncChainRef.current = task.catch(() => undefined);
      return task;
    },
    [publicId, fetchMessages, applyCanonicalMessages, markExpired, markUnavailable],
  );

  useEffect(() => {
    void runKey;
    let cancelled = false;

    async function initialize() {
      sessionEpochRef.current += 1;
      syncChainRef.current = Promise.resolve();
      setPhase('loading');
      setConfig(null);
      messagesRef.current = [];
      setMessages([]);
      setSendError(null);
      setConversationStatus(null);
      setIsActivationTest(false);
      conversationIdRef.current = null;
      setConversationId(null);
      latestMessageIdRef.current = null;
      setRealtimeMode('inactive');
      tokenRef.current = null;
      hostOriginRef.current = null;
      bridgeRef.current = null;

      if (!isValidPublicId(publicId)) {
        setPhase('unavailable');
        return;
      }

      let hostOrigin: string | null = null;
      let initialToken: string | null = null;
      let bridge: BridgeClient | null = null;

      if (explicitHostOrigin !== null) {
        hostOrigin = parseExplicitOrigin(explicitHostOrigin);
        if (hostOrigin === null) {
          setPhase('origin_rejected');
          return;
        }
      } else if (window.parent !== window) {
        bridge = new BridgeClient(publicId);
        bridgeRef.current = bridge;
        try {
          const bridgeContext = await bridge.requestToken();
          hostOrigin = bridgeContext.hostOrigin;
          initialToken = bridgeContext.token;
        } catch {
          if (!cancelled) setPhase('bridge_error');
          return;
        }
      } else {
        setPhase('bridge_error');
        return;
      }
      if (cancelled) return;
      hostOriginRef.current = hostOrigin;

      let bootstrapResponse: Response;
      try {
        bootstrapResponse = await fetch(
          `${API_BASE}/api/v1/public/website-chat/${publicId}/bootstrap`,
          {
            headers: { [HOST_ORIGIN_HEADER]: hostOrigin },
            credentials: 'omit',
            cache: 'no-store',
          },
        );
      } catch {
        if (!cancelled) setPhase('error');
        return;
      }
      if (cancelled) return;

      if (bootstrapResponse.status === 403 || bootstrapResponse.status === 404) {
        setPhase(bootstrapResponse.status === 403 ? 'origin_rejected' : 'unavailable');
        return;
      }
      if (!bootstrapResponse.ok) {
        setPhase('error');
        return;
      }
      const bootstrap = (await bootstrapResponse.json()) as PublicWidgetBootstrapResponse;
      if (cancelled) return;
      if (bootstrap.status !== 'active' && bootstrap.status !== 'test') {
        setConfig(null);
        setPhase('unavailable');
        return;
      }
      if (!bootstrap.allowed_origins.includes(hostOrigin)) {
        setConfig(null);
        setPhase('origin_rejected');
        return;
      }

      setConfig({
        displayName: bootstrap.display_name ?? PRODUCT_NAME,
        primaryColor: bootstrap.primary_color ?? null,
        welcomeMessage: bootstrap.welcome_message ?? '',
        logoUrl: bootstrap.logo_url ?? null,
        status: bootstrap.status,
      });

      try {
        const opened = await openSession(publicId, hostOrigin, initialToken, bridge);
        if (cancelled) return;
        if (!opened.ok) {
          if (opened.status === 403) setPhase('origin_rejected');
          else if (opened.status === 409 || opened.status === 404) setPhase('unavailable');
          else setPhase('error');
          return;
        }
        const loaded = await fetchMessages(publicId, hostOrigin, opened.token);
        if (cancelled) return;
        if (loaded.expired) {
          setPhase('expired');
          return;
        }
        if (!loaded.ok) {
          if (loaded.code === 'channel_suspended' || loaded.code === 'channel_unavailable') {
            setPhase('unavailable');
          } else {
            setPhase('error');
          }
          return;
        }
        applyCanonicalMessages(loaded.body);
        if (loaded.body.conversation_status) {
          setConversationStatus(loaded.body.conversation_status);
        }
        if (loaded.body.messages.length > 0) {
          setIsActivationTest(loaded.body.is_activation_test);
        }
        setPhase('ready');
      } catch {
        if (!cancelled) setPhase('error');
      }
    }

    void initialize();
    return () => {
      cancelled = true;
    };
  }, [publicId, explicitHostOrigin, openSession, fetchMessages, applyCanonicalMessages, runKey]);

  const isResolved = conversationStatus === 'resolved';

  useEffect(() => {
    if (phase !== 'ready' || !isValidPublicId(publicId) || conversationId === null || isResolved) {
      setRealtimeMode('inactive');
      return;
    }
    const token = tokenRef.current;
    const hostOrigin = hostOriginRef.current;
    if (!token || !hostOrigin) {
      setRealtimeMode('inactive');
      return;
    }
    const realtimeToken = token;
    const realtimeHostOrigin = hostOrigin;

    let stopped = false;
    let socket: WebSocket | null = null;
    let reconnectTimer: number | null = null;
    let pollTimer: number | null = null;
    let connectTimer: number | null = null;
    let reconnectAttempt = 0;
    let ticketInFlight = false;

    function clearConnectTimer() {
      if (connectTimer !== null) {
        window.clearTimeout(connectTimer);
        connectTimer = null;
      }
    }

    function stopFallbackPolling() {
      if (pollTimer !== null) {
        window.clearInterval(pollTimer);
        pollTimer = null;
      }
    }

    function startFallbackPolling() {
      if (stopped) return;
      setRealtimeMode('fallback');
      if (pollTimer !== null) return;
      pollTimer = window.setInterval(() => {
        if (stopped || pollBusyRef.current) return;
        pollBusyRef.current = true;
        void requestCanonicalSync(false)
          .catch(() => {
            // Polling failures are retried on the next interval without ending the session.
          })
          .finally(() => {
            pollBusyRef.current = false;
          });
      }, POLL_INTERVAL_MS);
    }

    function scheduleReconnect() {
      if (stopped || reconnectTimer !== null) return;
      startFallbackPolling();
      const delay = nextReconnectDelay(reconnectAttempt);
      reconnectAttempt += 1;
      reconnectTimer = window.setTimeout(() => {
        reconnectTimer = null;
        void connectRealtime();
      }, delay);
    }

    function abortSocket(target: WebSocket) {
      if (socket === target) socket = null;
      target.onopen = null;
      target.onmessage = null;
      target.onclose = null;
      target.onerror = null;
      clearConnectTimer();
      try {
        target.close();
      } catch {
        // Closing a socket that never opened can throw in some browsers.
      }
      if (!stopped) {
        startFallbackPolling();
        scheduleReconnect();
      }
    }

    async function handleRealtimeFrame(target: WebSocket, text: string) {
      const event = parseRealtimeEventFrame(text);
      if (event === null || stopped || socket !== target) return;
      if (event.conversation_id !== conversationIdRef.current) {
        conversationIdRef.current = event.conversation_id;
        setConversationId(event.conversation_id);
        messagesRef.current = [];
        setMessages([]);
        latestMessageIdRef.current = null;
      }
      try {
        await requestCanonicalSync(false);
      } catch {
        if (!stopped && socket === target) {
          startFallbackPolling();
          try {
            target.close(1011, 'sync_failed');
          } catch {
            abortSocket(target);
          }
        }
      }
    }

    async function connectRealtime() {
      if (stopped || socket !== null || ticketInFlight) return;
      if (typeof WebSocket === 'undefined') {
        startFallbackPolling();
        return;
      }
      ticketInFlight = true;
      setRealtimeMode('connecting');
      try {
        let ticketResponse: Response;
        try {
          ticketResponse = await fetch(
            `${API_BASE}/api/v1/public/website-chat/${publicId}/realtime-ticket`,
            {
              method: 'POST',
              headers: {
                [HOST_ORIGIN_HEADER]: realtimeHostOrigin,
                [VISITOR_TOKEN_HEADER]: realtimeToken,
              },
              credentials: 'omit',
              cache: 'no-store',
            },
          );
        } catch {
          if (!stopped) {
            startFallbackPolling();
            scheduleReconnect();
          }
          return;
        }
        if (stopped) return;
        if (ticketResponse.status === 401) {
          markExpired();
          return;
        }
        if (ticketResponse.status === 403) {
          setPhase('origin_rejected');
          return;
        }
        if (ticketResponse.status === 404 || ticketResponse.status === 409) {
          markUnavailable();
          return;
        }
        if (!ticketResponse.ok) {
          startFallbackPolling();
          scheduleReconnect();
          return;
        }
        let ticketBody: PublicWidgetRealtimeTicketResponse;
        try {
          ticketBody = (await ticketResponse.json()) as PublicWidgetRealtimeTicketResponse;
        } catch {
          startFallbackPolling();
          scheduleReconnect();
          return;
        }
        if (typeof ticketBody.ticket !== 'string' || !TICKET_PATTERN.test(ticketBody.ticket)) {
          startFallbackPolling();
          scheduleReconnect();
          return;
        }

        let target: WebSocket;
        try {
          target = new WebSocket(buildVisitorRealtimeUrl(ticketBody.ticket));
        } catch {
          startFallbackPolling();
          scheduleReconnect();
          return;
        }
        socket = target;
        let opened = false;

        connectTimer = window.setTimeout(() => {
          if (socket === target && !opened) {
            abortSocket(target);
          }
        }, REALTIME_HANDSHAKE_TIMEOUT_MS);

        target.onopen = () => {
          if (stopped || socket !== target) return;
          opened = true;
          clearConnectTimer();
          stopFallbackPolling();
          reconnectAttempt = 0;
          setRealtimeMode('live');
          const subscribe: { type: 'subscribe'; after_message_id?: string } = {
            type: 'subscribe',
          };
          if (latestMessageIdRef.current !== null) {
            subscribe.after_message_id = latestMessageIdRef.current;
          }
          target.send(JSON.stringify(subscribe));
        };

        target.onmessage = (event) => {
          if (stopped || socket !== target || typeof event.data !== 'string') return;
          void handleRealtimeFrame(target, event.data);
        };

        target.onclose = (event) => {
          if (socket !== target) return;
          socket = null;
          clearConnectTimer();
          if (stopped) return;
          if (event.code === 4401) {
            markExpired();
            return;
          }
          if (event.code === 4403) {
            setPhase('origin_rejected');
            return;
          }
          if (event.code === 4409) {
            setConversationStatus('resolved');
            setRealtimeMode('inactive');
            return;
          }
          startFallbackPolling();
          scheduleReconnect();
        };

        target.onerror = () => {
          // The close event performs cleanup and bounded reconnect scheduling.
        };
      } finally {
        ticketInFlight = false;
      }
    }

    setRealtimeMode('connecting');
    void connectRealtime();

    return () => {
      stopped = true;
      if (reconnectTimer !== null) {
        window.clearTimeout(reconnectTimer);
        reconnectTimer = null;
      }
      clearConnectTimer();
      stopFallbackPolling();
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
    };
  }, [
    phase,
    publicId,
    conversationId,
    isResolved,
    requestCanonicalSync,
    markExpired,
    markUnavailable,
  ]);

  async function handleSend(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = composerValue.trim();
    const token = tokenRef.current;
    const hostOrigin = hostOriginRef.current;
    if (body === '' || body.length > 4000 || !token || !hostOrigin || sending) return;
    setSending(true);
    setSendError(null);
    try {
      const response = await fetch(`${API_BASE}/api/v1/public/website-chat/${publicId}/messages`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          [HOST_ORIGIN_HEADER]: hostOrigin,
          [VISITOR_TOKEN_HEADER]: token,
        },
        credentials: 'omit',
        cache: 'no-store',
        body: JSON.stringify({ body }),
      });
      if (response.status === 401) {
        markExpired();
        return;
      }
      if (!response.ok) {
        const error = await parseError(response);
        if (error.code === 'channel_suspended' || error.code === 'channel_unavailable') {
          markUnavailable();
          return;
        }
        setSendError(
          error.code === 'validation_error' ? t('sendError') : t('unavailableSendError'),
        );
        return;
      }
      const result = (await response.json()) as PublicWidgetSendMessageResponse;
      const resultConversationId =
        typeof result.conversation_id === 'string' && UUID_PATTERN.test(result.conversation_id)
          ? result.conversation_id
          : null;
      const changedConversation =
        resultConversationId !== null && resultConversationId !== conversationIdRef.current;
      if (changedConversation && resultConversationId !== null) {
        conversationIdRef.current = resultConversationId;
        setConversationId(resultConversationId);
        messagesRef.current = [];
        setMessages([]);
        latestMessageIdRef.current = null;
      }
      if (result.message && typeof result.message.id === 'string') {
        const nextMessages = changedConversation
          ? [result.message]
          : mergeMessages(messagesRef.current, [result.message]);
        messagesRef.current = nextMessages;
        setMessages(nextMessages);
      }
      setConversationStatus(result.conversation_status);
      setIsActivationTest(result.is_activation_test);
      setComposerValue('');
      await requestCanonicalSync(false).catch(() => undefined);
    } catch {
      setSendError(t('sendError'));
    } finally {
      setSending(false);
    }
  }

  function startNewChat() {
    tokenRef.current = null;
    if (bridgeRef.current && hostOriginRef.current) {
      bridgeRef.current.clearToken(hostOriginRef.current);
    }
    setRunKey((key) => key + 1);
  }

  function handleLanguageChange(nextLocale: SupportedLocale) {
    setLocale(nextLocale);
    void i18n.changeLanguage(nextLocale);
  }

  const displayName = config?.displayName ?? PRODUCT_NAME;
  const accentStyle = config?.primaryColor
    ? ({ '--accent': config.primaryColor } as CSSProperties)
    : undefined;

  return (
    <div className="widget-page">
      <section
        className="widget-shell"
        aria-labelledby="widget-title"
        data-testid="widget-shell"
        data-phase={phase}
        style={accentStyle}
      >
        <header className="widget-header">
          <div className="widget-brand-lockup">
            <img
              className="widget-logo"
              src={config?.logoUrl ?? '/brand/omicx-symbol-primary-color.svg'}
              alt=""
              aria-hidden="true"
              width={36}
              height={36}
              onError={(event) => {
                event.currentTarget.src = '/brand/omicx-symbol-primary-color.svg';
              }}
            />
            <div className="widget-brand-copy">
              <p className="widget-brand">{displayName}</p>
              <p className="widget-brand-sub">{t('brand')}</p>
            </div>
          </div>
          <fieldset className="language-switcher">
            <legend className="sr-only">{t('languageLabel')}</legend>
            {SUPPORTED_LOCALES.map((code) => (
              <button
                key={code}
                type="button"
                lang={code}
                dir={code === 'ar' ? 'rtl' : 'ltr'}
                className={locale === code ? 'language-button is-active' : 'language-button'}
                aria-pressed={locale === code}
                onClick={() => handleLanguageChange(code)}
              >
                {t(code === 'en' ? 'languageEnglish' : 'languageArabic')}
              </button>
            ))}
          </fieldset>
        </header>

        <div className="widget-body">
          {phase === 'loading' ? (
            <div className="widget-state" role="status" aria-live="polite">
              <h1 id="widget-title">{t('loading')}</h1>
              <p>{t('loadingStatus')}</p>
            </div>
          ) : null}

          {phase === 'unavailable' ? (
            <div className="widget-state" role="status">
              <h1 id="widget-title">{t('unavailableTitle')}</h1>
              <p>{t('unavailableBody')}</p>
            </div>
          ) : null}

          {phase === 'origin_rejected' ? (
            <div className="widget-state" role="alert">
              <h1 id="widget-title">{t('originRejectedTitle')}</h1>
              <p>{t('originRejectedBody')}</p>
            </div>
          ) : null}

          {phase === 'bridge_error' ? (
            <div className="widget-state" role="alert">
              <h1 id="widget-title">{t('bridgeErrorTitle')}</h1>
              <p>{t('bridgeErrorBody')}</p>
            </div>
          ) : null}

          {phase === 'error' ? (
            <div className="widget-state" role="alert">
              <h1 id="widget-title">{t('loadErrorTitle')}</h1>
              <p>{t('loadErrorBody')}</p>
              <button
                className="send-button"
                type="button"
                onClick={() => setRunKey((key) => key + 1)}
              >
                {t('retry')}
              </button>
            </div>
          ) : null}

          {phase === 'expired' ? (
            <div className="widget-state" role="alert">
              <h1 id="widget-title">{t('expiredTitle')}</h1>
              <p>{t('expiredBody')}</p>
              <button className="send-button" type="button" onClick={startNewChat}>
                {t('startNewChat')}
              </button>
            </div>
          ) : null}

          {phase === 'ready' && config ? (
            <>
              {config.status === 'test' || isActivationTest ? (
                <p className="test-notice" role="status">
                  {t('testMode')}
                </p>
              ) : null}

              <div
                className="chat-log"
                role="log"
                aria-live="polite"
                aria-label={t('conversationLabel')}
              >
                <div className="welcome-card">
                  <h1 id="widget-title">{displayName}</h1>
                  <p>{config.welcomeMessage || t('welcomeFallback')}</p>
                </div>
                {messages.length === 0 ? (
                  <p className="chat-empty">{t('emptyConversation')}</p>
                ) : (
                  <ol className="chat-messages">
                    {messages.map((message) => {
                      const own = message.direction === 'inbound';
                      return (
                        <li key={message.id} className={messageClass(message)}>
                          <div className="chat-message-meta">
                            <strong>{own ? t('you') : t('agent')}</strong>
                            <time dateTime={message.created_at}>
                              {formatTime(message.created_at, locale)}
                            </time>
                          </div>
                          <p dir="auto">{message.body}</p>
                        </li>
                      );
                    })}
                  </ol>
                )}
              </div>

              {conversationStatus === 'resolved' ? (
                <p className="resolved-notice" role="status">
                  {t('resolvedNotice')}
                </p>
              ) : null}
              {sendError ? (
                <p className="send-error" role="alert">
                  {sendError}
                </p>
              ) : null}

              <form className="composer" onSubmit={(event) => void handleSend(event)}>
                <label className="sr-only" htmlFor="widget-message">
                  {t('messageLabel')}
                </label>
                <textarea
                  id="widget-message"
                  value={composerValue}
                  onChange={(event) => setComposerValue(event.target.value)}
                  placeholder={t('messagePlaceholder')}
                  maxLength={4000}
                  rows={2}
                  disabled={sending}
                  dir="auto"
                />
                <div className="composer-actions">
                  <span className="character-count" aria-live="off">
                    {t('characterCount', { count: composerValue.length })}
                  </span>
                  <button
                    className="send-button"
                    type="submit"
                    disabled={sending || composerValue.trim() === ''}
                  >
                    {sending ? t('sending') : t('send')}
                  </button>
                </div>
              </form>
            </>
          ) : null}
        </div>

        <footer className="widget-footer">
          <span>{t('footerNote')}</span>
          {phase === 'ready' && realtimeMode !== 'inactive' ? (
            <span
              className="realtime-indicator"
              data-state={realtimeMode}
              role="status"
              aria-live="polite"
            >
              <span className="realtime-dot" aria-hidden="true" />
              {realtimeMode === 'live'
                ? t('realtimeLive')
                : realtimeMode === 'connecting'
                  ? t('realtimeConnecting')
                  : t('realtimeReconnecting')}
            </span>
          ) : null}
        </footer>
      </section>
    </div>
  );
}
