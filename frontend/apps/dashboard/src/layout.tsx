import { API_ROUTES, Permission } from '@omicx/api-client';
import { PRODUCT_NAME } from '@omicx/shared';
import { useEffect, useRef, useState } from 'react';
import {
  isRouteErrorResponse,
  Link,
  Navigate,
  Outlet,
  useLocation,
  useNavigate,
  useRouteError,
} from 'react-router';
import { useAuth } from './auth';
import { AuthCard, Brand, LoadingScreen, Notice } from './components';
import { Icon, type IconName } from './icons';
import { NotificationCenter } from './notification-center';
import { RealtimeProvider } from './realtime/RealtimeProvider';
import { describeError } from './validation';
import { WaveBackdrop } from './waves';

const assurances = [
  'Verified accounts with email confirmation',
  'Server-managed sessions with revocable access',
  'Server-authoritative roles, scope, and audit history',
];

interface NavigationItem {
  to: string;
  label: string;
  icon: IconName;
  permission?: Permission;
}

const workspaceNavigation: NavigationItem[] = [
  { to: '/dashboard', label: 'Overview', icon: 'overview' },
  {
    to: '/operations',
    label: 'Operations',
    icon: 'operations',
    permission: Permission.ViewOperations,
  },
  {
    to: '/inbox',
    label: 'Inbox',
    icon: 'mail',
    permission: Permission.ViewInbox,
  },
  {
    to: '/channels',
    label: 'Channels',
    icon: 'layers',
    permission: Permission.ViewChannels,
  },
  {
    to: '/workspace/client-businesses',
    label: 'Client Businesses',
    icon: 'building',
    permission: Permission.ViewClientBusinesses,
  },
  {
    to: '/workspace/teams',
    label: 'Teams',
    icon: 'teams',
    permission: Permission.ViewTeams,
  },
  {
    to: '/workspace/members',
    label: 'Members',
    icon: 'users',
    permission: Permission.ViewMemberships,
  },
  {
    to: '/workspace/invitations',
    label: 'Invitations',
    icon: 'invitations',
    permission: Permission.ViewInvitations,
  },
  {
    to: '/workspace/supervisors',
    label: 'Supervisor assignments',
    icon: 'shield',
    permission: Permission.ViewWorkspace,
  },
  {
    to: '/routing-exceptions',
    label: 'Routing exceptions',
    icon: 'clock',
    permission: Permission.ViewRoutingExceptions,
  },
];

function pageContext(pathname: string): { section: string; title: string } {
  if (pathname === '/operations') {
    return { section: 'Operations', title: 'Supervisor operations' };
  }
  if (pathname.startsWith('/inbox/')) {
    return { section: 'Inbox', title: 'Conversation' };
  }
  if (pathname === '/inbox') {
    return { section: 'Inbox', title: 'Conversations' };
  }
  if (pathname === '/channels') {
    return { section: 'Channels', title: 'Channel Connections' };
  }
  if (pathname === '/routing-exceptions') {
    return { section: 'Operations', title: 'Routing Exceptions' };
  }
  if (pathname.startsWith('/workspace/client-businesses/')) {
    return { section: 'Client Businesses', title: 'Client Business details' };
  }
  if (pathname === '/workspace/client-businesses') {
    return { section: 'Workspace', title: 'Client Businesses' };
  }
  if (pathname.startsWith('/workspace/teams/')) {
    return { section: 'Teams', title: 'Team details' };
  }
  if (pathname === '/workspace/teams') {
    return { section: 'Workspace', title: 'Teams' };
  }
  if (pathname === '/workspace/members') {
    return { section: 'Workspace', title: 'Members' };
  }
  if (pathname === '/workspace/invitations') {
    return { section: 'Workspace', title: 'Invitations' };
  }
  if (pathname === '/workspace/supervisors') {
    return { section: 'Workspace', title: 'Supervisor assignments' };
  }
  return { section: 'Workspace', title: 'Overview' };
}

function isNavigationActive(pathname: string, to: string): boolean {
  if (to === '/dashboard') {
    return pathname === '/dashboard' || pathname === '/workspace';
  }
  return pathname === to || pathname.startsWith(`${to}/`);
}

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

export function AuthLayout({ allowSignOut = false }: { allowSignOut?: boolean } = {}) {
  const { signOut } = useAuth();
  const navigate = useNavigate();
  const [signOutError, setSignOutError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);

  async function handleSignOut() {
    setSignOutError(null);
    setSigningOut(true);
    try {
      await signOut();
      navigate('/login', { replace: true });
    } catch (error) {
      setSignOutError(describeError(error, 'Unable to sign out. Please try again.'));
    } finally {
      setSigningOut(false);
    }
  }

  return (
    <div className="auth-shell">
      <aside className="auth-aside" aria-label="About OMICX">
        <WaveBackdrop variant="dark" className="auth-aside-waves" />
        <div className="auth-aside-inner">
          <Link to="/" className="brand brand-on-dark auth-brand-link" aria-label="OMICX home">
            <Brand tone="reversed" decorative />
          </Link>

          <div className="auth-aside-copy">
            <p className="auth-aside-kicker">Identity &amp; workspace access</p>
            <p className="auth-aside-title">
              A secure front door to your <span>BPO workspace.</span>
            </p>
            <p className="auth-aside-text">
              Confirm who you are, protect every session, and start with a workspace your team can
              trust.
            </p>
          </div>

          <ul className="auth-assurances">
            {assurances.map((assurance) => (
              <li key={assurance}>
                <span className="assurance-check" aria-hidden="true">
                  <Icon name="check" size={14} />
                </span>
                <span>{assurance}</span>
              </li>
            ))}
          </ul>

          <div className="auth-aside-foot">
            <span className="stage-pill">Organization workspace</span>
          </div>
        </div>
      </aside>

      <div className="auth-panel">
        <WaveBackdrop variant="light" className="auth-panel-waves" />
        <div className="auth-panel-top">
          <Link to="/" className="brand auth-mobile-brand" aria-label="OMICX home">
            <Brand decorative />
          </Link>
          <div className="auth-panel-actions">
            {allowSignOut ? (
              <button
                className="button button-quiet auth-signout-button"
                type="button"
                onClick={() => void handleSignOut()}
                disabled={signingOut}
              >
                {signingOut ? 'Signing out…' : 'Sign out'}
              </button>
            ) : null}
            <Link to="/" className="auth-home-link">
              <Icon name="arrow-right" size={15} className="auth-home-icon" />
              Back to home
            </Link>
          </div>
        </div>
        {signOutError !== null ? (
          <p className="auth-signout-error" role="alert">
            {signOutError}
          </p>
        ) : null}
        <main className="auth-main" id="main-content">
          <div className="auth-main-inner">
            <Outlet />
          </div>
        </main>
      </div>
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
  const { state } = useAuth();
  const membershipId =
    state.status === 'authenticated' && state.membership !== null ? state.membership.id : null;
  return (
    <RealtimeProvider membershipId={membershipId}>
      <WorkspaceLayoutInner />
    </RealtimeProvider>
  );
}

function WorkspaceLayoutInner() {
  const { state, signOut } = useAuth();
  const navigate = useNavigate();
  const location = useLocation();
  const [logoutError, setLogoutError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);
  const [navOpen, setNavOpen] = useState(false);
  const account = state.status === 'authenticated' ? state.account : null;
  const membership = state.status === 'authenticated' ? state.membership : null;
  const permissions = state.permissions;
  const initial = account?.email.trim().slice(0, 1).toUpperCase() || 'O';
  const page = pageContext(location.pathname);
  const previousPathname = useRef(location.pathname);

  useEffect(() => {
    if (previousPathname.current !== location.pathname) {
      previousPathname.current = location.pathname;
      setNavOpen(false);
    }
  }, [location.pathname]);

  useEffect(() => {
    if (!navOpen) {
      return;
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        setNavOpen(false);
      }
    }
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [navOpen]);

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
    <div className="workspace-shell" data-nav-open={navOpen}>
      <a className="skip-link" href="#main-content">
        Skip to main content
      </a>

      <aside id="workspace-sidebar" className="workspace-sidebar" aria-label="Workspace sidebar">
        <WaveBackdrop variant="dark" className="sidebar-waves" />
        <div className="sidebar-head">
          <Link
            className="brand brand-on-dark sidebar-brand"
            to="/dashboard"
            aria-label={`${PRODUCT_NAME} dashboard home`}
          >
            <Brand tone="reversed" decorative />
          </Link>
          <p className="sidebar-label">Organization workspace</p>
        </div>

        <nav className="workspace-nav" aria-label="Workspace navigation">
          {workspaceNavigation.map((item) => {
            if (item.permission !== undefined && !permissions.includes(item.permission)) {
              return null;
            }
            const active = isNavigationActive(location.pathname, item.to);
            return (
              <Link
                key={item.to}
                to={item.to}
                className="workspace-nav-link"
                data-active={active}
                aria-current={active ? 'page' : undefined}
              >
                <Icon name={item.icon} size={19} />
                <span>{item.label}</span>
              </Link>
            );
          })}
        </nav>

        <div className="sidebar-foot">
          <p>Identity and workspace access</p>
          <a href={API_ROUTES.openapi} target="_blank" rel="noreferrer">
            API contract
            <Icon name="arrow-right" size={14} />
          </a>
        </div>
      </aside>

      {navOpen ? (
        <button
          className="sidebar-backdrop"
          type="button"
          tabIndex={-1}
          aria-hidden="true"
          onClick={() => setNavOpen(false)}
        />
      ) : null}

      <div className="workspace-frame">
        <header className="topbar">
          <div className="topbar-start">
            <button
              className="nav-toggle"
              type="button"
              aria-expanded={navOpen}
              aria-controls="workspace-sidebar"
              aria-label={navOpen ? 'Close navigation menu' : 'Open navigation menu'}
              onClick={() => setNavOpen((open) => !open)}
            >
              <Icon name={navOpen ? 'close' : 'menu'} size={21} />
            </button>
            <div className="topbar-heading">
              <nav className="breadcrumb" aria-label="Breadcrumb">
                <ol>
                  <li>{page.section}</li>
                  <li aria-current="page">{page.title}</li>
                </ol>
              </nav>
              <p className="topbar-title">{page.title}</p>
            </div>
          </div>

          <div className="topbar-actions">
            <NotificationCenter />

            {membership !== null ? (
              <div className="org-context">
                <span className="org-context-icon" aria-hidden="true">
                  <Icon name="building" size={17} />
                </span>
                <span className="org-context-copy">
                  <span className="org-context-label">Organization</span>
                  <strong>{membership.organization.name}</strong>
                </span>
              </div>
            ) : null}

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

        <main className="app-main" id="main-content">
          <Outlet />
        </main>

        <footer className="footer">
          <span>{PRODUCT_NAME} · Organization workspace</span>
          <a href={API_ROUTES.openapi} target="_blank" rel="noreferrer">
            API contract (OpenAPI)
          </a>
        </footer>
      </div>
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
