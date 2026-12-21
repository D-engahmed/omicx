import { createBrowserRouter, Link, Navigate, Outlet, type RouteObject } from 'react-router';
import { AuthProvider, useAuth } from './auth';
import { AuthCard } from './components';
import {
  AuthLayout,
  BootScreen,
  RequireAuthenticated,
  RouteErrorPage,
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

function HomeRedirect() {
  const { state } = useAuth();
  if (state.status === 'loading') {
    return <BootScreen message="Restoring your session…" />;
  }
  if (state.status === 'anonymous') {
    return <Navigate to="/login" replace />;
  }
  return <Navigate to={state.membership === null ? '/onboarding' : '/dashboard'} replace />;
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
