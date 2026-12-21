import type { MembershipRole, MembershipState } from '@omicx/api-client';
import { Navigate } from 'react-router';
import { useAuth } from '../auth';
import { LoadingScreen, Notice } from '../components';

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

  return (
    <div className="dashboard-page">
      <section className="dashboard-hero" aria-labelledby="dashboard-title">
        <p className="eyebrow">BPO workspace</p>
        <h1 id="dashboard-title">{membership.organization.name}</h1>
        <p className="lede">
          Your verified account and organization are ready. This milestone covers identity,
          sessions, and the initial owner workspace.
        </p>
      </section>

      <section className="dashboard-grid" aria-label="Organization details">
        <article className="card detail-card">
          <span className="card-index">01</span>
          <h2>Account</h2>
          <dl className="detail-list">
            <div>
              <dt>Email</dt>
              <dd>{account.email}</dd>
            </div>
            <div>
              <dt>Email status</dt>
              <dd>{account.email_verified ? 'Verified' : 'Not verified'}</dd>
            </div>
          </dl>
        </article>

        <article className="card detail-card">
          <span className="card-index">02</span>
          <h2>Membership</h2>
          <dl className="detail-list">
            <div>
              <dt>Role</dt>
              <dd>{roleLabels[membership.role]}</dd>
            </div>
            <div>
              <dt>State</dt>
              <dd>{stateLabels[membership.state]}</dd>
            </div>
            <div>
              <dt>Organization ID</dt>
              <dd className="mono">{membership.organization.id}</dd>
            </div>
          </dl>
        </article>

        <article className="card detail-card">
          <span className="card-index">03</span>
          <h2>Session</h2>
          <p>
            Your session is managed by OMICX with a secure, server-side record. Signing out revokes
            this session on the server.
          </p>
        </article>
      </section>

      <Notice tone="info">
        Inbox, conversation, and workforce tools are planned for later milestones. No sample
        conversations or customer data are loaded here.
      </Notice>
    </div>
  );
}
