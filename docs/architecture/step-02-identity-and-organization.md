# Step 02: Identity, Sessions, and BPO Organization Bootstrap

This document describes the Step 02 implementation on top of the Step 01 foundation. It covers User Accounts, email verification, password recovery, server-managed sessions, the database security model, and atomic creation of a BPO Organization with its initial Owner Membership.

## Scope

Implemented:

- Public email + password registration.
- Mandatory email verification with single-use, hashed tokens.
- Login, logout, session restoration, idle expiry, absolute expiry, and independent session revocation.
- Password recovery with single-use, hashed reset tokens and session revocation after reset.
- Atomic creation of one BPO Organization plus the creating User Account's `owner` / `active` Membership.
- A real English-only dashboard flow for all of the above.
- Redis-backed rate limiting for every sensitive authentication and recovery action.
- A provider-neutral email abstraction with an SMTP implementation and a local Mailpit development target.

Not implemented in Step 02:

- Invitations, member management, role changes, suspension/removal administration screens, email changes, SSO, MFA, passkeys, or magic links.
- Client Businesses, Teams, Channel Connections, Customers, Visitors, Conversations, or messaging.
- Production deployment packaging or a selected production email provider.

Invitations and member administration are later milestones. ADR-0001 already defines the one-occupying-Membership rule, and ADR-0008 records the stack and modular-monolith architecture, so Step 02 does not require a new architecture decision record.

## Runtime roles and tenant isolation

Two PostgreSQL roles are used:

| Role | Purpose | Privileges |
| --- | --- | --- |
| `omicx` | Migration and schema owner. Used by `omicx-migrate` through `MIGRATION_DATABASE_URL` and by integration-test setup. | Owns tables and security-definer functions. Never used by API or Worker request handling. |
| `omicx_app` | Runtime API/Worker role through `DATABASE_URL`. | `NOBYPASSRLS`, no schema ownership, narrow column-level table grants, and execute grants only on the required security-definer functions. |

The local Compose PostgreSQL container provisions `omicx_app` from `infrastructure/docker/postgres/init/001_app_role.sql` when its data volume is initialized. CI runs the same script before tests. Existing local volumes from Step 01 do not rerun init scripts, so developers must run the provisioning command documented in the local-development guide or recreate only the OMICX volume.

The runtime role has:

- `SELECT` on non-secret account columns, but no direct read of `password_hash`.
- `INSERT` on `user_accounts` limited to `id`, `email`, `normalized_email`, and `password_hash`; it cannot directly set `email_verified_at`.
- `SELECT` on non-secret token/session metadata, but no direct read of `token_hash`.
- No direct `INSERT`/`UPDATE` on Organizations or Memberships.
- No direct session `UPDATE` or `DELETE`; revocation and validation go through security-definer functions.

All five identity/organization tables have row-level security enabled. Tenant context is set transaction-locally:

```sql
SELECT set_config('app.user_account_id', $1, true);
```

The `true` scope clears the setting when the transaction ends, so pooled connections cannot retain a previous user's context. The application never trusts a browser-supplied User Account, Organization, Membership, role, or state for authorization.

## Data model

### `user_accounts`

- Globally unique `normalized_email`.
- `email` preserves the address as entered after trimming; `normalized_email` is ASCII-lowercased without Gmail-specific dot or plus rewriting.
- `password_hash` is an Argon2id hash.
- `email_verified_at` is nullable and is changed only by verification or administrative database work, never by the runtime role directly.

### `auth_tokens`

- One row per verification or password-reset token.
- Only a SHA-256 base64url hash is stored; the raw token exists only in the email link and request body.
- Purpose is constrained to `email_verification` or `password_reset`.
- A partial unique index permits at most one unconsumed token per account and purpose.
- Resend and recovery operations take a transaction-scoped advisory lock keyed by account and purpose before deleting the previous active token and inserting a new one. This prevents concurrent requests from leaving two active tokens.
- Consumption is a single SQL update that requires the token to be unconsumed and unexpired, then marks it consumed.

Verification tokens expire after 24 hours. Password-reset tokens expire after 30 minutes.

### `sessions`

- Opaque 256-bit session tokens generated from the operating system CSPRNG.
- Only the SHA-256 base64url hash is persisted.
- Each login creates an independent session row; logging out one browser does not revoke other sessions.
- `last_activity_at` is updated atomically only when validation succeeds.
- Validation requires a non-revoked session, absolute expiry in the future, idle activity within the configured idle timeout, a verified User Account, and no suspended Membership.
- A database trigger revokes all active sessions whenever a Membership changes to `suspended` or `removed`.

### `organizations` and `organization_memberships`

- Membership roles are `owner`, `administrator`, `supervisor`, and `support_agent`.
- Membership states are `active`, `suspended`, and `removed`.
- A partial unique index on `organization_memberships (user_account_id) WHERE state IN ('active', 'suspended')` enforces at most one occupying Membership per User Account. A `removed` Membership releases the slot.
- Organizations and Memberships have no runtime-role write grants. Creation goes through `create_organization_with_owner`.

## Authentication and recovery flows

### Registration

1. Apply the Redis source limit, and the normalized-email account limit when the email parses.
2. Normalize and validate the email and password.
3. Hash the password with Argon2id off the async runtime using `spawn_blocking`.
4. In one transaction, insert the User Account and a hashed verification token.
5. Commit, then send the verification email.
6. Return a generic `202` response whether the address was new, already registered, or the email delivery failed.

The generic response avoids account enumeration. A duplicate registration rolls back its transaction and does not invalidate the existing account or token.

### Email verification

1. Apply the source rate limit.
2. Reject an empty or overlong token before hashing.
3. Call `auth_consume_email_verification`, which consumes the token and sets `email_verified_at` in one transaction.
4. Return success once; reuse or expiry returns a generic invalid-token error.

### Login

1. Normalize the email when possible and apply source and account rate limits.
2. Reject passwords over 512 bytes before hashing.
3. For an unknown or malformed email, verify against a precomputed dummy Argon2id hash to reduce timing differences.
4. Verify the stored Argon2id hash off the async runtime.
5. Reject unverified accounts, suspended Memberships, and any unexpected occupying Membership state with the same generic invalid-credentials response.
6. Create an independent session row and set the cookie.

### Session validation and logout

Protected endpoints validate the cookie token by hashing it and calling `auth_validate_session`. The database atomically checks absolute expiry, idle expiry, revocation, verification, and suspension before returning the session and User Account IDs. `/api/v1/me` loads the account and occupying Membership through RLS-scoped queries.

Logout hashes the presented token, revokes that session through a security-definer function, and always clears the cookie. Repeating logout is safe.

### Password recovery

1. Apply source and normalized-email account rate limits.
2. Always return a generic `202` response, including for unknown, unverified, or invalid addresses.
3. For an eligible verified account, replace any active reset token with a new 30-minute token and send the email.
4. Reset validates the password policy, hashes the new password off the async runtime, consumes the token, updates the password hash, and revokes every active session in one transaction.

## Session cookie

The cookie is fixed as:

```text
__Host-omicx_session=<opaque-token>; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=<absolute-timeout>
```

- `__Host-` requires `Secure`, `Path=/`, and no `Domain` attribute.
- `HttpOnly` keeps the token inaccessible to JavaScript.
- `SameSite=Lax` limits cross-site sending.
- The cookie's `Max-Age` matches the server-side absolute expiry.
- Logout and other clearing responses use the same security attributes with `Max-Age=0`.
- Local development therefore serves the dashboard over HTTPS. The Vite development certificate is self-signed and must be accepted by the browser. Cookie security is not weakened for local development.

## Request protections

- All unsafe `/api/v1/` requests require an exact `Origin` header from the configured allowlist. Missing or untrusted origins receive `403`.
- CORS remains non-credentialed. Browser authentication works through the same-origin Vite proxy rather than credentialed cross-origin requests.
- The API sends `Cache-Control: no-store`, `Content-Security-Policy`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and a restrictive permissions policy.
- Request logs contain method, path, status, latency, request ID, and correlation ID only. Query strings, headers, bodies, passwords, tokens, and SMTP credentials are not logged.

## Rate limiting and Redis failure behavior

Sensitive actions use atomic Redis Lua operations (`INCR` plus first-write `EXPIRE`). Keys contain SHA-256 hashes of source/account identifiers rather than raw emails or IP addresses:

```text
omicx:ratelimit:{action}:{source|account}:{sha256}
```

| Action | Source limit | Account limit |
| --- | --- | --- |
| Register | 60 / hour | 10 / hour |
| Login | 120 / 15 minutes | 20 / 15 minutes |
| Verify email | 120 / 15 minutes | — |
| Resend verification | 60 / hour | 5 / hour |
| Forgot password | 60 / hour | 5 / hour |
| Reset password | 60 / 15 minutes | — |

Redis is not an authoritative data store, but it is required for these security controls. When Redis is unavailable or times out, sensitive endpoints fail closed with a generic `503`; they do not bypass the limit. Malformed JSON payloads still consume the source budget and also fail closed. `/health/ready` continues to report `cache: "degraded"` without taking the API process down, and non-sensitive health behavior remains available.

## Email delivery

`EmailSender` is a provider-neutral async trait. The production implementation is `SmtpEmailSender` backed by `lettre`; tests use a capturing implementation and never send network email.

Development defaults:

```text
EMAIL_SMTP_URL=smtp://127.0.0.1:1025
EMAIL_FROM=OMICX <no-reply@omicx.local>
```

The local Compose stack includes Mailpit:

- SMTP: `127.0.0.1:1025`
- Web UI: `http://127.0.0.1:8025`

Production startup fails if `EMAIL_SMTP_URL` or `EMAIL_FROM` is missing, if SMTP does not use implicit TLS (`smtps://`) or STARTTLS with `tls=required`, or if other required production identity/session configuration is absent. Email bodies and logs never include a password. Verification and reset links contain the one-time token, so request paths are logged without query strings.

## Organization bootstrap

`POST /api/v1/organizations` requires:

- A valid session cookie.
- A verified User Account.
- No occupying (`active` or `suspended`) Membership.

The request body contains only a name. Owner identity, Membership ID, role, and state are not accepted from the browser.

The handler validates and trims the name, begins a transaction with the authenticated User Account context, and calls `create_organization_with_owner(name)`. The security-definer function:

1. Derives the User Account from `app_current_user_id()`.
2. Rechecks verification and the absence of an occupying Membership.
3. Inserts the Organization and an `owner` / `active` Membership.
4. Returns the created IDs and names.

The partial unique index is the final concurrency authority. If two requests race, one transaction commits and the other rolls back both its Organization and Membership inserts, so no orphan Organization is left behind. Duplicate/injected request fields are rejected with `400`; an existing occupying Membership maps to `409 organization_exists`.

## API and generated contract

Step 02 adds these paths:

| Method | Path | Purpose |
| --- | --- | --- |
| `POST` | `/api/v1/auth/register` | Register and send verification email |
| `POST` | `/api/v1/auth/verify-email` | Consume a verification token |
| `POST` | `/api/v1/auth/resend-verification` | Replace and resend a verification token |
| `POST` | `/api/v1/auth/login` | Authenticate and set the session cookie |
| `POST` | `/api/v1/auth/logout` | Revoke the current session and clear the cookie |
| `GET` | `/api/v1/me` | Return the authenticated account and occupying Membership |
| `POST` | `/api/v1/auth/password/forgot` | Start password recovery |
| `POST` | `/api/v1/auth/password/reset` | Consume a reset token and replace the password |
| `POST` | `/api/v1/organizations` | Create the initial Organization and Owner Membership |

The OpenAPI document is generated from the Rust handlers and schemas. It adds a `cookieAuth` API-key-in-cookie security scheme named `__Host-omicx_session`. The committed contract is `contracts/openapi/openapi.json`; TypeScript client types are generated from it into `frontend/packages/api-client/src/generated/api.ts`. CI fails on drift in either generated artifact.

## Dashboard behavior

The dashboard is English-only and uses no fake business data. Routes:

- `/` — restore the session and route to sign-in, onboarding, or dashboard.
- `/login` — real credential login and session creation.
- `/register` — real registration, check-your-inbox state, and resend.
- `/verify-email` — consume the link token exactly once, including under React StrictMode.
- `/forgot-password` — request a generic recovery email.
- `/reset-password` — set a new password from the link token.
- `/onboarding` — create the initial BPO Organization.
- `/dashboard` — display the real account, organization, Membership role/state, and session explanation.

The Vite dev server runs at `https://127.0.0.1:5173` with a same-origin proxy for `/health` and `/api`, so `__Host-` cookies work and the API sees the dashboard origin. The Website Chat widget remains on `http://127.0.0.1:5174` and retains its existing English/Arabic behavior.

## Deferred production decisions

These are intentionally not invented in Step 02:

- **Production email provider.** Delivery is behind the provider-neutral `EmailSender` interface and the current production adapter is SMTP. Selecting a managed provider and its bounce/complaint handling is a deployment/product decision.
- **Final session lifetimes.** The current defaults are 30 minutes idle and 12 hours absolute; production requires explicit values. Product owners must confirm the final values.
- **Concurrent-session policy.** Each login creates an independent session and no per-account active-session cap is imposed yet. Whether to limit simultaneous sessions, show active sessions, or provide remote sign-out is deferred.
- **Trusted reverse-proxy client IP handling.** Rate limiting currently uses the peer address from `ConnectInfo<SocketAddr>` and deliberately does not trust `X-Forwarded-For`. A production deployment behind proxies or a load balancer must define trusted-proxy handling before relying on source-IP limits; untrusted forwarding headers must not be accepted.

## Verification

Backend tests cover registration, duplicate handling, verification, resend, login, cookie attributes, session restoration, idle/absolute expiry, independent logout, suspension revocation, password recovery, Redis fail-closed behavior, malformed-payload rate limiting, RLS isolation, runtime-role grants, organization bootstrap, and concurrent bootstrap rollback.

Frontend tests cover session restoration, sign-in, invalid credentials, registration and resend, single-use verification under StrictMode, password recovery and reset, organization onboarding, dashboard rendering, and sign-out.

Required checks are documented in [`docs/development/testing.md`](../development/testing.md).
