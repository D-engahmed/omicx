import type { ReactNode } from 'react';

export function LoadingScreen({ message = 'Loading…' }: { message?: string }) {
  return (
    <div className="loading-state" role="status">
      <span className="loading-dot" aria-hidden="true" />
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
      <p className="eyebrow">{eyebrow}</p>
      <h1 id="auth-title">{title}</h1>
      <p className="auth-description">{description}</p>
      {children}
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

export function FieldError({ message }: { message: string | null }) {
  if (message === null) {
    return null;
  }
  return <p className="field-error">{message}</p>;
}
