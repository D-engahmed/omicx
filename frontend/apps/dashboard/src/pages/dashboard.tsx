import type { MembershipRole, MembershipState } from '@omicx/api-client';
import { Navigate } from 'react-router';
import { useAuth } from '../auth';
import { LoadingScreen } from '../components';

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

function AccountIcon() {
  return (
    <svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true">
      <circle cx="12" cy="8" r="3.3" stroke="currentColor" strokeWidth="1.8" />
      <path
        d="M5.2 19c.7-3.2 3.4-5 6.8-5s6.1 1.8 6.8 5"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
    </svg>
  );
}

function MembershipIcon() {
  return (
    <svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true">
      <path
        d="M12 3.5 19 6v5.2c0 4.4-2.9 7.7-7 9.3-4.1-1.6-7-4.9-7-9.3V6l7-2.5Z"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
      />
      <path
        d="m8.8 12.2 2.2 2.2 4.2-4.4"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function OrganizationIcon() {
  return (
    <svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true">
      <path
        d="M4.5 20V6.8c0-.7.6-1.3 1.3-1.3h8.4c.7 0 1.3.6 1.3 1.3V20M15.5 10.5h2.7c.7 0 1.3.6 1.3 1.3V20M3 20h18"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
      <path
        d="M8 9h1.2M11.5 9H13M8 12.5h1.2M11.5 12.5H13M8 16h1.2M11.5 16H13"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
    </svg>
  );
}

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
      <section className="dashboard-hero" aria-labelledby="dashboard-title">
        <div className="dashboard-hero-copy">
          <p className="eyebrow">Workspace overview</p>
          <h1 id="dashboard-title">{membership.organization.name}</h1>
          <p className="lede">
            Your verified account, organization, and membership are ready. This workspace is the
            secure starting point for your BPO operation.
          </p>
        </div>
        <div className="hero-badges">
          <span className="status-pill status-pill-success">
            <span className="status-dot" aria-hidden="true" />
            {account.email_verified ? 'Verified account' : 'Verification pending'}
          </span>
          <span className="status-pill">
            <span className="status-dot" aria-hidden="true" />
            Secure session
          </span>
        </div>
      </section>

      <div className="dashboard-layout">
        <section className="dashboard-grid" aria-label="Workspace details">
          <article className="card detail-card">
            <div className="card-head">
              <span className="card-icon">
                <AccountIcon />
              </span>
              <div>
                <p className="card-kicker">Identity</p>
                <h2>Account</h2>
              </div>
            </div>
            <dl className="detail-list">
              <div>
                <dt>Email</dt>
                <dd>{account.email}</dd>
              </div>
              <div>
                <dt>Email status</dt>
                <dd>
                  <span className="value-pill value-pill-success">
                    <span className="status-dot" aria-hidden="true" />
                    {account.email_verified ? 'Verified' : 'Not verified'}
                  </span>
                </dd>
              </div>
            </dl>
          </article>

          <article className="card detail-card">
            <div className="card-head">
              <span className="card-icon">
                <MembershipIcon />
              </span>
              <div>
                <p className="card-kicker">Access</p>
                <h2>Membership</h2>
              </div>
            </div>
            <dl className="detail-list">
              <div>
                <dt>Role</dt>
                <dd>
                  <span className="value-pill">{roleLabels[membership.role]}</span>
                </dd>
              </div>
              <div>
                <dt>State</dt>
                <dd>
                  <span className="value-pill value-pill-success">
                    <span className="status-dot" aria-hidden="true" />
                    {stateLabels[membership.state]}
                  </span>
                </dd>
              </div>
            </dl>
          </article>

          <article className="card detail-card detail-card-wide">
            <div className="card-head">
              <span className="card-icon">
                <OrganizationIcon />
              </span>
              <div>
                <p className="card-kicker">BPO workspace</p>
                <h2>Organization</h2>
              </div>
            </div>
            <dl className="detail-list">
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
          </article>
        </section>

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
            <p className="eyebrow">Next milestones</p>
            <h2 id="roadmap-title">More workspace tools are coming</h2>
            <p>
              Inbox, conversation, and workforce tools are planned for later milestones. No sample
              conversations or customer data are loaded here.
            </p>
          </section>
        </aside>
      </div>
    </div>
  );
}
