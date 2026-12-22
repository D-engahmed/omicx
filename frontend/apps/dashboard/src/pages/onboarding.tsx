import type { FormEvent } from 'react';
import { useState } from 'react';
import { Navigate, useNavigate } from 'react-router';
import { ApiClientError, createOrganization } from '../api';
import { useAuth } from '../auth';
import { AuthCard, FieldError, FormError, LoadingScreen, Notice } from '../components';
import { describeError, validateOrganizationName } from '../validation';

export function OnboardingPage() {
  const { state, refresh, setMembership } = useAuth();
  const navigate = useNavigate();
  const [name, setName] = useState('');
  const [nameError, setNameError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  if (state.status === 'loading') {
    return <LoadingScreen message="Preparing your account…" />;
  }
  if (state.status === 'anonymous') {
    return <Navigate to="/login" replace />;
  }
  if (state.membership !== null) {
    return <Navigate to="/dashboard" replace />;
  }

  const account = state.account;
  const initial = account?.email.trim().slice(0, 1).toUpperCase() || 'O';

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFormError(null);
    const nextNameError = validateOrganizationName(name);
    setNameError(nextNameError);
    if (nextNameError !== null) {
      return;
    }

    setSubmitting(true);
    try {
      const result = await createOrganization({ name: name.trim() });
      setMembership(result.membership);
      await refresh();
      navigate('/dashboard', { replace: true });
    } catch (error) {
      if (error instanceof ApiClientError && error.code === 'organization_exists') {
        await refresh();
        navigate('/dashboard', { replace: true });
        return;
      }
      setFormError(
        describeError(error, 'We could not create your organization. Please try again.'),
      );
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="onboarding-page">
      <AuthCard
        eyebrow="Organization setup"
        title="Create your BPO organization"
        description="Your verified account is ready. Name the organization your team will use in OMICX."
      >
        <ol className="onboarding-progress" aria-label="Workspace setup progress">
          <li className="progress-step" data-state="complete">
            <span className="progress-index" aria-hidden="true">
              ✓
            </span>
            <span>Account</span>
          </li>
          <li className="progress-step" data-state="current" aria-current="step">
            <span className="progress-index" aria-hidden="true">
              2
            </span>
            <span>Organization</span>
          </li>
          <li className="progress-step">
            <span className="progress-index" aria-hidden="true">
              3
            </span>
            <span>Workspace</span>
          </li>
        </ol>

        <div className="identity-summary">
          <span className="avatar avatar-large" aria-hidden="true">
            {initial}
          </span>
          <div className="identity-summary-copy">
            <span>Signed in as</span>
            <strong>{account?.email}</strong>
          </div>
          <span className="value-pill value-pill-success">Owner</span>
        </div>

        <Notice tone="info">
          Your account is verified. Creating this organization also makes you its owner.
        </Notice>

        <form className="form" onSubmit={(event) => void handleSubmit(event)} noValidate>
          <FormError message={formError} />
          <div className="field">
            <label htmlFor="organization-name">Organization name</label>
            <input
              id="organization-name"
              type="text"
              name="organizationName"
              autoComplete="organization"
              value={name}
              onChange={(event) => setName(event.target.value)}
              aria-invalid={nameError !== null}
              aria-describedby={
                nameError !== null
                  ? 'organization-name-hint organization-name-error'
                  : 'organization-name-hint'
              }
              maxLength={120}
              disabled={submitting}
            />
            <small id="organization-name-hint">
              Choose a name your team will recognize. Use 2 to 120 characters.
            </small>
            <FieldError id="organization-name-error" message={nameError} />
          </div>
          <button className="button button-primary" type="submit" disabled={submitting}>
            {submitting ? 'Creating organization…' : 'Create organization'}
          </button>
        </form>
      </AuthCard>
    </div>
  );
}
