import type { FormEvent } from 'react';
import { useEffect, useRef, useState } from 'react';
import { Link, Navigate, useLocation, useNavigate } from 'react-router';
import {
  ApiClientError,
  forgotPassword,
  registerAccount,
  resendVerification,
  resetPassword,
  verifyEmail,
} from '../api';
import { useAuth } from '../auth';
import {
  AuthCard,
  FieldError,
  FormError,
  LoadingScreen,
  Notice,
  PasswordField,
  PasswordRequirements,
} from '../components';
import { SessionRecovery } from '../layout';
import { describeError, validateEmail, validatePassword } from '../validation';

/**
 * Captures a token from the initial query string once and removes it from the
 * visible URL and browser history with replace navigation (no reload).
 * The token is kept only in component state so React StrictMode re-runs do not
 * lose it or cause duplicate consumption.
 */
export function useUrlToken(): string {
  const location = useLocation();
  const navigate = useNavigate();
  const [token] = useState(() => new URLSearchParams(location.search).get('token')?.trim() ?? '');
  const cleaned = useRef(false);

  useEffect(() => {
    if (cleaned.current || location.search === '') {
      return;
    }
    cleaned.current = true;
    navigate({ pathname: location.pathname, search: '' }, { replace: true });
  }, [location.pathname, location.search, navigate]);

  return token;
}

function AuthenticatedRedirect() {
  const { state } = useAuth();
  return <Navigate to={state.membership === null ? '/onboarding' : '/dashboard'} replace />;
}

export function LoginPage() {
  const { state, signIn } = useAuth();
  const navigate = useNavigate();
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [emailError, setEmailError] = useState<string | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  if (state.status === 'loading') {
    return <LoadingScreen message="Restoring your session…" />;
  }
  if (state.status === 'unavailable') {
    return <SessionRecovery />;
  }
  if (state.status === 'authenticated') {
    return <AuthenticatedRedirect />;
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFormError(null);
    const nextEmailError = validateEmail(email);
    const nextPasswordError = password.length === 0 ? 'Enter your password.' : null;
    setEmailError(nextEmailError);
    setPasswordError(nextPasswordError);
    if (nextEmailError !== null || nextPasswordError !== null) {
      return;
    }

    setSubmitting(true);
    try {
      const nextState = await signIn(email.trim(), password);
      navigate(nextState.membership === null ? '/onboarding' : '/dashboard', {
        replace: true,
      });
    } catch (error) {
      setFormError(
        error instanceof ApiClientError && error.code === 'invalid_credentials'
          ? 'We could not sign you in. Check your email and password, or verify your email address.'
          : describeError(error, 'We could not sign you in. Check your details and try again.'),
      );
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <AuthCard
      eyebrow="Welcome back"
      title="Sign in"
      description="Access your OMICX BPO workspace with your verified account."
    >
      <form className="form" onSubmit={(event) => void handleSubmit(event)} noValidate>
        <FormError message={formError} />
        <div className="field">
          <label htmlFor="login-email">Email address</label>
          <input
            id="login-email"
            type="email"
            name="email"
            autoComplete="email"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            aria-invalid={emailError !== null}
            aria-describedby={emailError !== null ? 'login-email-error' : undefined}
            disabled={submitting}
          />
          <FieldError id="login-email-error" message={emailError} />
        </div>
        <PasswordField
          label="Password"
          name="password"
          autoComplete="current-password"
          value={password}
          onChange={setPassword}
          error={passwordError}
          disabled={submitting}
        />
        <button className="button button-primary" type="submit" disabled={submitting}>
          {submitting ? 'Signing in…' : 'Sign in'}
        </button>
      </form>

      <div className="auth-links">
        <Link to="/forgot-password">Forgot your password?</Link>
        <span>
          New to OMICX? <Link to="/register">Create an account</Link>
        </span>
      </div>
    </AuthCard>
  );
}

export function RegisterPage() {
  const { state } = useAuth();
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [emailError, setEmailError] = useState<string | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [submittedEmail, setSubmittedEmail] = useState<string | null>(null);
  const [resendStatus, setResendStatus] = useState<'idle' | 'sending' | 'sent' | 'error'>('idle');

  if (state.status === 'loading') {
    return <LoadingScreen message="Checking your session…" />;
  }
  if (state.status === 'unavailable') {
    return <SessionRecovery />;
  }
  if (state.status === 'authenticated') {
    return <AuthenticatedRedirect />;
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFormError(null);
    const nextEmailError = validateEmail(email);
    const nextPasswordError = validatePassword(password);
    const nextConfirmError = confirmPassword === password ? null : 'The passwords do not match.';
    setEmailError(nextEmailError);
    setPasswordError(nextPasswordError);
    setConfirmError(nextConfirmError);
    if (nextEmailError !== null || nextPasswordError !== null || nextConfirmError !== null) {
      return;
    }

    setSubmitting(true);
    try {
      await registerAccount({ email: email.trim(), password });
      setSubmittedEmail(email.trim());
      setResendStatus('idle');
    } catch (error) {
      setFormError(describeError(error, 'We could not create your account. Please try again.'));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleResend() {
    if (submittedEmail === null) {
      return;
    }
    setResendStatus('sending');
    try {
      await resendVerification({ email: submittedEmail });
      setResendStatus('sent');
    } catch {
      setResendStatus('error');
    }
  }

  if (submittedEmail !== null) {
    return (
      <AuthCard
        eyebrow="One more step"
        title="Check your inbox"
        description="We sent a verification link to the address below. Open it to activate your OMICX account."
      >
        <Notice tone="success">
          <strong>{submittedEmail}</strong>
        </Notice>
        <p className="auth-description">
          The link expires in 24 hours. If you do not see the message, check your spam folder or
          request a new link.
        </p>
        <button
          className="button button-secondary"
          type="button"
          onClick={() => void handleResend()}
          disabled={resendStatus === 'sending'}
        >
          {resendStatus === 'sending' ? 'Sending…' : 'Resend verification email'}
        </button>
        {resendStatus === 'sent' ? (
          <Notice tone="success">A new verification email has been sent.</Notice>
        ) : null}
        {resendStatus === 'error' ? (
          <Notice tone="warning">
            We could not resend the email. Wait a moment and try again.
          </Notice>
        ) : null}
        <div className="auth-links">
          <Link to="/login">Back to sign in</Link>
        </div>
      </AuthCard>
    );
  }

  return (
    <AuthCard
      eyebrow="Create your account"
      title="Start with OMICX"
      description="Create a verified account. Your organization is created after you sign in."
    >
      <form className="form" onSubmit={(event) => void handleSubmit(event)} noValidate>
        <FormError message={formError} />
        <div className="field">
          <label htmlFor="register-email">Email address</label>
          <input
            id="register-email"
            type="email"
            name="email"
            autoComplete="email"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            aria-invalid={emailError !== null}
            aria-describedby={emailError !== null ? 'register-email-error' : undefined}
            disabled={submitting}
          />
          <FieldError id="register-email-error" message={emailError} />
        </div>
        <PasswordField
          label="Password"
          name="password"
          autoComplete="new-password"
          value={password}
          onChange={setPassword}
          error={passwordError}
          hint={<PasswordRequirements value={password} />}
          disabled={submitting}
        />
        <PasswordField
          label="Confirm password"
          name="confirmPassword"
          autoComplete="new-password"
          value={confirmPassword}
          onChange={setConfirmPassword}
          error={confirmError}
          disabled={submitting}
        />
        <button className="button button-primary" type="submit" disabled={submitting}>
          {submitting ? 'Creating account…' : 'Create account'}
        </button>
      </form>
      <div className="auth-links">
        <span>
          Already have an account? <Link to="/login">Sign in</Link>
        </span>
      </div>
    </AuthCard>
  );
}

export function VerifyEmailPage() {
  const token = useUrlToken();
  const [status, setStatus] = useState<'loading' | 'success' | 'error'>('loading');
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const startedToken = useRef<string | null>(null);

  useEffect(() => {
    if (startedToken.current === token) {
      return;
    }
    startedToken.current = token;

    if (token.length === 0) {
      setStatus('error');
      setErrorMessage('This verification link is missing its token. Request a new email.');
      return;
    }

    void verifyEmail({ token })
      .then(() => {
        setStatus('success');
      })
      .catch((error: unknown) => {
        setStatus('error');
        setErrorMessage(describeError(error, 'This verification link is invalid or has expired.'));
      });
  }, [token]);

  return (
    <AuthCard
      eyebrow="Email verification"
      title="Verify your email"
      description="We are confirming the link from your inbox before you sign in."
    >
      {status === 'loading' ? <LoadingScreen message="Verifying your email…" /> : null}
      {status === 'success' ? (
        <>
          <Notice tone="success">Your email address is verified. You can sign in now.</Notice>
          <div className="auth-links">
            <Link to="/login">Continue to sign in</Link>
          </div>
        </>
      ) : null}
      {status === 'error' ? (
        <>
          <Notice tone="warning">{errorMessage}</Notice>
          <div className="auth-links">
            <Link to="/register">Create an account</Link>
            <Link to="/login">Back to sign in</Link>
          </div>
        </>
      ) : null}
    </AuthCard>
  );
}

export function ForgotPasswordPage() {
  const { state } = useAuth();
  const [email, setEmail] = useState('');
  const [emailError, setEmailError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [sent, setSent] = useState(false);

  if (state.status === 'loading') {
    return <LoadingScreen message="Checking your session…" />;
  }
  if (state.status === 'unavailable') {
    return <SessionRecovery />;
  }
  if (state.status === 'authenticated') {
    return <AuthenticatedRedirect />;
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFormError(null);
    const nextEmailError = validateEmail(email);
    setEmailError(nextEmailError);
    if (nextEmailError !== null) {
      return;
    }

    setSubmitting(true);
    try {
      await forgotPassword({ email: email.trim() });
      setSent(true);
    } catch (error) {
      setFormError(describeError(error, 'We could not start password recovery. Please try again.'));
    } finally {
      setSubmitting(false);
    }
  }

  if (sent) {
    return (
      <AuthCard
        eyebrow="Password recovery"
        title="Check your inbox"
        description="If an account exists for that address, a password reset link is on its way."
      >
        <Notice tone="info">
          The link expires in 30 minutes. You can request another link if needed.
        </Notice>
        <div className="auth-links">
          <Link to="/login">Back to sign in</Link>
        </div>
      </AuthCard>
    );
  }

  return (
    <AuthCard
      eyebrow="Password recovery"
      title="Reset your password"
      description="Enter your account email and we will send a secure reset link."
    >
      <form className="form" onSubmit={(event) => void handleSubmit(event)} noValidate>
        <FormError message={formError} />
        <div className="field">
          <label htmlFor="forgot-email">Email address</label>
          <input
            id="forgot-email"
            type="email"
            name="email"
            autoComplete="email"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            aria-invalid={emailError !== null}
            aria-describedby={emailError !== null ? 'forgot-email-error' : undefined}
            disabled={submitting}
          />
          <FieldError id="forgot-email-error" message={emailError} />
        </div>
        <button className="button button-primary" type="submit" disabled={submitting}>
          {submitting ? 'Sending…' : 'Send reset link'}
        </button>
      </form>
      <div className="auth-links">
        <Link to="/login">Back to sign in</Link>
      </div>
    </AuthCard>
  );
}

export function ResetPasswordPage() {
  const token = useUrlToken();
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [complete, setComplete] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFormError(null);
    const nextPasswordError = validatePassword(password);
    const nextConfirmError = confirmPassword === password ? null : 'The passwords do not match.';
    setPasswordError(nextPasswordError);
    setConfirmError(nextConfirmError);
    if (nextPasswordError !== null || nextConfirmError !== null) {
      return;
    }
    if (token.length === 0) {
      setFormError('This reset link is missing its token. Request a new email.');
      return;
    }

    setSubmitting(true);
    try {
      await resetPassword({ token, new_password: password });
      setComplete(true);
    } catch (error) {
      setFormError(
        describeError(error, 'This reset link is invalid or has expired. Request a new email.'),
      );
    } finally {
      setSubmitting(false);
    }
  }

  if (complete) {
    return (
      <AuthCard
        eyebrow="Password updated"
        title="Your password is ready"
        description="For your security, all existing sessions were signed out."
      >
        <Notice tone="success">Sign in with your new password to continue.</Notice>
        <div className="auth-links">
          <Link to="/login">Continue to sign in</Link>
        </div>
      </AuthCard>
    );
  }

  return (
    <AuthCard
      eyebrow="Password recovery"
      title="Choose a new password"
      description="Use at least 12 characters, including one letter and one number."
    >
      <form className="form" onSubmit={(event) => void handleSubmit(event)} noValidate>
        <FormError message={formError} />
        {token.length === 0 ? (
          <Notice tone="warning">
            This reset link is missing its token. Request a new email from the sign-in page.
          </Notice>
        ) : null}
        <PasswordField
          label="New password"
          name="newPassword"
          autoComplete="new-password"
          value={password}
          onChange={setPassword}
          error={passwordError}
          hint={<PasswordRequirements value={password} />}
          disabled={submitting || token.length === 0}
        />
        <PasswordField
          label="Confirm new password"
          name="confirmPassword"
          autoComplete="new-password"
          value={confirmPassword}
          onChange={setConfirmPassword}
          error={confirmError}
          disabled={submitting || token.length === 0}
        />
        <button
          className="button button-primary"
          type="submit"
          disabled={submitting || token.length === 0}
        >
          {submitting ? 'Updating password…' : 'Update password'}
        </button>
      </form>
      <div className="auth-links">
        <Link to="/login">Back to sign in</Link>
      </div>
    </AuthCard>
  );
}
