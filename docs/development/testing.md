# Testing and CI

## Local backend checks

Start local PostgreSQL, Redis, and Mailpit, and provision the runtime role first (see [`local-development.md`](local-development.md)). Then run from `backend/`:

```powershell
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
$env:APP_PUBLIC_URL = 'https://127.0.0.1:5173'
$env:EMAIL_SMTP_URL = 'smtp://127.0.0.1:1025'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit --deny warnings
```

Integration tests intentionally require `DATABASE_URL`, `MIGRATION_DATABASE_URL` (or a migration-capable fallback), and `REDIS_URL`; missing variables fail with a message pointing to the local-development guide rather than silently skipping coverage. API tests exercise the real `omicx_app` role and RLS; migration setup uses the admin role. Mailpit is not required by automated tests because they use a capturing `EmailSender` and explicitly drive the outbox through `process_outbox_batch`/the encrypted outbox functions. The full test suite mutates the local development database with uniquely named test accounts/Organizations; use a disposable test database if isolation is needed.

`cargo audit --deny warnings` requires `cargo-audit` (locally verified with `0.23.0`; the Security workflow installs `cargo-audit --locked --version 0.23.0`).

Fresh-database migration verification (still run from `backend/`; run only against a disposable database created for this check, never the shared development database). Save and restore `MIGRATION_DATABASE_URL` so later integration tests and migration commands keep using the normal development database:

```powershell
$previousMigrationDatabaseUrl = $env:MIGRATION_DATABASE_URL
try {
  docker compose -f ../infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE omicx_migration_verify;"
  if ($LASTEXITCODE -ne 0) { throw 'Creating disposable verification database failed.' }
  $env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx_migration_verify'
  cargo run -p omicx-migrate
  if ($LASTEXITCODE -ne 0) { throw 'Applying migrations to disposable verification database failed.' }
  docker compose -f ../infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d omicx_migration_verify -c "SELECT version, description, success FROM _sqlx_migrations ORDER BY version;"
  if ($LASTEXITCODE -ne 0) { throw 'Migration verification query failed.' }
} finally {
  docker compose -f ../infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d postgres -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS omicx_migration_verify WITH (FORCE);"
  $env:MIGRATION_DATABASE_URL = $previousMigrationDatabaseUrl
}
```

Migrations `1` through `8` must all report `success = true`; `create_client_business(text,text)` must be security-definer with pinned `search_path=pg_catalog, public`, `omicx_app` execute granted, and `PUBLIC` execute revoked.

## Rust test inventory

| Area | Coverage |
| --- | --- |
| Configuration (`omicx-runtime` unit tests) | Typed development defaults, `Debug` secret redaction, production explicit bind/CORS/public URL/session/email/JSON-log requirements, SMTP TLS rules, HTTPS public URL, explicit `EMAIL_PAYLOAD_ENCRYPTION_KEY_ID` and base64 32-byte `EMAIL_PAYLOAD_ENCRYPTION_KEY` requirements for API and Worker, invalid key/key-ID rejection, positive durations, and outbox worker bounds (`OUTBOX_*`). |
| API unit tests (`omicx-api`) | Cookie attribute construction/clearing, session token parsing across multiple `Cookie` headers, trusted-origin deduplication, error envelope shape, request ID sanitization, Argon2id password behavior, email normalization/password policy, rate-limit key hashing and bounded source/account budgets including invitation preview/accept, organization name validation, captured/SMTP email link construction, AES-256-GCM outbox round-trip with unique nonces and metadata authentication, key-ID mismatch behavior, and audit metadata helpers. |
| Identity integration (`apps/api/tests/identity.rs`) | `registration_stores_argon2_hash_normalized_identity_and_hashed_single_use_token`, `resend_verification_replaces_prior_token_and_never_enumerates_accounts`, `auth_input_validation_requires_trusted_origin_and_unknown_fields_are_rejected`, `login_sets_host_prefixed_session_cookie_with_hashed_server_side_token`, `sessions_slide_on_activity_expire_and_are_independently_revocable`, `suspended_or_removed_membership_blocks_login_and_revokes_sessions`, `password_reset_is_single_use_replaces_credentials_and_revokes_all_sessions`, `authentication_and_recovery_fail_closed_when_redis_is_unavailable` (includes invitation preview/accept), `malformed_auth_payloads_fail_closed_and_still_consume_rate_limits`, `sensitive_endpoints_enforce_hashed_redis_rate_limit_counters` (includes invitation preview/accept), `preflight_and_safe_requests_keep_origin_rules_narrow`. Covers registration, verification, resend, login, fixed cookie flags, session expiry/revocation, suspension, recovery, Redis failure, rate limits, malformed payloads, origin checks, and CORS preflight. |
| Organization bootstrap (`apps/api/tests/organization_bootstrap.rs`) | `organization_bootstrap_atomically_creates_owner_and_rejects_duplicate_or_injected_fields`, `concurrent_organization_bootstrap_rolls_back_the_loser_without_orphans`, `database_functions_require_verified_account_and_server_derived_owner_context`, `runtime_role_uses_rls_transaction_context_and_least_privilege_grants`. Covers atomic Owner creation, no browser-supplied owner/role, duplicate/injected fields, concurrency rollback, verified-account enforcement, transaction-local RLS, no-context leakage, and narrow runtime grants. |
| Security hardening (`apps/api/tests/security_hardening.rs`) | `least_privilege_role_security_definer_and_rls_schema_invariants` (non-superuser/NOBYPASSRLS/non-owner, pinned `search_path`, revoked `PUBLIC`, grants, RLS/no direct DML, non-credential lookup columns); `tenant_context_is_transaction_local_and_database_links_are_org_bound` (no pooled context leak, missing-context denial, composite FKs, RLS denial); `outbox_encrypts_payloads_and_survives_retry_claim_crash_and_restart` (ciphertext/no plaintext token, key ID, atomic claim, lease recovery, retry/backoff, terminal failure, restart/idempotency, retention); `invitation_expiry_is_persisted_and_scope_cleanup_preserves_history`; `concurrent_owner_demotions_keep_at_least_one_active_owner`; `database_triggers_reject_invalid_team_membership_and_supervisor_rows`; plus audit event immutability/no direct DML and denial metadata checks. Response helpers assert HTTP status before parsing JSON so failures report safe status/body diagnostics instead of panicking in `unwrap()`. |
| Workspace integration (`apps/api/tests/workspace.rs`) | `workspace_crud_invitation_acceptance_and_role_enforcement_end_to_end`, `invitation_resend_revoke_scope_validation_and_tenant_isolation`, `existing_account_invitation_requires_authentication_and_matching_email`, `occupying_membership_and_invalid_role_scope_are_rejected`, `client_business_timezone_defaults_validation_authorization_and_audit_are_transactional`. Covers Client Business CRUD/default timezone, the `create_client_business(text,text)` ambiguity regression (default `Africa/Cairo`, alternate valid IANA timezone `Europe/London`, invalid timezone rejection, unauthenticated/unaffiliated rejection, Organization attribution, transactional audit actor/target/outcome, no partial rows or audit rows on failure, and rollback), security-definer configuration/ACL/grants, Team creation/nesting, Team Membership role rules/history, membership role/state and last-Owner/Administrator restrictions, Supervisor assignment scoping, invitation role-scope validation, resend token rotation, revocation, preview/accept expiry, atomic new-account creation, existing-account sign-in/matching email, occupying membership `409` leaving invitation pending, duplicate pending block, scope immutability, cross-Organization isolation, and permission denials. |
| API integration (`apps/api/tests/health.rs`) | Liveness without dependencies, ID sanitization, CORS allowlist, security headers (including `Referrer-Policy`), readiness `503` when PostgreSQL is unavailable, readiness `200` with Redis degraded, both dependencies healthy, and JSON `404`/`405`. |
| API lifecycle (`apps/api/tests/api_lifecycle.rs`) | Real TCP listener serves `/health/live` and terminates cleanly after shutdown resolves. |
| OpenAPI contract (`apps/api/tests/openapi_contract.rs`) | Served OpenAPI JSON equals `contracts/openapi/openapi.json`; health paths, cookie authentication scheme, Step 03 paths, and invitation validation/rate-limit responses are present; the self-referential OpenAPI path is not in the contract. |
| Runtime database/cache (`crates/omicx-runtime/tests/database_integration.rs`) | `migrations_apply_and_foundation_metadata_table_is_usable`, `runtime_database_role_can_connect_and_pass_health_check`, `database_health_check_reports_unavailable_for_unreachable_database`, `cache_health_check_reports_degraded_when_redis_is_unreachable`, `cache_health_check_reports_healthy_when_redis_is_available`, `cache_rate_limit_counter_is_atomic_expires_and_fails_when_unavailable`. Covers explicit migrations/idempotence, runtime-role connectivity, health failure, Redis degraded/healthy PING, and atomic expiring counters. |
| Worker (`apps/worker/tests/worker_lifecycle.rs`) | `worker_starts_reports_health_and_shuts_down`, `worker_runs_until_shutdown_future_resolves`. Covers PostgreSQL-required startup, cache health status, dependency health, bounded pool/task shutdown, and run-until-signal lifecycle; outbox claim/retry/lease/recovery behavior is also exercised through the shared `omicx-api::outbox` suite. |

The identity/workspace/security test binaries create unique loopback source addresses and test accounts/Organizations to avoid cross-test rate-limit collisions and data interference. Outbox test helpers deliver only matching-recipient rows and set their own rows due for deterministic single-row claims. They use bounded pools/cache timeouts sized for parallel integration execution.

## Local frontend checks

From `frontend/`:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
pnpm audit --prod --audit-level high
pnpm audit --audit-level high
```

- `pnpm lint` runs `biome check .` over workspace source and config, excluding `dist`, `node_modules`, generated API types, and immutable official assets under `**/public/brand` (so the official SVGs are never reformatted or altered).
- `pnpm typecheck` runs strict TypeScript `7.1.2` in every workspace package.
- `pnpm test` runs Vitest with jsdom and Testing Library. Dashboard tests cover:
  - `src/App.test.tsx`: session restoration, anonymous redirects, sign-in, invalid credentials, password reveal, registration/resend, StrictMode single-use verification with URL token cleanup, missing token, recovery, reset, Organization onboarding, owner dashboard, temporary `503` session restoration with retry/recovery, network-failure-as-temporary-not-anonymous, authenticated refresh failure preservation, HTTP-401-only logout, sign-out.
  - `src/public.test.tsx`: anonymous landing page content and required CTA destinations (`/register`, `/login`, `/docs`), no fabricated metrics or unimplemented-feature claims, authenticated root redirect preserved, responsive public navigation toggle, documentation search and explicit no-results/clear state, section navigation and mobile documentation drawer toggle, workspace mobile sidebar toggle with `Escape` close and accessible `aria-expanded`/`aria-controls`.
  - `src/workspace.test.tsx`: Client Business list/create/duplicate-submit/read/edit; loading/error/retry states; Teams and Team Memberships; server-permission navigation; Member role/state updates and last-Owner conflict; Supervisor assignments.
  - `src/invitations.test.tsx`: role-scoped invitation create/resend/revoke; local validation and server conflicts; expired/invalid previews; new-account password acceptance; existing-account acceptance without password; email mismatch; terminal states without acceptance; URL token cleanup/StrictMode single-consumption.
  - Widget tests verify default English/LTR metadata and switching to Arabic with translated heading, `lang="ar"`, `dir="rtl"`, and Arabic document title (bilingual behavior unchanged despite official symbol/palette restyling).
- `pnpm build` runs strict `tsc` and Vite production builds for both apps.
- `pnpm audit --prod --audit-level high` and `pnpm audit --audit-level high` verify production and all dependencies. The dev-only `swagger-typescript-api` transitive `js-yaml` advisory is patched via `pnpm.overrides` to `4.3.2`; both audits were freshly clean locally on 2026-12-22 with no active advisory exception (see `docs/security/repository-hardening.md` for details and historical network notes).

The dashboard dev server uses HTTPS and a same-origin API proxy. Automated component tests mock `fetch`; they do not require a running API, PostgreSQL, Redis, or Mailpit.

## Local infrastructure checks

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
docker compose -f infrastructure/docker/compose.yaml ps
docker compose -f infrastructure/docker/compose.yaml port postgres 5432
docker compose -f infrastructure/docker/compose.yaml port redis 6379
docker compose -f infrastructure/docker/compose.yaml port mailpit 1025
docker compose -f infrastructure/docker/compose.yaml port mailpit 8025
```

Expected bindings are `127.0.0.1:55432`, `127.0.0.1:55433`, `127.0.0.1:1025`, and `127.0.0.1:8025`. Never stop unrelated `docker-db-1`/`docker-redis-1` containers on `5432`/`6379`.

## Manual live integration and Redis outage checks

With PostgreSQL, Redis, Mailpit, migrations, API, and Worker running, perform these checks without putting raw tokens/keys into logs or reports:

1. **Encrypted outbox delivery**: register a unique account, inspect `email_outbox` as the migration role to confirm the row has ciphertext/nonce/key ID and no plaintext token, and confirm the Worker delivers the verification email to Mailpit. Open/verify the link once; a second verification attempt fails safely.
2. **Worker restart/idempotency**: restart `omicx-worker` while no unclaimed rows are pending; confirm already delivered rows are not sent twice and new verification/recovery/invitation rows are claimed and delivered after restart.
3. **Invitation email and acceptance**: sign in, create/modify a Client Business and Team, create an invitation, confirm the Worker delivers it to Mailpit, preview/accept via the real flow, and verify the token cannot be reused. Confirm audit rows exist for the mutations with allowlisted metadata and no tokens/hashes/emails.
4. **Key/retention behavior**: documented in `local-development.md`; the automated security suite covers key-ID mismatch terminal failure, lease recovery, retry/terminal limits, retention deletion, and encrypted payload checks.
5. **Real Redis outage fail-closed**: stop only the OMICX Redis service:
   ```powershell
   docker compose -f infrastructure/docker/compose.yaml stop redis
   ```
   Confirm `/health/ready` still returns HTTP `200` with `checks.cache: "degraded"` while `checks.database: "ok"`. Confirm login/registration/recovery and `POST /api/v1/invitations/preview` and `/accept` return safe `503` (`service_unavailable`) and do not create accounts/tokens or deliver email. Restore immediately:
   ```powershell
   docker compose -f infrastructure/docker/compose.yaml start redis
   ```
   Confirm `/health/ready` returns `checks.cache: "ok"` and sensitive requests work again. Never stop or reconfigure the unrelated Redis on `6379`.

Manual dashboard smoke check (optional browser walkthrough):

1. Open `https://127.0.0.1:5173/register`, accept the development certificate, and register a unique address; inspect Mailpit for the Worker-delivered verification link.
2. Verify; confirm the verification token is removed from the address bar/history state via router replacement and succeeds once (even in StrictMode development).
3. Sign in; confirm the `__Host-omicx_session` cookie attributes; create the Organization at `/onboarding`; view `/dashboard`.
4. Exercise `/workspace/client-businesses`, `/workspace/teams`, `/workspace/members`, `/workspace/invitations`, `/workspace/supervisors`, and `/accept-invitation` with the role/state constraints described in the Step 03 architecture doc.
5. Sign out, use `/forgot-password`, open the reset link, set a new password, and confirm old sessions are rejected.
6. Confirm `/health/ready` and UI recovery behavior during a brief API/Redis outage as described above.

### Recorded live verification

On 2026-12-22, the live API (`omicx-api.exe`) and Worker (`omicx-worker.exe`) were started against the Compose PostgreSQL 17, Redis 8.2, and Mailpit services with migrations 1–7 applied. The run used unique test accounts and no raw tokens or passwords were printed. Observed results:

- **Registration, encrypted outbox, and verification**: the verification email was enqueued with key ID `dev-key-v1`, a 12-byte nonce, no plaintext JSON or token marker in `payload_ciphertext`, and was claimed/delivered by the real Worker to Mailpit. Verification succeeded once; replay was rejected with HTTP `400` (`invalid_token`).
- **Session and workspace flow**: login returned the fixed `__Host-omicx_session` cookie attributes (`HttpOnly`, `Secure`, `SameSite=Lax`, `Path=/`, no `Domain`), `/me` initially had no membership permissions, and Organization bootstrap yielded the Owner membership and server-derived permissions. Client Business creation/update (default timezone `Africa/Cairo`) and nested Team creation succeeded.
- **Invitation flow**: creating a `support_agent` invitation with a Team scope enqueued and delivered an encrypted invitation email through the Worker; preview returned safe metadata without echoing the token; acceptance created the account, Membership, and Team Membership. Replay returned HTTP `409` (`invitation_already_accepted`). The new Support Agent could read the assigned Team and Client Business but received HTTP `403` on Client Business creation.
- **Audit and log hygiene**: audit rows existed for the mutations with allowlisted metadata and no email/token/password markers; combined API and Worker logs contained no raw tokens or passwords.
- **Worker restart/idempotency**: abruptly stopping and restarting the Worker did not duplicate the already delivered verification message; the restarted Worker delivered the password-reset email, reset revoked the prior session (old cookie rejected), the old password failed, and the new password logged in successfully.
- **Real Redis outage fail-closed**: stopping only the OMICX `redis` Compose service kept `/health/ready` at HTTP `200` with `database: "ok"` and `cache: "degraded"`; registration, login, password recovery, and invitation preview returned HTTP `503` (`service_unavailable`) with no account/token/cookie side effects. After restoring the OMICX Redis service, readiness returned `cache: "ok"`, sensitive endpoints recovered, registration succeeded, and the Worker delivered its verification email.

Additional local verification recorded on 2026-12-22 after the timezone fix, brand integration, and frontend redesign, followed by remote PR verification:

- Backend: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` passed. OpenAPI regeneration produced no contract diff. A fresh PostgreSQL 17 disposable database migrated successfully through `0008_step03_client_business_timezone_fix.sql`; all migrations `1`–`8` reported `success = true`, and `create_client_business(text,text)` remained security-definer with pinned `search_path=pg_catalog, public`, `omicx_app` execute granted, and `PUBLIC` execute revoked.
- Frontend: `pnpm install --frozen-lockfile`, `pnpm generate:api` (no generated diff), `pnpm lint` (exit `0`), `pnpm typecheck`, `pnpm test` (dashboard 35 tests across 4 files; widget 2 tests), `pnpm build`, `pnpm audit --prod --audit-level high`, and `pnpm audit --audit-level high` passed.
- Rust dependencies: `cargo audit --deny warnings` reported no advisories.
- Secret scan: gitleaks `8.30.1` with the exact-fingerprint `.gitleaksignore` classification for the documented `.env.example` development placeholder reported no leaks.
- Visual review: local live API/Worker + Vite dashboard with seeded local demo data captured and reviewed landing, documentation, sign-in, registration, onboarding, workspace overview, Client Businesses, Teams, Members, Invitations, open mobile navigation drawers, and widget English/Arabic at `1440`, `1280`, `768`, and `390` widths; see [`../design/brand-and-frontend-guidelines.md`](../design/brand-and-frontend-guidelines.md).
- Remote PR #3 on commit `20e8656` (2026-12-22): `CI` passed all jobs (`Backend (Rust)`, `Frontend (React/TypeScript)`, `Compose validation`) and `Security` passed all jobs (`Secret scan`, `CodeQL (JavaScript/TypeScript)`, `Dependency audits`, `Dependency review`). `Dependency review` initially failed because Dependency Graph was disabled; an authenticated repository admin API session enabled it via `PUT /repos/D-engahmed/omicx/vulnerability-alerts` (HTTP `204`), confirmed the SBOM endpoint returned `200`, and the rerun passed. Branch protection/rulesets remain not inspected or claimed as enabled.

Manual visual review is required after UI changes; screenshots are development evidence and are not committed to the repository. Remote CI and Security results are verified for PR #3; branch protection/ruleset enforcement and Dependabot security updates are not claimed as enabled (manual steps are in [`../security/repository-hardening.md`](../security/repository-hardening.md)).

## Continuous integration and security workflows

### Existing CI (`.github/workflows/ci.yml`)

All versions are pinned and no step uses `continue-on-error`. Third-party actions use verified full commit SHAs and checkout steps set `persist-credentials: false`.

| Job | Runner | Services / checks |
| --- | --- | --- |
| `Backend (Rust)` | `ubuntu-latest` | Disposable PostgreSQL `postgres:17.12-alpine@sha256:84962f...` on `127.0.0.1:5432` and Redis `redis:8.2.13-alpine@sha256:c2f846...` on `127.0.0.1:6379` with health checks. Provisions `omicx_app` from `infrastructure/docker/postgres/init/001_app_role.sql`. Uses `DATABASE_URL` runtime and `MIGRATION_DATABASE_URL` migration setup. Installs Rust `1.100.1` with `rustfmt` and `clippy`; runs formatting, clippy, and all workspace tests; regenerates OpenAPI and fails if `contracts/openapi/openapi.json` changes. |
| `Frontend (React/TypeScript)` | `ubuntu-latest` | Installs pnpm `10.13.1` and Node.js `22.23.5`, runs `pnpm install --frozen-lockfile`, regenerates API client types and fails if `frontend/packages/api-client/src/generated` changes, then runs lint, typecheck, tests, and builds. |
| `Compose validation` | `ubuntu-latest` | Runs `docker compose -f infrastructure/docker/compose.yaml config --quiet`. |

CI runs on pushes to `main` and pull requests. Remote CI execution is deferred until the repository is pushed by an authorized owner.

### Security workflow (`.github/workflows/security.yml`)

Runs on pull requests, pushes to `main`, weekly schedule, and manual dispatch. Top-level permissions are read-only; jobs request only narrow extra permissions. It uses `pull_request` (never `pull_request_target`), `persist-credentials: false`, no secrets, and verified full-SHA action pins.

- `Dependency review`: `actions/dependency-review-action` v4.9.0 pinned SHA; fails on high severity for runtime and development scopes.
- `Dependency audits`: installs `cargo-audit` 0.23.0 and runs `cargo audit --deny warnings`; runs `pnpm audit --prod --audit-level high` and `pnpm audit --audit-level high`.
- `Secret scan`: downloads official gitleaks 8.30.1 Linux x64, verifies SHA-256, and runs `gitleaks git --no-banner --redact --exit-code 1 .` with full history. The only local finding was the documented non-secret development placeholder in `.env.example`, classified and recorded by exact fingerprint in `.gitleaksignore`; there is no broad path/rule allowlist and scan scope is unchanged.
- `CodeQL (JavaScript/TypeScript)`: CodeQL v3.39.7 pinned SHA, `build-mode: none`, `security-events: write` only in this job.
- **Rust static-analysis coverage**: the configured CodeQL job analyzes only `javascript-typescript`. No Rust CodeQL database/analysis is configured, and this repository does not claim Rust CodeQL coverage. Rust is covered by `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo audit --deny warnings`, and the dedicated SQL/RLS/security-definer integration tests.

Repository-hardening settings that require a GitHub owner (branch protection, Actions defaults, Dependabot/secret scanning) and the advisory exception process are documented in [`../security/repository-hardening.md`](../security/repository-hardening.md). Branch protection was not inspected or changed locally and is not claimed to be enabled. Local `cargo audit`/`pnpm audit` results and gitleaks results are recorded there.
