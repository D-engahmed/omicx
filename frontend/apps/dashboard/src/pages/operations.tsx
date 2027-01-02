import {
  type AgentWorkloadResponse,
  type ClientBusinessSummaryResponse,
  type OperationsConversationResponse,
  type OperationsLiveResponse,
  type OperationsPeriodResponse,
  type OperationsQueueResponse,
  type OperationsSummaryResponse,
  Permission,
} from '@omicx/api-client';
import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { Link } from 'react-router';
import { ApiClientError, getOperationsLive, getOperationsSummary } from '../api';
import { useAuth } from '../auth';
import { FormError } from '../components';
import { Icon } from '../icons';
import { useRealtimeInvalidation } from '../realtime/RealtimeProvider';
import { describeError } from '../validation';

const LIVE_REFRESH_INTERVAL_MS = 30_000;
const MAX_PERIOD_DAYS = 366;

function formatLocalIsoDate(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

function defaultSummaryPeriod(): OperationsPeriodResponse {
  const today = new Date();
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  start.setDate(start.getDate() - 6);
  return { from: formatLocalIsoDate(start), to: formatLocalIsoDate(today) };
}

function validatePeriodInputs(period: OperationsPeriodResponse): string | null {
  const { from, to } = period;
  if (from.trim() === '' || to.trim() === '') {
    return 'Choose both a start date and an end date.';
  }
  const datePattern = /^\d{4}-\d{2}-\d{2}$/;
  if (!datePattern.test(from) || !datePattern.test(to)) {
    return 'Enter dates as YYYY-MM-DD.';
  }
  if (from > to) {
    return 'The start date must be on or before the end date.';
  }
  const fromMs = Date.UTC(
    Number(from.slice(0, 4)),
    Number(from.slice(5, 7)) - 1,
    Number(from.slice(8, 10)),
  );
  const toMs = Date.UTC(
    Number(to.slice(0, 4)),
    Number(to.slice(5, 7)) - 1,
    Number(to.slice(8, 10)),
  );
  const inclusiveDays = Math.round((toMs - fromMs) / 86_400_000) + 1;
  if (inclusiveDays > MAX_PERIOD_DAYS) {
    return 'The selected period must not exceed 366 days.';
  }
  return null;
}

function formatTimestamp(value: string | null | undefined, timezone: string): string {
  if (!value) return '—';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  try {
    return new Intl.DateTimeFormat('en-US', {
      timeZone: timezone,
      year: 'numeric',
      month: 'short',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hourCycle: 'h23',
      timeZoneName: 'short',
    }).format(date);
  } catch {
    return `${date.toISOString().slice(0, 16).replace('T', ' ')} UTC`;
  }
}

function formatUtcTimestamp(value: string): string {
  return formatTimestamp(value, 'UTC');
}

function formatDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return '—';
  }
  if (seconds < 60) {
    return `${Number(seconds.toFixed(1))}s`;
  }
  const totalSeconds = Math.round(seconds);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const remainingSeconds = totalSeconds % 60;
  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  if (remainingSeconds === 0) {
    return `${minutes}m`;
  }
  return `${minutes}m ${remainingSeconds}s`;
}

function humanize(value: string): string {
  return value.replaceAll('_', ' ').replace(/^./, (character) => character.toUpperCase());
}

function channelLabel(value: string): string {
  if (value === 'website_chat') return 'Website Chat';
  if (value === 'whatsapp') return 'WhatsApp';
  return humanize(value);
}

function roleLabel(value: string): string {
  if (value === 'support_agent') return 'Support agent';
  return humanize(value);
}

function describeOperationsError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    if (error.status === 403) {
      return 'Operations reporting is not available for your role or Client Business scope.';
    }
    if (error.status === 400) {
      return error.message;
    }
  }
  return describeError(error, fallback);
}

function OperationsHeader() {
  return (
    <header className="workspace-page-header operations-header">
      <p className="eyebrow">Supervisor operations</p>
      <h1>Operations</h1>
      <p className="lede">
        Monitor live Team queues, unassigned and delayed Conversations, current Agent workload, and
        the standard operational summary for the Client Businesses authorized for your Membership.
      </p>
    </header>
  );
}

function ErrorNotice({
  message,
  onRetry,
  retryLabel,
}: {
  message: string | null;
  onRetry?: () => void;
  retryLabel?: string;
}) {
  if (message === null) return null;
  return (
    <div className="notice notice-warning operations-alert" role="alert">
      <span>{message}</span>
      {onRetry ? (
        <button className="button button-secondary button-compact" type="button" onClick={onRetry}>
          {retryLabel ?? 'Retry'}
        </button>
      ) : null}
    </div>
  );
}

function QueuesTable({ queues }: { queues: OperationsQueueResponse[] }) {
  if (queues.length === 0) {
    return <p className="empty-state">No active Team queues in your authorized scope.</p>;
  }
  return (
    <div className="table-scroll">
      <table className="workspace-table operations-table">
        <caption className="sr-only">
          Current Open and Pending Team queues by authorized Client Business
        </caption>
        <thead>
          <tr>
            <th scope="col">Client Business</th>
            <th scope="col">Team</th>
            <th scope="col" className="operations-numeric">
              Open
            </th>
            <th scope="col" className="operations-numeric">
              Pending
            </th>
            <th scope="col" className="operations-numeric">
              Unassigned Open
            </th>
            <th scope="col" className="operations-numeric">
              Delayed Open
            </th>
          </tr>
        </thead>
        <tbody>
          {queues.map((queue) => (
            <tr key={`${queue.client_business_id}-${queue.team_id}`}>
              <td>
                <strong>{queue.client_business_name}</strong>
                <span className="operations-cell-sub">{queue.client_business_timezone}</span>
              </td>
              <td>{queue.team_name}</td>
              <td className="operations-numeric">{queue.open_count}</td>
              <td className="operations-numeric">{queue.pending_count}</td>
              <td className="operations-numeric">
                <span className="operations-count" data-attention={queue.unassigned_open_count > 0}>
                  {queue.unassigned_open_count}
                </span>
              </td>
              <td className="operations-numeric">
                <span className="operations-count" data-attention={queue.delayed_open_count > 0}>
                  {queue.delayed_open_count}
                </span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ConversationList({
  conversations,
  listLabel,
  emptyMessage,
  canViewInbox,
}: {
  conversations: OperationsConversationResponse[];
  listLabel: string;
  emptyMessage: string;
  canViewInbox: boolean;
}) {
  if (conversations.length === 0) {
    return <p className="empty-state">{emptyMessage}</p>;
  }
  return (
    <ul className="operations-conversation-list" aria-label={listLabel}>
      {conversations.map((conversation) => (
        <li key={conversation.conversation_id} className="operations-conversation-item">
          <div className="operations-conversation-head">
            <div>
              <p className="operations-conversation-title">
                <strong>{conversation.client_business_name}</strong> · {conversation.team_name}
              </p>
              <p className="operations-conversation-sub">
                {channelLabel(conversation.channel_type)} ·{' '}
                <span className="mono">{conversation.conversation_id.slice(0, 8)}</span>
              </p>
            </div>
            <div className="operations-pill-row">
              {conversation.is_unassigned ? <span className="value-pill">Unassigned</span> : null}
              {conversation.delayed_unassigned ? (
                <span className="value-pill operations-pill-danger">
                  Delayed: unassigned &gt; 15 min
                </span>
              ) : null}
              {conversation.delayed_unanswered ? (
                <span className="value-pill operations-pill-danger">
                  Delayed: unanswered &gt; 60 min
                </span>
              ) : null}
            </div>
          </div>

          <dl className="operations-conversation-meta">
            <div>
              <dt>Assigned to</dt>
              <dd>{conversation.assigned_to_email ?? 'Unassigned'}</dd>
            </div>
            {conversation.unassigned_since ? (
              <div>
                <dt>Unassigned since</dt>
                <dd>
                  <time dateTime={conversation.unassigned_since}>
                    {formatTimestamp(
                      conversation.unassigned_since,
                      conversation.client_business_timezone,
                    )}
                  </time>
                </dd>
              </div>
            ) : null}
            {conversation.latest_qualifying_inbound_at ? (
              <div>
                <dt>Latest qualifying inbound</dt>
                <dd>
                  <time dateTime={conversation.latest_qualifying_inbound_at}>
                    {formatTimestamp(
                      conversation.latest_qualifying_inbound_at,
                      conversation.client_business_timezone,
                    )}
                  </time>
                </dd>
              </div>
            ) : null}
            <div>
              <dt>Opened</dt>
              <dd>
                <time dateTime={conversation.created_at}>
                  {formatTimestamp(conversation.created_at, conversation.client_business_timezone)}
                </time>
              </dd>
            </div>
          </dl>

          <div className="operations-conversation-foot">
            <span className="operations-timezone">
              Times shown in {conversation.client_business_timezone}
            </span>
            {canViewInbox ? (
              <Link
                className="text-link"
                to={`/inbox/${conversation.conversation_id}`}
                aria-label={`Open conversation ${conversation.conversation_id} in Inbox`}
              >
                Open in Inbox
                <Icon name="arrow-right" size={14} />
              </Link>
            ) : null}
          </div>
        </li>
      ))}
    </ul>
  );
}

function WorkloadTable({
  rows,
  caption,
  showBusiness,
}: {
  rows: AgentWorkloadResponse[];
  caption: string;
  showBusiness: boolean;
}) {
  if (rows.length === 0) {
    return (
      <p className="empty-state operations-empty-compact">
        No active handlers with individually assigned Open or Pending Conversations.
      </p>
    );
  }
  return (
    <div className="table-scroll">
      <table className="workspace-table operations-table">
        <caption className="sr-only">{caption}</caption>
        <thead>
          <tr>
            {showBusiness ? <th scope="col">Client Business</th> : null}
            <th scope="col">Agent</th>
            <th scope="col">Role</th>
            <th scope="col" className="operations-numeric">
              Open
            </th>
            <th scope="col" className="operations-numeric">
              Pending
            </th>
            <th scope="col" className="operations-numeric">
              Total assigned
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={`${row.client_business_id}-${row.membership_id}`}>
              {showBusiness ? <td>{row.client_business_name}</td> : null}
              <td>{row.email}</td>
              <td>{roleLabel(row.role)}</td>
              <td className="operations-numeric">{row.open_count}</td>
              <td className="operations-numeric">{row.pending_count}</td>
              <td className="operations-numeric">
                <strong>{row.total_count}</strong>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function LivePanel({
  live,
  error,
  refreshing,
  canViewInbox,
  onRefresh,
}: {
  live: OperationsLiveResponse | null;
  error: string | null;
  refreshing: boolean;
  canViewInbox: boolean;
  onRefresh: () => void;
}) {
  return (
    <section className="card operations-panel" aria-labelledby="live-operations-title">
      <div className="operations-panel-head">
        <div className="operations-panel-title">
          <span className="card-icon">
            <Icon name="operations" size={21} />
          </span>
          <div>
            <p className="card-kicker">Current state</p>
            <h2 id="live-operations-title">Live operations</h2>
          </div>
        </div>
        <div className="operations-panel-meta">
          <span className="value-pill">
            <span className="status-dot" aria-hidden="true" />
            Auto-refresh 30s
          </span>
          {live ? (
            <p className="operations-updated">
              Updated{' '}
              <time dateTime={live.generated_at}>{formatUtcTimestamp(live.generated_at)}</time>
            </p>
          ) : null}
          <button
            className="button button-secondary button-compact"
            type="button"
            onClick={onRefresh}
            disabled={refreshing}
          >
            {refreshing ? 'Refreshing…' : 'Refresh live view'}
          </button>
        </div>
      </div>

      <p className="operations-section-intro">
        Active Team queues, unassigned and delayed Open Conversations, and current individually
        assigned Agent workload. Timestamps within each Conversation use its Client Business
        timezone; the generated timestamp is shown in UTC.
      </p>

      <span className="sr-only" role="status" aria-live="polite">
        {refreshing ? 'Refreshing live operations.' : ''}
      </span>

      <ErrorNotice
        message={error}
        onRetry={onRefresh}
        retryLabel={live ? 'Retry live refresh' : 'Retry live view'}
      />

      {live === null && error === null ? (
        <p className="empty-state" role="status">
          Loading live operations…
        </p>
      ) : null}

      {live !== null ? (
        <>
          {live.truncated ? (
            <div className="notice notice-warning" role="status">
              <span>
                <strong>Showing a bounded subset of Conversations.</strong> At most 500 matching
                unassigned or delayed Open Conversations are returned. Queue totals and Agent
                workload remain complete for your authorized scope.
              </span>
            </div>
          ) : null}

          <div className="operations-subsection">
            <h3>Team queues</h3>
            <QueuesTable queues={live.queues} />
          </div>

          <div className="operations-subsection">
            <div className="operations-subsection-head">
              <h3>Unassigned and delayed Conversations</h3>
              <p className="operations-note">
                A Conversation appears in both lists when it is unassigned and also delayed.
              </p>
            </div>
            <div className="operations-conversation-grid">
              <div className="operations-conversation-column">
                <h4>
                  Unassigned Open Conversations{' '}
                  <span className="operations-count-badge">
                    {live.unassigned_conversations.length}
                  </span>
                </h4>
                <ConversationList
                  conversations={live.unassigned_conversations}
                  listLabel="Unassigned Open Conversations"
                  emptyMessage="No unassigned Open Conversations in your authorized scope."
                  canViewInbox={canViewInbox}
                />
              </div>
              <div className="operations-conversation-column">
                <h4>
                  Delayed Open Conversations{' '}
                  <span className="operations-count-badge">
                    {live.delayed_conversations.length}
                  </span>
                </h4>
                <ConversationList
                  conversations={live.delayed_conversations}
                  listLabel="Delayed Open Conversations"
                  emptyMessage="No delayed Open Conversations in your authorized scope."
                  canViewInbox={canViewInbox}
                />
              </div>
            </div>
          </div>

          <div className="operations-subsection">
            <h3>Current Agent workload</h3>
            <p className="operations-note">
              Open plus Pending Conversations individually assigned to a handler; Test Conversations
              and Resolved Conversations are excluded.
            </p>
            <WorkloadTable
              rows={live.agent_workload}
              caption="Current Agent workload for authorized Client Businesses"
              showBusiness
            />
          </div>
        </>
      ) : null}
    </section>
  );
}

function BusinessSummaryCard({
  business,
  period,
}: {
  business: ClientBusinessSummaryResponse;
  period: OperationsPeriodResponse;
}) {
  const averageFirstResponse = formatDuration(business.average_first_response_time_seconds);
  return (
    <article
      className="operations-business-card"
      aria-labelledby={`business-summary-${business.client_business_id}`}
    >
      <header className="operations-business-head">
        <div>
          <h3 id={`business-summary-${business.client_business_id}`}>
            {business.client_business_name}
          </h3>
          <p className="operations-business-meta">
            Timezone <strong>{business.timezone}</strong> · Local reporting dates{' '}
            <strong>{period.from}</strong> to <strong>{period.to}</strong>
          </p>
        </div>
        <span className="value-pill" data-state={business.lifecycle_state}>
          {humanize(business.lifecycle_state)}
        </span>
      </header>

      <dl className="operations-metric-grid">
        <div className="operations-metric">
          <dt>Average First Response Time</dt>
          <dd>
            <span className="operations-metric-value">{averageFirstResponse}</span>
            <span className="operations-metric-note">
              {business.answered_conversation_count > 0
                ? `${business.answered_conversation_count} answered in selected period`
                : 'No answered Conversations in selected period'}
            </span>
          </dd>
        </div>
        <div className="operations-metric">
          <dt>Conversations in period</dt>
          <dd>
            <span className="operations-metric-value">{business.conversation_count}</span>
            <span className="operations-metric-note">
              First qualifying inbound in selected period
            </span>
          </dd>
        </div>
        <div className="operations-metric">
          <dt>Answered in period</dt>
          <dd>
            <span className="operations-metric-value">{business.answered_conversation_count}</span>
            <span className="operations-metric-note">First successful outbound Agent reply</span>
          </dd>
        </div>
        <div className="operations-metric">
          <dt>Unanswered in period</dt>
          <dd>
            <span className="operations-metric-value">
              {business.unanswered_conversation_count}
            </span>
            <span className="operations-metric-note">
              Cohort Conversations without a successful Agent reply
            </span>
          </dd>
        </div>
        <div className="operations-metric">
          <dt>Delayed Conversations</dt>
          <dd>
            <span className="operations-metric-value">{business.delayed_conversation_count}</span>
            <span className="operations-metric-note">
              Current state; unassigned &gt; 15 min or unanswered &gt; 60 min
            </span>
          </dd>
        </div>
      </dl>

      <div className="operations-business-workload">
        <h4>Current Agent workload</h4>
        <WorkloadTable
          rows={business.agent_workload}
          caption={`Current Agent workload for ${business.client_business_name}`}
          showBusiness={false}
        />
      </div>
    </article>
  );
}

export function OperationsPage() {
  const { state } = useAuth();
  const canViewOperations = state.permissions.includes(Permission.ViewOperations);
  const canViewInbox = state.permissions.includes(Permission.ViewInbox);

  const [periodInputs, setPeriodInputs] = useState<OperationsPeriodResponse>(() =>
    defaultSummaryPeriod(),
  );
  const initialPeriodRef = useRef<OperationsPeriodResponse>(periodInputs);
  const [periodFormError, setPeriodFormError] = useState<string | null>(null);

  const [live, setLive] = useState<OperationsLiveResponse | null>(null);
  const [liveError, setLiveError] = useState<string | null>(null);
  const [liveRefreshing, setLiveRefreshing] = useState(false);

  const [summary, setSummary] = useState<OperationsSummaryResponse | null>(null);
  const [summaryError, setSummaryError] = useState<string | null>(null);
  const [summaryRefreshing, setSummaryRefreshing] = useState(false);

  const mountedRef = useRef(true);
  const summaryRequestSeqRef = useRef(0);
  const lastRequestedPeriodRef = useRef<OperationsPeriodResponse>(initialPeriodRef.current);
  const liveInFlightRef = useRef(false);
  const liveQueuedRef = useRef(false);
  const loadLiveRef = useRef<() => Promise<void>>(async () => undefined);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const loadLive = useCallback(async (): Promise<void> => {
    if (liveInFlightRef.current) {
      liveQueuedRef.current = true;
      return;
    }
    liveInFlightRef.current = true;
    setLiveRefreshing(true);
    try {
      const response = await getOperationsLive();
      if (!mountedRef.current) return;
      setLive(response);
      setLiveError(null);
    } catch (error) {
      if (!mountedRef.current) return;
      setLiveError(
        describeOperationsError(error, 'Unable to load live operations. Please try again.'),
      );
    } finally {
      liveInFlightRef.current = false;
      if (mountedRef.current) {
        setLiveRefreshing(false);
      }
      if (liveQueuedRef.current) {
        liveQueuedRef.current = false;
        if (mountedRef.current) {
          void loadLiveRef.current();
        }
      }
    }
  }, []);
  loadLiveRef.current = loadLive;

  const loadSummary = useCallback(async (period: OperationsPeriodResponse): Promise<void> => {
    const requestId = summaryRequestSeqRef.current + 1;
    summaryRequestSeqRef.current = requestId;
    lastRequestedPeriodRef.current = period;
    setSummaryRefreshing(true);
    try {
      const response = await getOperationsSummary(period);
      if (!mountedRef.current || requestId !== summaryRequestSeqRef.current) return;
      setSummary(response);
      setSummaryError(null);
    } catch (error) {
      if (!mountedRef.current || requestId !== summaryRequestSeqRef.current) return;
      setSummaryError(
        describeOperationsError(error, 'Unable to load the operational summary. Please try again.'),
      );
    } finally {
      if (mountedRef.current && requestId === summaryRequestSeqRef.current) {
        setSummaryRefreshing(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!canViewOperations) return;
    void loadSummary(initialPeriodRef.current);
  }, [canViewOperations, loadSummary]);

  useEffect(() => {
    if (!canViewOperations) return;
    void loadLiveRef.current();

    const intervalId = window.setInterval(() => {
      if (document.visibilityState === 'hidden') return;
      void loadLiveRef.current();
    }, LIVE_REFRESH_INTERVAL_MS);

    function handleFocus() {
      void loadLiveRef.current();
    }

    function handleVisibilityChange() {
      if (document.visibilityState === 'visible') {
        void loadLiveRef.current();
      }
    }

    function handleOnline() {
      void loadLiveRef.current();
    }

    window.addEventListener('focus', handleFocus);
    window.addEventListener('online', handleOnline);
    document.addEventListener('visibilitychange', handleVisibilityChange);
    return () => {
      window.clearInterval(intervalId);
      window.removeEventListener('focus', handleFocus);
      window.removeEventListener('online', handleOnline);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
  }, [canViewOperations]);

  useRealtimeInvalidation(() => {
    if (canViewOperations) {
      void loadLiveRef.current();
    }
  });

  function handlePeriodSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const period = {
      from: periodInputs.from.trim(),
      to: periodInputs.to.trim(),
    };
    const validationError = validatePeriodInputs(period);
    setPeriodFormError(validationError);
    if (validationError !== null) return;
    void loadSummary(period);
  }

  if (!canViewOperations) {
    return (
      <div className="workspace-page operations-page">
        <OperationsHeader />
        <section
          className="card workspace-panel operations-access-card"
          aria-labelledby="operations-access-title"
        >
          <h2 id="operations-access-title">Operations reporting is restricted</h2>
          <p>
            Live operations and the standard operational summary are available to Owners,
            Administrators, and Supervisors assigned to Client Businesses. Support Agents do not
            have a reporting view.
          </p>
          <p>
            Ask an Owner or Administrator if you need operational reporting access. Server-side
            role, Client Business scope, Organization isolation, and row-level security controls
            protect every reporting response.
          </p>
        </section>
      </div>
    );
  }

  return (
    <div className="workspace-page operations-page">
      <OperationsHeader />

      <LivePanel
        live={live}
        error={liveError}
        refreshing={liveRefreshing}
        canViewInbox={canViewInbox}
        onRefresh={() => void loadLive()}
      />

      <section className="card operations-panel" aria-labelledby="operations-summary-title">
        <div className="operations-panel-head">
          <div className="operations-panel-title">
            <span className="card-icon">
              <Icon name="layers" size={21} />
            </span>
            <div>
              <p className="card-kicker">Reporting period</p>
              <h2 id="operations-summary-title">Operational summary</h2>
            </div>
          </div>
          {summary !== null ? (
            <span className="value-pill">
              {summary.period.from} to {summary.period.to}
            </span>
          ) : null}
        </div>

        <p className="operations-section-intro">
          Standard indicators for each Client Business in your authorized scope. First Response Time
          and period Conversation counts use Conversations whose first qualifying inbound falls
          within the selected local dates; Delayed Conversations and Agent workload are current
          state.
        </p>

        <form
          className="operations-period-form"
          onSubmit={handlePeriodSubmit}
          aria-label="Select reporting period"
        >
          <div className="field">
            <label htmlFor="operations-period-from">From date</label>
            <input
              id="operations-period-from"
              name="from"
              type="date"
              min="2000-01-01"
              max="2100-12-31"
              value={periodInputs.from}
              onChange={(event) =>
                setPeriodInputs((current) => ({ ...current, from: event.target.value }))
              }
              aria-invalid={periodFormError !== null}
            />
          </div>
          <div className="field">
            <label htmlFor="operations-period-to">To date</label>
            <input
              id="operations-period-to"
              name="to"
              type="date"
              min="2000-01-01"
              max="2100-12-31"
              value={periodInputs.to}
              onChange={(event) =>
                setPeriodInputs((current) => ({ ...current, to: event.target.value }))
              }
              aria-invalid={periodFormError !== null}
            />
          </div>
          <button className="button button-primary" type="submit" disabled={summaryRefreshing}>
            {summaryRefreshing ? 'Updating period…' : 'Apply period'}
          </button>
        </form>
        <p className="operations-note">
          Inclusive local calendar dates interpreted in each Client Business&apos;s IANA timezone.
          The maximum selected range is 366 days.
        </p>

        <FormError message={periodFormError} />
        <ErrorNotice
          message={summaryError}
          onRetry={() => void loadSummary(lastRequestedPeriodRef.current)}
          retryLabel="Retry summary"
        />
        <span className="sr-only" role="status" aria-live="polite">
          {summaryRefreshing ? 'Refreshing operational summary.' : ''}
        </span>

        {summary === null && summaryError === null ? (
          <p className="empty-state" role="status">
            Loading operational summary…
          </p>
        ) : null}

        {summary !== null ? (
          <>
            <div className="operations-summary-overview">
              <p>
                Selected period <strong>{summary.period.from}</strong> to{' '}
                <strong>{summary.period.to}</strong> (inclusive local dates).
              </p>
              <p>
                Generated{' '}
                <time dateTime={summary.generated_at}>
                  {formatUtcTimestamp(summary.generated_at)}
                </time>
              </p>
            </div>

            {summary.client_businesses.length === 0 ? (
              <p className="empty-state">
                No Client Businesses are authorized for your Membership scope.
              </p>
            ) : (
              <div className="operations-business-list">
                {summary.client_businesses.map((business) => (
                  <BusinessSummaryCard
                    key={business.client_business_id}
                    business={business}
                    period={summary.period}
                  />
                ))}
              </div>
            )}
          </>
        ) : null}
      </section>

      <section
        className="card operations-definition-card"
        aria-labelledby="metric-definitions-title"
      >
        <div className="operations-panel-title">
          <span className="card-icon">
            <Icon name="book" size={21} />
          </span>
          <div>
            <p className="card-kicker">Metric definitions</p>
            <h2 id="metric-definitions-title">How Operations metrics are calculated</h2>
          </div>
        </div>
        <ul className="operations-definition-list">
          <li>
            <strong>First Response Time:</strong> elapsed continuous wall-clock time from a
            Conversation&apos;s first qualifying inbound Message to its first successful outbound
            Agent text reply. WhatsApp counts only <code>sent</code>, <code>delivered</code>, or{' '}
            <code>read</code> replies; provider acceptance alone does not count. Test Conversations,
            reactions, receipts, calls, and system or non-message items are excluded.
          </li>
          <li>
            <strong>Delayed Conversation:</strong> an Open Conversation unassigned for more than 15
            minutes, or an Open Conversation whose latest qualifying inbound Message has been
            unanswered for more than 60 minutes. Website Chat and WhatsApp follow the same
            thresholds.
          </li>
          <li>
            <strong>Agent Workload:</strong> number of Open plus Pending Conversations individually
            assigned to a conversation handler. Resolved Conversations and Test Conversations are
            excluded.
          </li>
          <li>
            <strong>Scope and time:</strong> every response is restricted server-side to your
            Membership role and authorized Client Businesses. Storage is UTC; Client Business
            timestamps and local reporting dates use each Client Business&apos;s IANA timezone. No
            custom report builder, scheduled delivery, or CSV/PDF export is included.
          </li>
        </ul>
      </section>
    </div>
  );
}
