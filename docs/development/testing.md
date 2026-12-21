# Testing and CI

## Local backend checks

Start local PostgreSQL, Redis, Mailpit, and provision the runtime role first (see [`local-development.md`](local-development.md)). Then run from `backend/`:

```powershell
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration tests intentionally require `DATABASE_URL`, `MIGRATION_DATABASE_URL` (or a migration-capable fallback), and `REDIS_URL`; missing variables fail with a message pointing to the local-development guide rather than silently skipping coverage. API tests exercise the real `omicx_app` role and RLS; migration setup uses the admin role. Mailpit is not required by automated tests because they use a capturing `EmailSender`.

## Rust test inventory

| Area | Coverage |
| --- | --- |
| Configuration (`omicx-runtime` unit tests) | `development_defaults_are_typed_and_secrets_are_not_debug_printed`, `production_requires_explicit_bind_cors_public_url_sessions_email_and_json_logs`, `production_rejects_plaintext_smtp_insecure_public_url_and_invalid_session_order`, `wildcard_or_pathful_cors_origins_are_rejected`, `invalid_urls_are_rejected_without_echoing_secret_values`, `zero_or_negative_durations_are_rejected`, `missing_database_url_is_reported_by_name_only`. Covers typed defaults, production explicit bind/CORS/public URL/session/email requirements, SMTP TLS rules, HTTPS public URL, JSON logs, CORS origin validation, redacted secrets, and positive durations. |
| API unit tests (`omicx-api`) | Cookie attribute construction and clearing, session token parsing across multiple `Cookie` headers, trusted-origin deduplication, error envelope shape, request ID sanitization, Argon2id password behavior, email normalization/password policy, rate-limit key hashing, organization name validation, and captured/SMTP email link construction. |
| Identity integration (`apps/api/tests/identity.rs`) | `registration_stores_argon2_hash_normalized_identity_and_hashed_single_use_token`, `resend_verification_replaces_prior_token_and_never_enumerates_accounts`, `auth_input_validation_requires_trusted_origin_and_unknown_fields_are_rejected`, `login_sets_host_prefixed_session_cookie_with_hashed_server_side_token`, `sessions_slide_on_activity_expire_and_are_independently_revocable`, `suspended_or_removed_membership_blocks_login_and_revokes_sessions`, `password_reset_is_single_use_replaces_credentials_and_revokes_all_sessions`, `authentication_and_recovery_fail_closed_when_redis_is_unavailable`, `malformed_auth_payloads_fail_closed_and_still_consume_rate_limits`, `sensitive_endpoints_enforce_hashed_redis_rate_limit_counters`, `preflight_and_safe_requests_keep_origin_rules_narrow`. Covers registration, verification, resend, login, cookie flags, session expiry/revocation, suspension, recovery, Redis failure, rate limits, malformed payloads, origin checks, and CORS preflight. |
| Organization bootstrap (`apps/api/tests/organization_bootstrap.rs`) | `organization_bootstrap_atomically_creates_owner_and_rejects_duplicate_or_injected_fields`, `concurrent_organization_bootstrap_rolls_back_the_loser_without_orphans`, `database_functions_require_verified_account_and_server_derived_owner_context`, `runtime_role_uses_rls_transaction_context_and_least_privilege_grants`. Covers atomic Owner creation, no browser-supplied owner/role, duplicate/injected fields, concurrency rollback, verified-account enforcement, transaction-local RLS, no-context leakage, and narrow runtime grants. |
| API integration (`apps/api/tests/health.rs`) | Liveness without dependencies, ID sanitization, CORS allowlist, security headers, readiness `503` when PostgreSQL is unavailable, readiness `200` with Redis degraded, both dependencies healthy, and JSON `404`/`405`. |
| API lifecycle (`apps/api/tests/api_lifecycle.rs`) | Real TCP listener serves `/health/live` and terminates cleanly after shutdown resolves. |
| OpenAPI contract (`apps/api/tests/openapi_contract.rs`) | Served OpenAPI JSON equals `contracts/openapi/openapi.json`; health paths and cookie authentication scheme are present; the self-referential OpenAPI path is not in the contract. |
| Runtime database/cache (`crates/omicx-runtime/tests/database_integration.rs`) | `migrations_apply_and_foundation_metadata_table_is_usable`, `runtime_database_role_can_connect_and_pass_health_check`, `database_health_check_reports_unavailable_for_unreachable_database`, `cache_health_check_reports_degraded_when_redis_is_unreachable`, `cache_health_check_reports_healthy_when_redis_is_available`, `cache_rate_limit_counter_is_atomic_expires_and_fails_when_unavailable`. Covers explicit migrations/idempotence, runtime-role connectivity, health failure, Redis degraded/healthy PING, and atomic expiring counters. |
| Worker (`apps/worker/tests/worker_lifecycle.rs`) | PostgreSQL-required startup, cache health status, dependency health, bounded pool shutdown, and run-until-signal lifecycle. |

The identity and organization test binaries create unique loopback source addresses to avoid cross-test Redis rate-limit collisions. They use bounded pools and cache timeouts sized for parallel integration execution.

## Local frontend checks

From `frontend/`:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

- `pnpm lint` runs `biome check .` over workspace source and config, excluding `dist`, `node_modules`, and generated API types.
- `pnpm typecheck` runs strict TypeScript `7.1.2` in every workspace package.
- `pnpm test` runs Vitest with jsdom and Testing Library. Dashboard tests cover session restoration, anonymous redirects, sign-in, invalid credentials, registration and resend, StrictMode single-use verification, password recovery, password reset, organization onboarding, dashboard rendering with real server data, and sign-out. Widget tests verify default English/LTR metadata and switching to Arabic with translated heading, `lang="ar"`, `dir="rtl"`, and Arabic document title.
- `pnpm build` runs strict `tsc` and Vite production builds for both apps.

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

Expected bindings are `127.0.0.1:55432`, `127.0.0.1:55433`, `127.0.0.1:1025`, and `127.0.0.1:8025`.

## Manual identity smoke check

With PostgreSQL, Redis, Mailpit, migrations, and the API running:

1. Open `https://127.0.0.1:5173/register`, accept the development certificate, and register a unique address.
2. Confirm the generic check-your-inbox state; inspect Mailpit at `http://127.0.0.1:8025` for the verification link.
3. Open the verification link. It should succeed exactly once.
4. Sign in. The browser should receive `__Host-omicx_session` with `Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`, and no `Domain`.
5. Create an Organization at `/onboarding`; verify the dashboard shows the real account, Organization name, `Owner`, and `Active`.
6. Sign out, use `/forgot-password`, open the reset link from Mailpit, set a new password, and confirm all old sessions are rejected.
7. Temporarily stop only the OMICX Redis service and confirm a new login/registration/recovery request returns a safe `503` while `/health/ready` still returns `200` with `cache: "degraded"`. Restore Redis immediately; do not leave rate limiting disabled.

## Continuous integration

Workflow file: [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml). All versions are pinned and no step uses `continue-on-error`.

| Job | Runner | Services / checks |
| --- | --- | --- |
| `backend` | `ubuntu-latest` | Disposable PostgreSQL `postgres:17.12-alpine@sha256:84962f...` on `127.0.0.1:5432` and Redis `redis:8.2.13-alpine@sha256:c2f846...` on `127.0.0.1:6379` with health checks. Provisions the `omicx_app` role from `infrastructure/docker/postgres/init/001_app_role.sql`. Uses `DATABASE_URL` for the runtime role and `MIGRATION_DATABASE_URL` for migration setup. Installs Rust `1.100.1` with `rustfmt` and `clippy`; runs formatting, clippy, and all workspace tests; regenerates the OpenAPI contract and fails if `contracts/openapi/openapi.json` changes. |
| `frontend` | `ubuntu-latest` | Installs pnpm `10.13.1` and Node.js `22.23.5`, runs `pnpm install --frozen-lockfile`, regenerates API client types and fails if `frontend/packages/api-client/src/generated` changes, then runs lint, typecheck, tests, and builds. |
| `infrastructure` | `ubuntu-latest` | Runs `docker compose -f infrastructure/docker/compose.yaml config --quiet`. |

CI runs on pushes to `main` and pull requests. Remote CI execution is deferred until the repository is pushed by an authorized owner.
