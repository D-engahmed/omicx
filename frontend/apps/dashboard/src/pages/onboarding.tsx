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
    <AuthCard
      eyebrow="Organization setup"
      title="Create your BPO organization"
      description="Your verified account is ready. Name the organization your team will use in OMICX."
    >
      <Notice tone="info">
        Signed in as <strong>{state.account?.email}</strong>. You will become the organization
        owner.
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
            maxLength={120}
            disabled={submitting}
          />
          <small>Use 2 to 120 characters. You can refine the workspace later.</small>
          <FieldError message={nameError} />
        </div>
        <button className="button button-primary" type="submit" disabled={submitting}>
          {submitting ? 'Creating organization…' : 'Create organization'}
        </button>
      </form>
    </AuthCard>
  );
}
