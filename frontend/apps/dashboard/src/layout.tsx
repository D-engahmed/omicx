import { API_ROUTES, Permission } from '@omicx/api-client';
import { FOUNDATION_STAGE, PRODUCT_NAME } from '@omicx/shared';
import { useState } from 'react';
import {
  isRouteErrorResponse,
  Link,
  Navigate,
  Outlet,
  useNavigate,
  useRouteError,
} from 'react-router';
import { useAuth } from './auth';
import { AuthCard, Brand, LoadingScreen, Notice } from './components';
import { describeError } from './validation';

const assurances = [
  'Verified accounts with email confirmation',
  'Server-managed sessions with revocable access',
  'A dedicated BPO workspace with clear ownership',
];

export function BootScreen({ message }: { message: string }) {
  return (
    <div className="boot-screen">
      <div className="brand boot-brand">
        <Brand />
      </div>
      <LoadingScreen message={message} />
    </div>
  );
}

export function AuthLayout() {
  return (
    <div className="auth-shell">
      <aside className="auth-aside" aria-label="About OMICX">
        <div className="auth-aside-inner">
          <div className="brand brand-on-dark">
            <Brand />
          </div>

          <div className="auth-aside-copy">
            <p className="auth-aside-kicker">Identity &amp; workspace access</p>
            <p className="auth-aside-title">A secure front door to your BPO workspace.</p>
            <p className="auth-aside-text">
              Confirm who you are, protect every session, and start with a workspace your team can
              trust.
            </p>
          </div>

          <ul className="auth-assurances">
            {assurances.map((assurance) => (
              <li key={assurance}>
                <span className="assurance-check" aria-hidden="true">
                  ✓
                </span>
                <span>{assurance}</span>
              </li>
            ))}
          </ul>

          <div className="auth-aside-foot">
            <span className="stage-pill">{FOUNDATION_STAGE}</span>
          </div>
        </div>
      </aside>

      <main className="auth-main">
        <div className="auth-main-inner">
          <div className="brand auth-mobile-brand">
            <Brand />
          </div>
          <Outlet />
        </div>
      </main>
    </div>
  );
}

export function SessionRecovery() {
  const { state, refresh } = useAuth();
  const [retrying, setRetrying] = useState(false);

  async function retry() {
    setRetrying(true);
    try {
      await refresh();
    } finally {
      setRetrying(false);
    }
  }

  return (
    <AuthCard
      eyebrow="Session check"
      title="We could not verify your session"
      description="Your session was not signed out. The server is temporarily unavailable, so we kept you on this page instead of sending you to sign in."
    >
      <Notice tone="warning">
        {state.sessionError ?? 'Session restoration is temporarily unavailable. Try again shortly.'}
      </Notice>
      <button
        className="button button-primary"
        type="button"
        onClick={() => void retry()}
        disabled={retrying}
      >
        {retrying ? 'Retrying…' : 'Retry session check'}
      </button>
    </AuthCard>
  );
}

export function RequireAuthenticated() {
  const { state } = useAuth();

  if (state.status === 'loading') {
    return <BootScreen message="Restoring your session…" />;
  }
  if (state.status === 'unavailable') {
    return (
      <div className="boot-screen">
        <div className="brand boot-brand">
          <Brand />
        </div>
        <SessionRecovery />
      </div>
    );
  }
  if (state.status === 'anonymous') {
    return <Navigate to="/login" replace />;
  }
  return <Outlet />;
}

export function WorkspaceLayout() {
  const { state, signOut } = useAuth();
  const navigate = useNavigate();
  const [logoutError, setLogoutError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);
  const account = state.status === 'authenticated' ? state.account : null;
  const permissions = state.permissions;
  const initial = account?.email.trim().slice(0, 1).toUpperCase() || 'O';

  async function handleSignOut() {
    setLogoutError(null);
    setSigningOut(true);
    try {
      await signOut();
      navigate('/login', { replace: true });
    } catch (error) {
      setLogoutError(describeError(error, 'Unable to sign out. Please try again.'));
    } finally {
      setSigningOut(false);
    }
  }

  return (
    <div className="workspace-shell">
      <header className="topbar">
        <Link className="brand" to="/" aria-label={`${PRODUCT_NAME} dashboard home`}>
          <Brand />
        </Link>
        <nav className="workspace-nav" aria-label="Workspace navigation">
          <Link to="/dashboard">Overview</Link>
          {permissions.includes(Permission.ViewClientBusinesses) ? (
            <Link to="/workspace/client-businesses">Client Businesses</Link>
          ) : null}
          {permissions.includes(Permission.ViewTeams) ? (
            <Link to="/workspace/teams">Teams</Link>
          ) : null}
          {permissions.includes(Permission.ViewMemberships) ? (
            <Link to="/workspace/members">Members</Link>
          ) : null}
          {permissions.includes(Permission.ViewInvitations) ? (
            <Link to="/workspace/invitations">Invitations</Link>
          ) : null}
          {permissions.includes(Permission.ViewWorkspace) ? (
            <Link to="/workspace/supervisors">Supervisors</Link>
          ) : null}
        </nav>
        <div className="topbar-actions">
          <span className="stage-badge">{FOUNDATION_STAGE}</span>
          {account !== null ? (
            <div className="account-chip">
              <span className="avatar" aria-hidden="true">
                {initial}
              </span>
              <span className="account-email">{account.email}</span>
              <button
                className="button button-quiet"
                type="button"
                onClick={() => void handleSignOut()}
                disabled={signingOut}
              >
                {signingOut ? 'Signing out…' : 'Sign out'}
              </button>
            </div>
          ) : null}
        </div>
      </header>

      {state.sessionError !== null ? (
        <p className="session-banner" role="alert">
          {state.sessionError}
        </p>
      ) : null}
      {logoutError !== null ? (
        <p className="session-banner" role="alert">
          {logoutError}
        </p>
      ) : null}

      <main className="app-main">
        <Outlet />
      </main>

      <footer className="footer">
        <span>
          {PRODUCT_NAME} · {FOUNDATION_STAGE}
        </span>
        <a href={API_ROUTES.openapi} target="_blank" rel="noreferrer">
          API contract (OpenAPI)
        </a>
      </footer>
    </div>
  );
}

export function RouteErrorPage() {
  const error = useRouteError();
  const notFound = isRouteErrorResponse(error) && error.status === 404;

  return (
    <div className="boot-screen">
      <div className="brand boot-brand">
        <Brand />
      </div>
      <AuthCard
        eyebrow={notFound ? 'Not found' : 'Unexpected error'}
        title={notFound ? 'This page does not exist' : 'We could not open this page'}
        description={
          notFound
            ? 'The address you opened is not part of the OMICX dashboard.'
            : 'Something interrupted this page. Return to the workspace and try again.'
        }
      >
        <div className="auth-links">
          <Link to="/">Return to your workspace</Link>
        </div>
      </AuthCard>
    </div>
  );
}
