import type { MembershipRole, MembershipState } from '@omicx/api-client';
import { Navigate } from 'react-router';
import { useAuth } from '../auth';
import { LoadingScreen } from '../components';
import { Icon, type IconName } from '../icons';

const roleLabels: Record<MembershipRole, string> = {
  owner: 'Owner',
  administrator: 'Administrator',
  supervisor: 'Supervisor',
  support_agent: 'Support agent',
};

const stateLabels: Record<MembershipState, string> = {
  active: 'Active',
  suspended: 'Suspended',
  removed: 'Removed',
};

const structureItems: { icon: IconName; title: string; body: string }[] = [
  {
    icon: 'building',
    title: 'Client Businesses',
    body: 'Each record keeps a validated IANA timezone, including Africa/Cairo by default.',
  },
  {
    icon: 'teams',
    title: 'Teams',
    body: 'Every Team belongs to exactly one Client Business with a visible membership history.',
  },
  {
    icon: 'shield',
    title: 'Roles and scope',
    body: 'Owner, Administrator, Supervisor, and Support Agent permissions are enforced on the server.',
  },
  {
    icon: 'invitations',
    title: 'Invitations',
    body: 'Single-use, seven-day invitations with role-specific scope, resend, and revoke controls.',
  },
];

export function DashboardPage() {
  const { state } = useAuth();

  if (state.status === 'loading') {
    return <LoadingScreen message="Loading your workspace…" />;
  }
  if (state.status === 'anonymous') {
    return <Navigate to="/login" replace />;
  }
  if (state.membership === null || state.account === null) {
    return <Navigate to="/onboarding" replace />;
  }

  const { account, membership } = state;
  const roleLabel = roleLabels[membership.role];
  const isOwner = membership.role === 'owner';
  const statusItems = [
    {
      label: 'Identity verified',
      detail: account.email_verified
        ? 'Email address confirmed for sign-in.'
        : 'Email verification is still pending.',
      ready: account.email_verified,
    },
    {
      label: 'Organization ready',
      detail: 'Your BPO workspace record is available.',
      ready: true,
    },
    {
      label: isOwner ? 'Ownership assigned' : 'Role assigned',
      detail: isOwner
        ? 'You can manage this workspace as its owner.'
        : `Your workspace role is ${roleLabel.toLowerCase()}.`,
      ready: membership.state === 'active',
    },
    {
      label: 'Session protected',
      detail: 'Server-managed session; signing out revokes it.',
      ready: true,
    },
  ];

  return (
    <div className="dashboard-page">
      <header className="dashboard-header">
        <div className="dashboard-heading">
          <p className="eyebrow">Workspace overview</p>
          <h1 id="dashboard-title">{membership.organization.name}</h1>
          <p className="lede">
            Your verified account, organization, and membership are ready. This workspace is the
            secure starting point for your BPO operation.
          </p>
        </div>
        <div className="dashboard-header-meta">
          <span className="status-pill status-pill-success">
            <span className="status-dot" aria-hidden="true" />
            {account.email_verified ? 'Verified account' : 'Verification pending'}
          </span>
          <span className="status-pill">
            <span className="status-dot" aria-hidden="true" />
            Secure session
          </span>
        </div>
      </header>

      <section className="dashboard-summary" aria-label="Workspace summary">
        <article className="card summary-card">
          <div className="summary-card-top">
            <span className="summary-icon">
              <Icon name="users" size={21} />
            </span>
            <span className="summary-tag">{account.email_verified ? 'Confirmed' : 'Pending'}</span>
          </div>
          <p className="summary-label">Identity</p>
          <p className="summary-value">{account.email_verified ? 'Verified' : 'Pending'}</p>
          <p className="summary-detail">{account.email}</p>
        </article>

        <article className="card summary-card">
          <div className="summary-card-top">
            <span className="summary-icon summary-icon-navy">
              <Icon name="shield" size={21} />
            </span>
            <span className="value-pill value-pill-success">
              <span className="status-dot" aria-hidden="true" />
              {stateLabels[membership.state]}
            </span>
          </div>
          <p className="summary-label">Membership role</p>
          <p className="summary-value">{roleLabels[membership.role]}</p>
          <p className="summary-detail">Active workspace access</p>
        </article>

        <article className="card summary-card">
          <div className="summary-card-top">
            <span className="summary-icon">
              <Icon name="building" size={21} />
            </span>
            <span className="summary-tag">BPO workspace</span>
          </div>
          <p className="summary-label">Organization</p>
          <p className="summary-value summary-value-organization">{membership.organization.name}</p>
          <p className="summary-detail">Single organization boundary</p>
        </article>

        <article className="card summary-card">
          <div className="summary-card-top">
            <span className="summary-icon summary-icon-navy">
              <Icon name="lock" size={21} />
            </span>
            <span className="summary-tag">Revocable</span>
          </div>
          <p className="summary-label">Session</p>
          <p className="summary-value">Protected</p>
          <p className="summary-detail">Server-managed access</p>
        </article>
      </section>

      <div className="dashboard-layout">
        <div className="dashboard-main">
          <section
            className="card detail-card organization-card"
            aria-labelledby="organization-details-title"
          >
            <div className="card-head">
              <span className="card-icon">
                <Icon name="building" size={21} />
              </span>
              <div>
                <p className="card-kicker">BPO workspace</p>
                <h2 id="organization-details-title">Organization</h2>
              </div>
            </div>
            <dl className="detail-list detail-list-grid">
              <div>
                <dt>Organization name</dt>
                <dd className="detail-value-strong">{membership.organization.name}</dd>
              </div>
              <div>
                <dt>Organization ID</dt>
                <dd>
                  <code className="mono">{membership.organization.id}</code>
                </dd>
              </div>
            </dl>
          </section>

          <section className="card structure-card" aria-labelledby="structure-title">
            <div className="card-head">
              <span className="card-icon">
                <Icon name="layers" size={21} />
              </span>
              <div>
                <p className="card-kicker">Access model</p>
                <h2 id="structure-title">Workspace structure</h2>
              </div>
            </div>
            <p className="structure-intro">
              Everything available in this build follows one clear ownership model, enforced by
              server-side permissions and transactional audit records.
            </p>
            <ul className="dashboard-structure">
              {structureItems.map((item) => (
                <li key={item.title}>
                  <span className="structure-icon" aria-hidden="true">
                    <Icon name={item.icon} size={18} />
                  </span>
                  <div>
                    <strong>{item.title}</strong>
                    <span>{item.body}</span>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        </div>

        <aside className="dashboard-aside" aria-label="Workspace status and next steps">
          <section className="card status-card">
            <p className="eyebrow">At a glance</p>
            <h2>Workspace status</h2>
            <ul className="status-list">
              {statusItems.map((item) => (
                <li key={item.label} data-ready={item.ready}>
                  <span className="status-check" aria-hidden="true">
                    {item.ready ? '✓' : '·'}
                  </span>
                  <div>
                    <strong>{item.label}</strong>
                    <span>{item.detail}</span>
                  </div>
                </li>
              ))}
            </ul>
          </section>

          <section className="card roadmap-card" aria-labelledby="roadmap-title">
            <p className="eyebrow">Step 04 messaging</p>
            <h2 id="roadmap-title">Channels and Inbox are available</h2>
            <p>
              Configure Website Chat or direct Meta WhatsApp Cloud API connections and work
              conversations from the Inbox. Additional channels, templates, campaigns, and
              automation remain out of scope for V1.0.
            </p>
          </section>
        </aside>
      </div>
    </div>
  );
}
