import { PRODUCT_NAME } from '@omicx/shared';
import type { ReactNode } from 'react';
import { useId, useState } from 'react';

export function Brand() {
  return (
    <>
      <span className="brand-mark" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="18" height="18" fill="none">
          <title>OMICX</title>
          <circle cx="12" cy="12" r="8.4" stroke="currentColor" strokeWidth="2.2" />
          <path
            d="m8.4 12.2 2.4 2.4 4.8-5.1"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </span>
      <span className="brand-wordmark">{PRODUCT_NAME}</span>
    </>
  );
}

export function LoadingScreen({ message = 'Loading…' }: { message?: string }) {
  return (
    <div className="loading-state" role="status" aria-live="polite">
      <span className="spinner" aria-hidden="true" />
      <span>{message}</span>
    </div>
  );
}

export function AuthCard({
  eyebrow,
  title,
  description,
  children,
}: {
  eyebrow: string;
  title: string;
  description: string;
  children: ReactNode;
}) {
  return (
    <section className="auth-card" aria-labelledby="auth-title">
      <header className="auth-card-header">
        <p className="eyebrow">{eyebrow}</p>
        <h1 id="auth-title">{title}</h1>
        <p className="auth-description">{description}</p>
      </header>
      <div className="auth-card-body">{children}</div>
    </section>
  );
}

export function FormError({ message }: { message: string | null }) {
  if (message === null) {
    return null;
  }
  return (
    <p className="form-error" role="alert">
      {message}
    </p>
  );
}

export function Notice({
  tone = 'info',
  children,
}: {
  tone?: 'info' | 'success' | 'warning';
  children: ReactNode;
}) {
  return (
    <div className={`notice notice-${tone}`} role="status">
      {children}
    </div>
  );
}

export function FieldError({ id, message }: { id?: string; message: string | null }) {
  if (message === null) {
    return null;
  }
  return (
    <p className="field-error" id={id}>
      {message}
    </p>
  );
}

export function PasswordRequirements({ value }: { value: string }) {
  const length = Array.from(value).length;
  const hasLength = length >= 12 && length <= 128;
  const hasLetterAndNumber = /\p{L}/u.test(value) && /\p{N}/u.test(value);

  return (
    <ul className="password-rules" aria-label="Password requirements">
      <li data-met={hasLength}>12–128 characters</li>
      <li data-met={hasLetterAndNumber}>A letter and a number</li>
    </ul>
  );
}

function EyeIcon({ hidden }: { hidden: boolean }) {
  return (
    <svg viewBox="0 0 24 24" width="18" height="18" fill="none" aria-hidden="true">
      <path
        d="M2.8 12s3.3-6 9.2-6 9.2 6 9.2 6-3.3 6-9.2 6-9.2-6-9.2-6Z"
        stroke="currentColor"
        strokeWidth="1.7"
        strokeLinejoin="round"
      />
      <circle cx="12" cy="12" r="2.7" stroke="currentColor" strokeWidth="1.7" />
      {hidden ? (
        <path
          d="M4.5 4.5 19.5 19.5"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinecap="round"
        />
      ) : null}
    </svg>
  );
}

export function PasswordField({
  label,
  name,
  autoComplete,
  value,
  onChange,
  error,
  hint,
  disabled = false,
}: {
  label: string;
  name: string;
  autoComplete: string;
  value: string;
  onChange: (value: string) => void;
  error: string | null;
  hint?: ReactNode;
  disabled?: boolean;
}) {
  const id = useId();
  const [visible, setVisible] = useState(false);
  const hintId = hint ? `${id}-hint` : null;
  const errorId = error ? `${id}-error` : null;
  const describedBy = [hintId, errorId].filter(Boolean).join(' ') || undefined;
  const labelLower = label.toLowerCase();

  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="password-input">
        <input
          id={id}
          type={visible ? 'text' : 'password'}
          name={name}
          autoComplete={autoComplete}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          aria-invalid={error !== null}
          aria-describedby={describedBy}
          disabled={disabled}
        />
        <button
          className="password-toggle"
          type="button"
          onClick={() => setVisible((current) => !current)}
          aria-label={`${visible ? 'Hide' : 'Show'} ${labelLower}`}
          aria-pressed={visible}
          disabled={disabled}
        >
          <EyeIcon hidden={visible} />
        </button>
      </div>
      {hint ? (
        <div className="field-hint" id={hintId ?? undefined}>
          {hint}
        </div>
      ) : null}
      <FieldError id={errorId ?? undefined} message={error} />
    </div>
  );
}
