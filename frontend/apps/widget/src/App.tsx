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

type Phase =
  'loading' | 'ready' | 'unavailable' | 'origin_rejected' | 'bridge_error' | 'error' | 'expired';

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
  const hostOriginRef = useRef<string | null>(null);
  const tokenRef = useRef<string | null>(null);
  const bridgeRef = useRef<BridgeClient | null>(null);
  const pollBusyRef = useRef(false);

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
    ): Promise<
      | { expired: true }
      | { expired: false; ok: false; code: string }
      | { expired: false; ok: true; body: PublicWidgetMessagesResponse }
    > => {
      const response = await fetch(
        `${API_BASE}/api/v1/public/website-chat/${publicIdValue}/messages`,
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
      setConversationStatus(session.conversation_status ?? null);
      setIsActivationTest(session.is_activation_test);
      return { ok: true as const, token };
    },
    [],
  );

  useEffect(() => {
    void runKey;
    let cancelled = false;

    async function initialize() {
      setPhase('loading');
      setConfig(null);
      setMessages([]);
      setSendError(null);
      setConversationStatus(null);
      setIsActivationTest(false);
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
        setMessages(loaded.body.messages);
        setConversationStatus(loaded.body.conversation_status ?? null);
        setIsActivationTest(loaded.body.is_activation_test);
        setPhase('ready');
      } catch {
        if (!cancelled) setPhase('error');
      }
    }

    void initialize();
    return () => {
      cancelled = true;
    };
  }, [publicId, explicitHostOrigin, openSession, fetchMessages, runKey]);

  useEffect(() => {
    if (phase !== 'ready' || !isValidPublicId(publicId)) return;
    const timer = window.setInterval(() => {
      const token = tokenRef.current;
      const hostOrigin = hostOriginRef.current;
      if (!token || !hostOrigin || pollBusyRef.current) return;
      pollBusyRef.current = true;
      void fetchMessages(publicId, hostOrigin, token)
        .then((result) => {
          if (result.expired) {
            setPhase('expired');
            if (bridgeRef.current && hostOriginRef.current) {
              bridgeRef.current.clearToken(hostOriginRef.current);
            }
            tokenRef.current = null;
            return;
          }
          if (!result.ok) {
            if (result.code === 'channel_suspended' || result.code === 'channel_unavailable') {
              setConfig(null);
              setPhase('unavailable');
            }
            return;
          }
          setMessages(result.body.messages);
          setConversationStatus(result.body.conversation_status ?? null);
          setIsActivationTest(result.body.is_activation_test);
        })
        .catch(() => {
          // Polling failures are retried on the next interval without ending the session.
        })
        .finally(() => {
          pollBusyRef.current = false;
        });
    }, POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [phase, publicId, fetchMessages]);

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
        setPhase('expired');
        bridgeRef.current?.clearToken(hostOrigin);
        tokenRef.current = null;
        return;
      }
      if (!response.ok) {
        const error = await parseError(response);
        if (error.code === 'channel_suspended' || error.code === 'channel_unavailable') {
          setConfig(null);
          setPhase('unavailable');
          return;
        }
        setSendError(
          error.code === 'validation_error' ? t('sendError') : t('unavailableSendError'),
        );
        return;
      }
      const result = (await response.json()) as {
        conversation_status: string;
        is_activation_test: boolean;
      };
      setConversationStatus(result.conversation_status);
      setIsActivationTest(result.is_activation_test);
      setComposerValue('');
      const loaded = await fetchMessages(publicId, hostOrigin, token);
      if (!loaded.expired && loaded.ok) {
        setMessages(loaded.body.messages);
        setConversationStatus(loaded.body.conversation_status ?? result.conversation_status);
        setIsActivationTest(loaded.body.is_activation_test);
      }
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
        </footer>
      </section>
    </div>
  );
}
