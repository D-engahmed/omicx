import { API_ROUTES } from '@omicx/api-client';
import { FOUNDATION_STAGE, PRODUCT_NAME } from '@omicx/shared';
import { useState } from 'react';
import { Link, Outlet, useLocation, useNavigate } from 'react-router';
import { useAuth } from './auth';
import { describeError } from './validation';

export function AppLayout() {
  const { state, signOut } = useAuth();
  const navigate = useNavigate();
  const location = useLocation();
  const [logoutError, setLogoutError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);

  const isDashboardRoute = location.pathname === '/dashboard';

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
    <div className={`app-shell${isDashboardRoute ? ' app-shell-dashboard' : ''}`}>
      <header className="topbar">
        <Link className="brand" to="/">
          {PRODUCT_NAME}
        </Link>
        <div className="topbar-actions">
          <span className="stage-badge">{FOUNDATION_STAGE}</span>
          {state.status === 'authenticated' && state.account !== null ? (
            <div className="account-chip">
              <span className="account-email">{state.account.email}</span>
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
        <span>{FOUNDATION_STAGE}</span>
        <a href={API_ROUTES.openapi}>API contract (OpenAPI)</a>
      </footer>
    </div>
  );
}
