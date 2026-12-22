import { createBrowserRouter, Link, Navigate, Outlet, type RouteObject } from 'react-router';
import { AuthProvider, useAuth } from './auth';
import { AuthCard } from './components';
import {
  AuthLayout,
  BootScreen,
  RequireAuthenticated,
  RouteErrorPage,
  SessionRecovery,
  WorkspaceLayout,
} from './layout';
import {
  ForgotPasswordPage,
  LoginPage,
  RegisterPage,
  ResetPasswordPage,
  VerifyEmailPage,
} from './pages/auth';
import { DashboardPage } from './pages/dashboard';
import { OnboardingPage } from './pages/onboarding';
import {
  AcceptInvitationPage,
  ClientBusinessDetailPage,
  ClientBusinessesPage,
  InvitationsPage,
  MembersPage,
  SupervisorsPage,
  TeamDetailPage,
  TeamsPage,
} from './pages/workspace';

function HomeRedirect() {
  const { state } = useAuth();
  if (state.status === 'loading') {
    return <BootScreen message="Restoring your session…" />;
  }
  if (state.status === 'unavailable') {
    return (
      <div className="auth-shell">
        <main className="auth-main">
          <div className="auth-main-inner">
            <SessionRecovery />
          </div>
        </main>
      </div>
    );
  }
  if (state.status === 'anonymous') {
    return <Navigate to="/login" replace />;
  }
  return <Navigate to={state.membership === null ? '/onboarding' : '/workspace'} replace />;
}

function NotFoundPage() {
  return (
    <AuthCard
      eyebrow="Not found"
      title="This page does not exist"
      description="The address you opened is not part of the OMICX dashboard."
    >
      <div className="auth-links">
        <Link to="/">Return to your workspace</Link>
      </div>
    </AuthCard>
  );
}

export const appRoutes: RouteObject[] = [
  {
    element: (
      <AuthProvider>
        <Outlet />
      </AuthProvider>
    ),
    errorElement: <RouteErrorPage />,
    children: [
      { path: '/', element: <HomeRedirect /> },
      {
        element: <AuthLayout />,
        children: [
          { path: '/login', element: <LoginPage /> },
          { path: '/register', element: <RegisterPage /> },
          { path: '/verify-email', element: <VerifyEmailPage /> },
          { path: '/forgot-password', element: <ForgotPasswordPage /> },
          { path: '/reset-password', element: <ResetPasswordPage /> },
          { path: '/accept-invitation', element: <AcceptInvitationPage /> },
          { path: '*', element: <NotFoundPage /> },
        ],
      },
      {
        element: <RequireAuthenticated />,
        children: [
          {
            element: <WorkspaceLayout />,
            children: [
              { path: '/onboarding', element: <OnboardingPage /> },
              { path: '/dashboard', element: <DashboardPage /> },
              { path: '/workspace', element: <Navigate to="/dashboard" replace /> },
              {
                path: '/workspace/client-businesses',
                element: <ClientBusinessesPage />,
              },
              {
                path: '/workspace/client-businesses/:clientBusinessId',
                element: <ClientBusinessDetailPage />,
              },
              { path: '/workspace/teams', element: <TeamsPage /> },
              { path: '/workspace/teams/:teamId', element: <TeamDetailPage /> },
              { path: '/workspace/members', element: <MembersPage /> },
              { path: '/workspace/invitations', element: <InvitationsPage /> },
              { path: '/workspace/supervisors', element: <SupervisorsPage /> },
            ],
          },
        ],
      },
    ],
  },
];

export function createDashboardRouter() {
  return createBrowserRouter(appRoutes);
}
