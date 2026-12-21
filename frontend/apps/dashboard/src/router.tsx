import { createBrowserRouter, Link, Navigate, type RouteObject } from 'react-router';
import { AuthProvider, useAuth } from './auth';
import { AuthCard, LoadingScreen } from './components';
import { AppLayout } from './layout';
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
    return <LoadingScreen message="Restoring your session…" />;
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
        <AppLayout />
      </AuthProvider>
    ),
    children: [
      { path: '/', element: <HomeRedirect /> },
      { path: '/login', element: <LoginPage /> },
      { path: '/register', element: <RegisterPage /> },
      { path: '/verify-email', element: <VerifyEmailPage /> },
      { path: '/forgot-password', element: <ForgotPasswordPage /> },
      { path: '/reset-password', element: <ResetPasswordPage /> },
      { path: '/onboarding', element: <OnboardingPage /> },
      { path: '/dashboard', element: <DashboardPage /> },
      { path: '*', element: <NotFoundPage /> },
    ],
  },
];

export function createDashboardRouter() {
  return createBrowserRouter(appRoutes);
}
