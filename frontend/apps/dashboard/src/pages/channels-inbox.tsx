import {
  type ChannelConnectionResponse,
  type ChannelHealthResponse,
  type ClientBusinessResponse,
  type ConversationDetailResponse,
  type ConversationResponse,
  Permission,
  type RoutingExceptionResponse,
  type TeamResponse,
} from '@omicx/api-client';
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link, useParams } from 'react-router';
import {
  ApiClientError,
  activateWebsiteChat,
  assignConversation,
  claimConversation,
  configureWebsiteChat,
  configureWhatsApp,
  createChannel,
  disconnectChannel,
  getChannelHealth,
  getConversation,
  listChannels,
  listClientBusinesses,
  listConversations,
  listRoutingExceptions,
  listTeams,
  resumeChannel,
  retryOutboundMessage,
  returnConversationToQueue,
  sendConversationReply,
  setConversationStatus,
  skipOutboundMessage,
  startChannelVerification,
  suspendChannel,
  transferConversation,
} from '../api';
import { useAuth } from '../auth';
import { FieldError, FormError } from '../components';
import { useRealtimeInvalidation } from '../realtime/RealtimeProvider';
import { describeError } from '../validation';

function PageHeader({
  eyebrow,
  title,
  description,
}: {
  eyebrow: string;
  title: string;
  description: string;
}) {
  return (
    <header className="workspace-page-header">
      <p className="eyebrow">{eyebrow}</p>
      <h1>{title}</h1>
      <p className="lede">{description}</p>
    </header>
  );
}

function describeChannelError(error: unknown): string {
  if (error instanceof ApiClientError) {
    switch (error.code) {
      case 'invalid_state_transition':
        return 'This action is not available in the current channel lifecycle state.';
      case 'verification_required':
        return 'Complete the activation test before activating this channel.';
      case 'channel_not_active':
      case 'channel_suspended':
      case 'channel_unavailable':
      case 'channel_disconnected':
        return 'The channel is currently unavailable. Check its lifecycle state and health.';
      case 'reply_window_closed':
        return 'The WhatsApp 24-hour customer service window is closed. Free-form replies are not allowed.';
      case 'assignment_required':
        return 'Claim or assign this conversation before sending or recovering messages.';
      case 'conversation_claim_forbidden':
      case 'conversation_management_forbidden':
      case 'conversation_reply_forbidden':
        return 'You are not authorized to perform this conversation action.';
      case 'invalid_conversation_handler':
        return 'Choose an active eligible handler in the conversation Team.';
      case 'conversation_resolved':
        return 'This conversation is resolved and cannot be changed.';
      case 'duplicate_or_conflict':
      case 'conflict':
        return 'The request conflicts with the current state. Reload and try again.';
      case 'not_found':
        return 'The requested record was not found in your authorized scope.';
      case 'forbidden':
      case 'active_membership_required':
        return 'You do not have permission to perform this action.';
      case 'validation_error':
        return error.message;
      default:
        return describeError(error, 'The request could not be completed. Please try again.');
    }
  }
  return describeError(error, 'The request could not be completed. Please try again.');
}

function Loading({ message }: { message: string }) {
  return (
    <p className="empty-state" role="status">
      {message}
    </p>
  );
}

function ErrorBanner({ message, onRetry }: { message: string | null; onRetry?: () => void }) {
  if (message === null) return null;
  return (
    <div className="notice notice-warning" role="alert">
      <span>{message}</span>
      {onRetry ? (
        <button className="button button-secondary" type="button" onClick={onRetry}>
          Retry
        </button>
      ) : null}
    </div>
  );
}

function label(value: string): string {
  return value.replaceAll('_', ' ').replace(/^./, (char) => char.toUpperCase());
}

function formatTime(value: string | null | undefined): string {
  if (!value) return '—';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString();
}

function usePermission(permission: Permission): boolean {
  const { state } = useAuth();
  return state.permissions.includes(permission);
}

function ChannelCard({
  channel,
  businessName,
  teamName,
  onChanged,
}: {
  channel: ChannelConnectionResponse;
  businessName: string;
  teamName: string;
  onChanged: () => void;
}) {
  const canManage = usePermission(Permission.ManageChannels);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reason, setReason] = useState('');
  const [health, setHealth] = useState<ChannelHealthResponse | null>(null);
  const [activationCode, setActivationCode] = useState<string | null>(null);
  const [activationMessage, setActivationMessage] = useState<string | null>(null);
  const [testPhone, setTestPhone] = useState('');
  const [websiteName, setWebsiteName] = useState(
    channel.widget_display_name ?? channel.display_name,
  );
  const [websiteColor, setWebsiteColor] = useState(channel.widget_primary_color ?? '#2457C5');
  const [websiteWelcome, setWebsiteWelcome] = useState(
    channel.widget_welcome_message ?? 'Hello! How can we help you today?',
  );
  const [websiteLogo, setWebsiteLogo] = useState(channel.widget_logo_url ?? '');
  const [websiteOrigins, setWebsiteOrigins] = useState(channel.allowed_origins.join('\n'));
  const [phoneNumberId, setPhoneNumberId] = useState(channel.whatsapp_phone_number_id ?? '');
  const [wabaId, setWabaId] = useState(channel.whatsapp_waba_id ?? '');
  const [accessToken, setAccessToken] = useState('');
  const initialChannelSync = useRef(true);

  useEffect(() => {
    if (initialChannelSync.current) {
      initialChannelSync.current = false;
      return;
    }
    setWebsiteName(channel.widget_display_name ?? channel.display_name);
    setWebsiteColor(channel.widget_primary_color ?? '#2457C5');
    setWebsiteWelcome(channel.widget_welcome_message ?? 'Hello! How can we help you today?');
    setWebsiteLogo(channel.widget_logo_url ?? '');
    setWebsiteOrigins(channel.allowed_origins.join('\n'));
    setPhoneNumberId(channel.whatsapp_phone_number_id ?? '');
    setWabaId(channel.whatsapp_waba_id ?? '');
    setAccessToken('');
  }, [channel]);

  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setActionError(null);
    try {
      await action();
    } catch (caught) {
      setActionError(describeChannelError(caught));
    } finally {
      setBusy(false);
    }
  }

  async function submitWebsiteChat(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await run(async () => {
      const origins = websiteOrigins
        .split(/\r?\n|,/)
        .map((origin) => origin.trim())
        .filter((origin) => origin.length > 0);
      await configureWebsiteChat(channel.id, {
        widget_display_name: websiteName.trim(),
        primary_color: websiteColor.trim(),
        welcome_message: websiteWelcome.trim(),
        logo_url: websiteLogo.trim() === '' ? null : websiteLogo.trim(),
        allowed_origins: origins,
      });
      onChanged();
    });
  }

  async function submitWhatsApp(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await run(async () => {
      await configureWhatsApp(channel.id, {
        phone_number_id: phoneNumberId.trim(),
        waba_id: wabaId.trim(),
        access_token: accessToken,
      });
      setAccessToken('');
      onChanged();
    });
  }

  async function verify() {
    await run(async () => {
      const result = await startChannelVerification(
        channel.id,
        channel.channel_type === 'whatsapp' && testPhone.trim() !== ''
          ? { test_recipient_phone: testPhone.trim() }
          : {},
      );
      setActivationCode(result.activation_code ?? null);
      setActivationMessage(
        result.channel_type === 'whatsapp'
          ? `Send the code to your connected WhatsApp number before ${formatTime(result.expires_at)}.`
          : `Complete a real test conversation from an allowed origin before ${formatTime(result.expires_at)}, answer it, then resolve it.`,
      );
      onChanged();
    });
  }

  async function refreshHealth() {
    await run(async () => {
      setHealth(await getChannelHealth(channel.id));
    });
  }

  const healthState = health?.health_state ?? channel.health_state;
  const healthIssues = health?.issues ?? channel.health_issues;
  const isDisconnected = channel.lifecycle_state === 'disconnected';
  const isResolvedTest = channel.latest_activation_test?.status === 'succeeded';

  return (
    <article className="card channel-card" aria-labelledby={`channel-${channel.id}-title`}>
      <div className="channel-card-head">
        <div>
          <p className="eyebrow">{label(channel.channel_type)}</p>
          <h2 id={`channel-${channel.id}-title`}>{channel.display_name}</h2>
          <p className="muted">
            {businessName} · {teamName}
          </p>
        </div>
        <div className="channel-pills">
          <span className="value-pill" data-state={channel.lifecycle_state}>
            {label(channel.lifecycle_state)}
          </span>
          <span className="value-pill" data-health={healthState}>
            Health: {label(healthState)}
          </span>
        </div>
      </div>

      <dl className="channel-meta">
        <div>
          <dt>Channel ID</dt>
          <dd>
            <code>{channel.id}</code>
          </dd>
        </div>
        {channel.channel_type === 'website_chat' ? (
          <>
            <div>
              <dt>Public connection ID</dt>
              <dd>
                <code>{channel.public_id ?? 'Assigned after configuration'}</code>
              </dd>
            </div>
            <div>
              <dt>Allowed origins</dt>
              <dd>
                {channel.allowed_origins.length > 0 ? channel.allowed_origins.join(', ') : '—'}
              </dd>
            </div>
          </>
        ) : (
          <>
            <div>
              <dt>Phone number ID</dt>
              <dd>
                <code>{channel.whatsapp_phone_number_id ?? '—'}</code>
              </dd>
            </div>
            <div>
              <dt>WABA ID</dt>
              <dd>
                <code>{channel.whatsapp_waba_id ?? '—'}</code>
              </dd>
            </div>
            <div>
              <dt>Encrypted credentials</dt>
              <dd>{channel.has_credentials ? 'Stored (never returned)' : 'Not stored'}</dd>
            </div>
          </>
        )}
      </dl>

      {healthIssues.length > 0 ? (
        <ul className="channel-issues" aria-label="Channel health issues">
          {healthIssues.map((issue) => (
            <li key={issue}>{label(issue)}</li>
          ))}
        </ul>
      ) : null}

      {channel.latest_activation_test ? (
        <p className="channel-test-status">
          Latest activation test: <strong>{label(channel.latest_activation_test.status)}</strong> ·
          Expires {formatTime(channel.latest_activation_test.expires_at)}
          {channel.latest_activation_test.failure_code
            ? ` · ${label(channel.latest_activation_test.failure_code)}`
            : ''}
        </p>
      ) : (
        <p className="channel-test-status">No activation test started.</p>
      )}

      {activationCode ? (
        <div className="notice notice-info" role="status">
          <span>
            WhatsApp activation code (shown once):{' '}
            <strong className="mono">{activationCode}</strong>
          </span>
        </div>
      ) : null}
      {activationMessage ? <p className="muted">{activationMessage}</p> : null}
      <ErrorBanner message={actionError} />

      {canManage && !isDisconnected ? (
        <div className="channel-actions">
          {channel.channel_type === 'website_chat' ? (
            <form className="workspace-form" onSubmit={(event) => void submitWebsiteChat(event)}>
              <h3>Website Chat configuration</h3>
              <div className="form-grid">
                <div className="field">
                  <label htmlFor={`website-name-${channel.id}`}>Widget display name</label>
                  <input
                    id={`website-name-${channel.id}`}
                    value={websiteName}
                    onChange={(event) => setWebsiteName(event.target.value)}
                    maxLength={120}
                    disabled={busy}
                  />
                </div>
                <div className="field">
                  <label htmlFor={`website-color-${channel.id}`}>Primary color</label>
                  <input
                    id={`website-color-${channel.id}`}
                    value={websiteColor}
                    onChange={(event) => setWebsiteColor(event.target.value)}
                    placeholder="#2457C5"
                    disabled={busy}
                  />
                </div>
              </div>
              <div className="field">
                <label htmlFor={`website-welcome-${channel.id}`}>Welcome message</label>
                <input
                  id={`website-welcome-${channel.id}`}
                  value={websiteWelcome}
                  onChange={(event) => setWebsiteWelcome(event.target.value)}
                  maxLength={500}
                  disabled={busy}
                />
              </div>
              <div className="field">
                <label htmlFor={`website-logo-${channel.id}`}>Optional logo URL (HTTPS)</label>
                <input
                  id={`website-logo-${channel.id}`}
                  value={websiteLogo}
                  onChange={(event) => setWebsiteLogo(event.target.value)}
                  placeholder="https://"
                  disabled={busy}
                />
              </div>
              <div className="field">
                <label htmlFor={`website-origins-${channel.id}`}>
                  Allowed HTTPS origins (one per line, up to 10)
                </label>
                <textarea
                  id={`website-origins-${channel.id}`}
                  value={websiteOrigins}
                  onChange={(event) => setWebsiteOrigins(event.target.value)}
                  rows={3}
                  placeholder="https://www.example.com"
                  disabled={busy}
                />
              </div>
              <button className="button button-secondary" type="submit" disabled={busy}>
                Save Website Chat configuration
              </button>
            </form>
          ) : (
            <form className="workspace-form" onSubmit={(event) => void submitWhatsApp(event)}>
              <h3>WhatsApp Cloud API credentials</h3>
              <div className="form-grid">
                <div className="field">
                  <label htmlFor={`wa-phone-${channel.id}`}>Meta phone number ID</label>
                  <input
                    id={`wa-phone-${channel.id}`}
                    value={phoneNumberId}
                    onChange={(event) => setPhoneNumberId(event.target.value)}
                    disabled={busy}
                  />
                </div>
                <div className="field">
                  <label htmlFor={`wa-waba-${channel.id}`}>WhatsApp Business Account ID</label>
                  <input
                    id={`wa-waba-${channel.id}`}
                    value={wabaId}
                    onChange={(event) => setWabaId(event.target.value)}
                    disabled={busy}
                  />
                </div>
              </div>
              <div className="field">
                <label htmlFor={`wa-token-${channel.id}`}>Meta access token</label>
                <input
                  id={`wa-token-${channel.id}`}
                  type="password"
                  autoComplete="off"
                  value={accessToken}
                  onChange={(event) => setAccessToken(event.target.value)}
                  disabled={busy}
                  required
                />
              </div>
              <p className="muted">
                Credentials are encrypted before storage and are never returned by the API. Enter a
                new token only when rotating credentials.
              </p>
              <button className="button button-secondary" type="submit" disabled={busy}>
                Save WhatsApp credentials
              </button>
            </form>
          )}

          <div className="channel-verify">
            <h3>Activation test</h3>
            {channel.channel_type === 'whatsapp' ? (
              <div className="field">
                <label htmlFor={`wa-test-phone-${channel.id}`}>
                  Authorized test recipient number
                </label>
                <input
                  id={`wa-test-phone-${channel.id}`}
                  value={testPhone}
                  onChange={(event) => setTestPhone(event.target.value)}
                  placeholder="+2010..."
                  disabled={busy}
                />
              </div>
            ) : channel.public_id ? (
              <p className="muted">
                Open the widget on an allowed origin for public connection{' '}
                <code>{channel.public_id}</code>, send a test message, answer it from Inbox, then
                resolve the test conversation before activation.
              </p>
            ) : (
              <p className="muted">
                Save the Website Chat configuration to create the public connection.
              </p>
            )}
            <div className="button-row">
              <button
                className="button button-secondary"
                type="button"
                onClick={() => void verify()}
                disabled={busy}
              >
                {channel.channel_type === 'whatsapp'
                  ? 'Start WhatsApp verification'
                  : 'Start Website Chat test'}
              </button>
              {channel.channel_type === 'website_chat' ? (
                <button
                  className="button button-primary"
                  type="button"
                  onClick={() =>
                    void run(async () => {
                      await activateWebsiteChat(channel.id);
                      onChanged();
                    })
                  }
                  disabled={busy || !isResolvedTest}
                >
                  Activate Website Chat
                </button>
              ) : null}
              <button
                className="button button-quiet"
                type="button"
                onClick={() => void refreshHealth()}
                disabled={busy}
              >
                Refresh health
              </button>
            </div>
          </div>

          <div className="channel-lifecycle">
            <h3>Lifecycle controls</h3>
            <div className="field">
              <label htmlFor={`channel-reason-${channel.id}`}>
                Reason for suspension or disconnection
              </label>
              <input
                id={`channel-reason-${channel.id}`}
                value={reason}
                onChange={(event) => setReason(event.target.value)}
                placeholder="operator_request"
                disabled={busy}
              />
            </div>
            <div className="button-row">
              {channel.lifecycle_state === 'suspended' ? (
                <button
                  className="button button-primary"
                  type="button"
                  onClick={() =>
                    void run(async () => {
                      await resumeChannel(channel.id);
                      onChanged();
                    })
                  }
                  disabled={busy}
                >
                  Resume channel
                </button>
              ) : (
                <button
                  className="button button-secondary"
                  type="button"
                  onClick={() =>
                    void run(async () => {
                      await suspendChannel(channel.id, reason.trim());
                      onChanged();
                    })
                  }
                  disabled={busy || reason.trim() === ''}
                >
                  Suspend channel
                </button>
              )}
              <button
                className="button button-danger"
                type="button"
                onClick={() =>
                  void run(async () => {
                    await disconnectChannel(channel.id, reason.trim());
                    setActivationCode(null);
                    setActivationMessage(null);
                    onChanged();
                  })
                }
                disabled={busy || reason.trim() === ''}
              >
                Disconnect channel
              </button>
            </div>
            <p className="muted">
              Suspension pauses new inbound work and outbound sends while keeping history readable.
              Disconnection removes stored credentials and configuration.
            </p>
          </div>
        </div>
      ) : null}
    </article>
  );
}

export function ChannelsPage() {
  const canManage = usePermission(Permission.ManageChannels);
  const [channels, setChannels] = useState<ChannelConnectionResponse[]>([]);
  const [businesses, setBusinesses] = useState<ClientBusinessResponse[]>([]);
  const [teams, setTeams] = useState<TeamResponse[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [fieldError, setFieldError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [businessId, setBusinessId] = useState('');
  const [teamId, setTeamId] = useState('');
  const [channelType, setChannelType] = useState('website_chat');
  const [displayName, setDisplayName] = useState('');
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    void reloadKey;
    let active = true;
    setLoading(true);
    setError(null);
    void Promise.all([listChannels(), listClientBusinesses(), listTeams()])
      .then(([nextChannels, nextBusinesses, nextTeams]) => {
        if (!active) return;
        setChannels(nextChannels);
        setBusinesses(nextBusinesses);
        setTeams(nextTeams);
        setBusinessId((current) => current || (nextBusinesses[0]?.id ?? ''));
        setTeamId((current) => {
          if (current) return current;
          const firstBusiness = nextBusinesses[0]?.id;
          return nextTeams.find((team) => team.client_business_id === firstBusiness)?.id ?? '';
        });
      })
      .catch((caught: unknown) => {
        if (active) setError(describeChannelError(caught));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [reloadKey]);

  const reload = useCallback(() => setReloadKey((key) => key + 1), []);
  const filteredTeams = useMemo(
    () => teams.filter((team) => team.client_business_id === businessId),
    [teams, businessId],
  );

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    if (displayName.trim().length < 2) {
      setFieldError('Enter a display name of at least 2 characters.');
      return;
    }
    if (!businessId || !teamId) {
      setFieldError('Select a Client Business and a default receiving Team.');
      return;
    }
    setFieldError(null);
    setSubmitting(true);
    try {
      await createChannel({
        client_business_id: businessId,
        channel_type: channelType,
        display_name: displayName.trim(),
        default_team_id: teamId,
      });
      setDisplayName('');
      reload();
    } catch (caught) {
      setFormError(describeChannelError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  const businessNames = new Map(businesses.map((item) => [item.id, item.name]));
  const teamNames = new Map(teams.map((item) => [item.id, item.name]));

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Channels"
        title="Channel Connections"
        description="Configure Website Chat and direct Meta WhatsApp Cloud API connections, run activation tests, and manage lifecycle and health."
      />
      <ErrorBanner message={error} onRetry={reload} />
      {canManage ? (
        <section className="card workspace-panel" aria-labelledby="create-channel-title">
          <h2 id="create-channel-title">Create Channel Connection</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleCreate(event)}
            noValidate
          >
            <FormError message={formError} />
            <div className="form-grid">
              <div className="field">
                <label htmlFor="channel-business">Client Business</label>
                <select
                  id="channel-business"
                  value={businessId}
                  onChange={(event) => {
                    const nextBusiness = event.target.value;
                    setBusinessId(nextBusiness);
                    setTeamId(
                      teams.find((team) => team.client_business_id === nextBusiness)?.id ?? '',
                    );
                  }}
                  disabled={submitting}
                >
                  <option value="">Select a Client Business</option>
                  {businesses.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="channel-team">Default receiving Team</label>
                <select
                  id="channel-team"
                  value={teamId}
                  onChange={(event) => setTeamId(event.target.value)}
                  disabled={submitting}
                >
                  <option value="">Select a Team</option>
                  {filteredTeams.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="channel-type">Channel type</label>
                <select
                  id="channel-type"
                  value={channelType}
                  onChange={(event) => setChannelType(event.target.value)}
                  disabled={submitting}
                >
                  <option value="website_chat">Website Chat</option>
                  <option value="whatsapp">WhatsApp Cloud API</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="channel-display-name">Display name</label>
                <input
                  id="channel-display-name"
                  value={displayName}
                  onChange={(event) => setDisplayName(event.target.value)}
                  maxLength={120}
                  disabled={submitting}
                />
              </div>
            </div>
            <FieldError message={fieldError} />
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Creating…' : 'Create channel'}
            </button>
          </form>
        </section>
      ) : null}

      {loading ? <Loading message="Loading channels…" /> : null}
      {!loading && channels.length === 0 && error === null ? (
        <p className="empty-state">
          No Channel Connections yet.{' '}
          {canManage
            ? 'Create one above.'
            : 'Ask an Owner or Administrator to configure a channel.'}
        </p>
      ) : null}
      <div className="channel-list">
        {channels.map((channel) => (
          <ChannelCard
            key={channel.id}
            channel={channel}
            businessName={businessNames.get(channel.client_business_id) ?? 'Client Business'}
            teamName={teamNames.get(channel.default_team_id) ?? 'Team'}
            onChanged={reload}
          />
        ))}
      </div>
    </div>
  );
}

export function InboxPage() {
  const [conversations, setConversations] = useState<ConversationResponse[]>([]);
  const conversationsRef = useRef<ConversationResponse[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useRealtimeInvalidation((invalidation) => {
    if (invalidation.inbox || invalidation.conversationIds.length > 0) {
      setReloadKey((key) => key + 1);
    }
  });

  useEffect(() => {
    void reloadKey;
    let active = true;
    if (conversationsRef.current.length === 0) setLoading(true);
    setError(null);
    void listConversations()
      .then((items) => {
        if (active) {
          conversationsRef.current = items;
          setConversations(items);
        }
      })
      .catch((caught: unknown) => {
        if (active) setError(describeChannelError(caught));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [reloadKey]);

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Inbox"
        title="Conversations"
        description="Shared Team queues and assigned conversations across Website Chat and WhatsApp."
      />
      <div className="button-row">
        <button
          className="button button-secondary"
          type="button"
          onClick={() => setReloadKey((key) => key + 1)}
        >
          Refresh inbox
        </button>
      </div>
      <ErrorBanner message={error} onRetry={() => setReloadKey((key) => key + 1)} />
      {loading ? <Loading message="Loading conversations…" /> : null}
      {!loading && conversations.length === 0 && error === null ? (
        <p className="empty-state">No conversations are visible in your authorized scope.</p>
      ) : null}
      <div className="inbox-list">
        {conversations.map((conversation) => (
          <article className="card inbox-item" key={conversation.id}>
            <div className="inbox-item-head">
              <div>
                <h2>
                  <Link to={`/inbox/${conversation.id}`}>
                    {conversation.participant_detail ?? conversation.participant_type}
                  </Link>
                </h2>
                <p className="muted">
                  {label(conversation.channel_type)} · {conversation.channel_display_name} ·{' '}
                  {conversation.team_name}
                </p>
              </div>
              <div className="channel-pills">
                <span className="value-pill" data-state={conversation.status}>
                  {label(conversation.status)}
                </span>
                {conversation.is_activation_test ? (
                  <span className="value-pill" data-state="pending_verification">
                    Activation test
                  </span>
                ) : null}
                {conversation.channel_type === 'whatsapp' ? (
                  <span
                    className="value-pill"
                    data-state={conversation.whatsapp_window_open ? 'active' : 'suspended'}
                  >
                    Window {conversation.whatsapp_window_open ? 'open' : 'closed'}
                  </span>
                ) : null}
              </div>
            </div>
            {conversation.last_message_body ? (
              <p className="inbox-preview" dir="auto">
                {conversation.last_message_direction === 'outbound' ? 'You: ' : ''}
                {conversation.last_message_body}
              </p>
            ) : null}
            <p className="muted">
              Assigned to {conversation.assigned_to_email ?? 'Unassigned'} · Last activity{' '}
              {formatTime(conversation.last_message_at ?? conversation.updated_at)}
            </p>
          </article>
        ))}
      </div>
    </div>
  );
}

export function ConversationDetailPage() {
  const { conversationId } = useParams();
  const { state } = useAuth();
  const membership = state.membership;
  const [detail, setDetail] = useState<ConversationDetailResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reply, setReply] = useState('');
  const [selectedHandler, setSelectedHandler] = useState('');
  const [selectedTeam, setSelectedTeam] = useState('');
  const [confirmMessageId, setConfirmMessageId] = useState<string | null>(null);
  const [confirmResolve, setConfirmResolve] = useState(false);
  const loadedRef = useRef(false);

  const load = useCallback(async () => {
    if (!conversationId) return;
    try {
      const next = await getConversation(conversationId);
      setDetail(next);
      setError(null);
      if (!loadedRef.current) {
        loadedRef.current = true;
        setSelectedHandler(next.conversation.assigned_membership_id ?? '');
        setSelectedTeam(next.transferable_teams[0]?.id ?? '');
      }
    } catch (caught) {
      setError(describeChannelError(caught));
    } finally {
      setLoading(false);
    }
  }, [conversationId]);

  useEffect(() => {
    loadedRef.current = false;
    void load();
    const timer = window.setInterval(() => void load(), 30000);
    return () => window.clearInterval(timer);
  }, [load]);

  useRealtimeInvalidation((invalidation) => {
    if (!conversationId) return;
    const relevant =
      invalidation.conversationIds.includes(conversationId) ||
      (invalidation.inbox && invalidation.conversationIds.length === 0);
    if (relevant) void load();
  });

  async function run(action: () => Promise<unknown>) {
    if (busy || !conversationId) return;
    setBusy(true);
    setActionError(null);
    try {
      await action();
      await load();
    } catch (caught) {
      setActionError(describeChannelError(caught));
    } finally {
      setBusy(false);
    }
  }

  if (loading && detail === null) {
    return (
      <div className="workspace-page">
        <PageHeader eyebrow="Inbox" title="Conversation" description="Loading conversation…" />
        <Loading message="Loading conversation…" />
      </div>
    );
  }

  if (detail === null) {
    return (
      <div className="workspace-page">
        <PageHeader
          eyebrow="Inbox"
          title="Conversation"
          description="The conversation could not be loaded."
        />
        <ErrorBanner message={error} onRetry={() => void load()} />
        <Link to="/inbox">Back to inbox</Link>
      </div>
    );
  }

  const { conversation, messages, attempts, eligible_handlers } = detail;
  const ownMembershipId = membership?.id ?? null;
  const isAssignedToMe =
    conversation.assigned_membership_id !== null &&
    conversation.assigned_membership_id === ownMembershipId;
  const isResolved = conversation.status === 'resolved';
  const channelUnavailable =
    conversation.channel_lifecycle_state === 'suspended' ||
    conversation.channel_lifecycle_state === 'disconnected';
  const windowClosed =
    conversation.channel_type === 'whatsapp' && !conversation.whatsapp_window_open;
  const canReply = !isResolved && !channelUnavailable && !windowClosed && isAssignedToMe;
  const managementRoles = ['owner', 'administrator', 'supervisor'];
  const canManage =
    membership !== null && (managementRoles.includes(membership.role) || isAssignedToMe);
  const canChangeStatus = !isResolved && (isAssignedToMe || canManage);

  let replyBlocker: string | null = null;
  if (isResolved) replyBlocker = 'This conversation is resolved and read-only.';
  else if (channelUnavailable)
    replyBlocker = 'The channel is suspended or disconnected. Outbound sends are paused.';
  else if (windowClosed)
    replyBlocker =
      'The WhatsApp 24-hour service window is closed. Free-form replies are unavailable.';
  else if (!isAssignedToMe) replyBlocker = 'Claim or assign this conversation to send a reply.';

  return (
    <div className="workspace-page conversation-page">
      <PageHeader
        eyebrow="Conversation"
        title={conversation.participant_detail ?? conversation.participant_type}
        description={`${label(conversation.channel_type)} · ${conversation.channel_display_name} · ${conversation.team_name}`}
      />
      <div className="button-row">
        <Link className="button button-quiet" to="/inbox">
          Back to inbox
        </Link>
        <button
          className="button button-secondary"
          type="button"
          onClick={() => void load()}
          disabled={busy}
        >
          Refresh conversation
        </button>
      </div>
      <ErrorBanner message={error} />
      <ErrorBanner message={actionError} />

      <section className="card conversation-summary" aria-label="Conversation summary">
        <div className="channel-pills">
          <span className="value-pill" data-state={conversation.status}>
            {label(conversation.status)}
          </span>
          {conversation.is_activation_test ? (
            <span className="value-pill" data-state="pending_verification">
              Activation test (excluded from reporting)
            </span>
          ) : null}
          <span className="value-pill" data-state={conversation.channel_lifecycle_state}>
            Channel: {label(conversation.channel_lifecycle_state)}
          </span>
          {conversation.channel_type === 'whatsapp' ? (
            <span
              className="value-pill"
              data-state={conversation.whatsapp_window_open ? 'active' : 'suspended'}
            >
              24-hour window {conversation.whatsapp_window_open ? 'open' : 'closed'}
            </span>
          ) : null}
        </div>
        <dl className="channel-meta">
          <div>
            <dt>Assigned handler</dt>
            <dd>{conversation.assigned_to_email ?? 'Unassigned'}</dd>
          </div>
          <div>
            <dt>Team</dt>
            <dd>{conversation.team_name}</dd>
          </div>
          <div>
            <dt>Last inbound</dt>
            <dd>{formatTime(conversation.last_inbound_at)}</dd>
          </div>
          {conversation.channel_type === 'whatsapp' ? (
            <div>
              <dt>Window expires</dt>
              <dd>{formatTime(conversation.whatsapp_reply_window_expires_at)}</dd>
            </div>
          ) : null}
        </dl>
        {!isResolved ? (
          <div className="conversation-controls">
            {conversation.assigned_membership_id === null ? (
              <button
                className="button button-primary"
                type="button"
                onClick={() => void run(() => claimConversation(conversation.id))}
                disabled={busy}
              >
                Claim conversation
              </button>
            ) : null}
            {canManage ? (
              <>
                <div className="inline-field">
                  <label htmlFor="assign-handler">Assign handler</label>
                  <select
                    id="assign-handler"
                    value={selectedHandler}
                    onChange={(event) => setSelectedHandler(event.target.value)}
                    disabled={busy}
                  >
                    <option value="">Select an eligible handler</option>
                    {eligible_handlers.map((handler) => (
                      <option key={handler.membership_id} value={handler.membership_id}>
                        {handler.email} ({label(handler.role)})
                      </option>
                    ))}
                  </select>
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() =>
                      void run(() =>
                        assignConversation(conversation.id, {
                          membership_id: selectedHandler,
                        }),
                      )
                    }
                    disabled={busy || selectedHandler === ''}
                  >
                    Assign
                  </button>
                </div>
                {conversation.assigned_membership_id !== null ? (
                  <button
                    className="button button-quiet"
                    type="button"
                    onClick={() => void run(() => returnConversationToQueue(conversation.id))}
                    disabled={busy}
                  >
                    Return to Team queue
                  </button>
                ) : null}
                <div className="inline-field">
                  <label htmlFor="transfer-team">Transfer to Team</label>
                  <select
                    id="transfer-team"
                    value={selectedTeam}
                    onChange={(event) => setSelectedTeam(event.target.value)}
                    disabled={busy}
                  >
                    {detail.transferable_teams.length === 0 ? (
                      <option value="">No other active Teams available</option>
                    ) : (
                      detail.transferable_teams.map((team) => (
                        <option key={team.id} value={team.id}>
                          {team.name}
                        </option>
                      ))
                    )}
                  </select>
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() =>
                      void run(() =>
                        transferConversation(conversation.id, { team_id: selectedTeam }),
                      )
                    }
                    disabled={busy || selectedTeam === '' || selectedTeam === conversation.team_id}
                  >
                    Transfer conversation
                  </button>
                </div>
              </>
            ) : null}
            {canChangeStatus ? (
              <div className="button-row">
                {conversation.status === 'open' ? (
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() =>
                      void run(() => setConversationStatus(conversation.id, { status: 'pending' }))
                    }
                    disabled={busy}
                  >
                    Set Pending
                  </button>
                ) : null}
                {confirmResolve ? (
                  <>
                    <button
                      className="button button-danger"
                      type="button"
                      onClick={() =>
                        void run(() =>
                          setConversationStatus(conversation.id, { status: 'resolved' }),
                        )
                      }
                      disabled={busy}
                    >
                      Confirm resolve (terminal)
                    </button>
                    <button
                      className="button button-quiet"
                      type="button"
                      onClick={() => setConfirmResolve(false)}
                      disabled={busy}
                    >
                      Cancel
                    </button>
                  </>
                ) : (
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => setConfirmResolve(true)}
                    disabled={busy}
                  >
                    Resolve conversation
                  </button>
                )}
              </div>
            ) : null}
          </div>
        ) : (
          <p className="muted">
            Resolved {formatTime(conversation.resolved_at)}. Resolved conversations are terminal; a
            new inbound message starts a new conversation.
          </p>
        )}
      </section>

      <section className="card conversation-messages" aria-labelledby="messages-title">
        <h2 id="messages-title">Messages</h2>
        {messages.length === 0 ? (
          <p className="empty-state">No messages yet.</p>
        ) : (
          <ol className="message-list" aria-live="polite" aria-relevant="additions">
            {messages.map((message) => {
              const outbound = message.direction === 'outbound';
              const status = message.delivery_status ?? 'stored';
              return (
                <li
                  key={message.id}
                  className={outbound ? 'message-item message-outbound' : 'message-item'}
                >
                  <div className="message-meta">
                    <strong>
                      {outbound
                        ? `Agent${message.author_email ? ` (${message.author_email})` : ''}`
                        : label(message.author_type)}
                    </strong>
                    <span>{formatTime(message.created_at)}</span>
                  </div>
                  <p className="message-body" dir="auto">
                    {message.body}
                  </p>
                  {outbound ? (
                    <div className="message-status">
                      <span className="value-pill" data-state={status}>
                        {status === 'delivery_unknown' ? 'Delivery Unknown' : label(status)}
                      </span>
                      {message.attempt_count > 0 ? (
                        <span className="muted">Attempts: {message.attempt_count}</span>
                      ) : null}
                      {message.queue_release_reason === 'skip_and_continue' ? (
                        <span className="muted">Skipped — later messages were released</span>
                      ) : null}
                      {status === 'delivery_unknown' ? (
                        <p className="message-warning">
                          Delivery outcome is ambiguous. OMICX will not resend automatically. Retry
                          only after confirming the customer did not receive this message.
                        </p>
                      ) : null}
                      {message.last_error_code ? (
                        <span className="muted">Last error: {message.last_error_code}</span>
                      ) : null}
                      {message.can_retry || message.can_skip ? (
                        <div className="button-row">
                          {message.can_retry ? (
                            confirmMessageId === message.id ? (
                              <>
                                <button
                                  className="button button-danger"
                                  type="button"
                                  onClick={() => {
                                    setConfirmMessageId(null);
                                    void run(() =>
                                      retryOutboundMessage(conversation.id, message.id),
                                    );
                                  }}
                                  disabled={busy}
                                >
                                  Confirm retry as new attempt (may duplicate)
                                </button>
                                <button
                                  className="button button-quiet"
                                  type="button"
                                  onClick={() => setConfirmMessageId(null)}
                                  disabled={busy}
                                >
                                  Cancel retry
                                </button>
                              </>
                            ) : (
                              <button
                                className="button button-secondary"
                                type="button"
                                onClick={() => setConfirmMessageId(message.id)}
                                disabled={busy}
                              >
                                Retry as new attempt
                              </button>
                            )
                          ) : null}
                          {message.can_skip ? (
                            <button
                              className="button button-secondary"
                              type="button"
                              onClick={() =>
                                void run(() => skipOutboundMessage(conversation.id, message.id))
                              }
                              disabled={busy}
                            >
                              Skip and Continue
                            </button>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ol>
        )}
      </section>

      <section className="card conversation-composer" aria-labelledby="reply-title">
        <h2 id="reply-title">Reply</h2>
        {replyBlocker ? <p className="notice notice-warning">{replyBlocker}</p> : null}
        <form
          className="workspace-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!canReply || reply.trim() === '') return;
            void run(async () => {
              await sendConversationReply(conversation.id, { body: reply.trim() });
              setReply('');
            });
          }}
        >
          <div className="field">
            <label htmlFor="reply-body">Message body</label>
            <textarea
              id="reply-body"
              value={reply}
              onChange={(event) => setReply(event.target.value)}
              rows={3}
              maxLength={4096}
              disabled={!canReply || busy}
            />
          </div>
          <button
            className="button button-primary"
            type="submit"
            disabled={!canReply || busy || reply.trim() === ''}
          >
            Send reply
          </button>
        </form>
      </section>

      {attempts.length > 0 ? (
        <section className="card conversation-attempts" aria-labelledby="attempts-title">
          <h2 id="attempts-title">Outbound attempts</h2>
          <div className="table-scroll">
            <table className="workspace-table">
              <thead>
                <tr>
                  <th scope="col">Attempt</th>
                  <th scope="col">State</th>
                  <th scope="col">Provider message ID</th>
                  <th scope="col">Error</th>
                  <th scope="col">Finished</th>
                </tr>
              </thead>
              <tbody>
                {attempts.map((attempt) => (
                  <tr key={attempt.id}>
                    <td>{attempt.attempt_no}</td>
                    <td>{label(attempt.state)}</td>
                    <td>
                      <code>{attempt.provider_message_id ?? '—'}</code>
                    </td>
                    <td>{attempt.error_code ?? '—'}</td>
                    <td>{formatTime(attempt.finished_at)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      ) : null}
    </div>
  );
}

export function RoutingExceptionsPage() {
  const [items, setItems] = useState<RoutingExceptionResponse[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    void reloadKey;
    let active = true;
    setLoading(true);
    setError(null);
    void listRoutingExceptions()
      .then((rows) => {
        if (active) setItems(rows);
      })
      .catch((caught: unknown) => {
        if (active) setError(describeChannelError(caught));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [reloadKey]);

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Operations"
        title="Routing Exceptions"
        description="Terminal records for authenticated inbound events that could not be routed. Diagnostic payloads purge after 30 days; there is no replay control."
      />
      <div className="button-row">
        <button
          className="button button-secondary"
          type="button"
          onClick={() => setReloadKey((key) => key + 1)}
        >
          Refresh exceptions
        </button>
      </div>
      <ErrorBanner message={error} onRetry={() => setReloadKey((key) => key + 1)} />
      {loading ? <Loading message="Loading routing exceptions…" /> : null}
      {!loading && items.length === 0 && error === null ? (
        <p className="empty-state">No routing exceptions in your authorized scope.</p>
      ) : null}
      <div className="exception-list">
        {items.map((item) => (
          <article className="card exception-item" key={item.id}>
            <div className="inbox-item-head">
              <div>
                <h2>{label(item.reason_code)}</h2>
                <p className="muted">
                  Recorded {formatTime(item.created_at)} · Payload purge after{' '}
                  {formatTime(item.payload_purge_after)}
                </p>
              </div>
              <code>{item.id}</code>
            </div>
            <p>
              <strong>Diagnostic:</strong> {item.diagnostic}
            </p>
            <p className="muted">
              Repair the channel or routing configuration for future events. Existing exceptions are
              terminal and never auto-replay.
            </p>
          </article>
        ))}
      </div>
    </div>
  );
}
