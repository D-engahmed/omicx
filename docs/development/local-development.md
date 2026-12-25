# Local Development Guide

This guide covers running the Step 02 security remediation, Step 03 Organization Workspace and Access Management, and Step 04 Channels and Conversation Core milestone on a workstation. Step 04-specific channel setup, seed data, webhook simulation, and deterministic provider harness details are in [`step-04-channel-setup-and-simulation.md`](step-04-channel-setup-and-simulation.md). It assumes Windows PowerShell for examples, but the Rust, pnpm, Docker Compose, and HTTP commands are cross-platform.

## Prerequisites

- Rust `1.100.1` installed with rustup. `backend/rust-toolchain.toml` selects `1.100.1` and includes `rustfmt` and `clippy`. The verified local host toolchain is `1.100.1-x86_64-pc-windows-msvc`.
- Node.js `22.23.5` and pnpm `10.13.1` (`frontend/package.json` declares the pnpm version).
- Docker with Compose v2+ (local verification used Docker Desktop with Compose v5).
- A browser that can accept the Vite development certificate for `https://127.0.0.1:5173`.

## Local ports and isolation

| Component | Address | Notes |
| --- | --- | --- |
| PostgreSQL `17.12` | `127.0.0.1:55432` | Maps to container port `5432`. Named volume `omicx_postgres_data`. |
| Redis OSS `8.2.13` | `127.0.0.1:55433` | Maps to container port `6379`. Named volume `omicx_redis_data`. |
| Mailpit SMTP | `127.0.0.1:1025` | Development email catcher used by `omicx-worker`. |
| Mailpit web UI | `http://127.0.0.1:8025` | Inspect verification, password-reset, and invitation messages. |
| API | `127.0.0.1:8080` | Development default `API_BIND_ADDR`. |
| Dashboard dev server | `https://127.0.0.1:5173` | Vite HTTPS; `/health` and `/api` proxy to `127.0.0.1:8080`. |
| Widget dev server | `http://127.0.0.1:5174` | Vite; connected bilingual Website Chat widget; proxies `/health` and `/api` to `http://127.0.0.1:8080`. |
| Dashboard preview | `https://127.0.0.1:4173` | Static build preview only; it has no API proxy. |
| Widget preview | `http://127.0.0.1:4174` | Built output preview. |

Important port decisions:

- The original proposed Redis host port was `56379`. On this Windows host, TCP range `56292-56391` is in the Windows excluded port range, which includes `56379`. The user approved changing the published Redis port to `127.0.0.1:55433`. Verify exclusions with:

  ```powershell
  netsh interface ipv4 show excludedportrange protocol=tcp
  ```

- Host ports `5432` and `6379` may be used by unrelated local containers. OMICX Compose intentionally does not publish or bind those ports, and its project name is `omicx`. Never stop, remove, reconfigure, or otherwise interfere with unrelated `docker-*` containers. Manage only the OMICX project with the explicit Compose file below.
- All published ports bind to loopback (`127.0.0.1`), not `0.0.0.0`.
- The dashboard uses HTTPS locally because the session cookie is `__Host-` and `Secure`. Do not replace it with an HTTP development URL or weaken the cookie.

## Environment configuration

Copy the example file once:

```powershell
Copy-Item .env.example .env
```

`.env` is gitignored. `.env.example` contains development-only placeholders; never reuse them in production. `dotenvy::dotenv()` looks for `.env` in the current directory and parent directories, so running backend commands from `backend/` finds the repository-root `.env`. Process environment variables already set in the shell are not overwritten by `dotenvy::dotenv()`.

| Variable | Required | Development default | Notes |
| --- | --- | --- | --- |
| `APP_ENV` | No | `development` | `development` or `production`. Unknown values fail startup. |
| `LOG_FORMAT` | No | `pretty` in development; `json` in production | `pretty` or `json`. `APP_ENV=production` requires `LOG_FORMAT=json` (explicit or defaulted); `pretty` is rejected in production. |
| `RUST_LOG` | No | `info` | `tracing-subscriber` environment filter. |
| `API_BIND_ADDR` | Production only | `127.0.0.1:8080` | API only. Required explicitly when `APP_ENV=production`. |
| `REQUEST_TIMEOUT_SECONDS` | No | `30` | Positive integer; API request timeout; timeout response is JSON `408`. |
| `CORS_ALLOWED_ORIGINS` | Production only | `https://localhost:5173,https://127.0.0.1:5173,http://localhost:5174,http://127.0.0.1:5174` | Comma-separated exact `http://` or `https://` origins. Required explicitly in production. Wildcards, credentials, paths, queries, and fragments are rejected. CORS credentials are disabled. |
| `APP_PUBLIC_URL` | Production only | `https://localhost:5173` in typed config; `.env.example` uses `https://127.0.0.1:5173` | Dashboard origin used for verification/reset/invitation links and added to the trusted-origin set. Production requires `https://`. |
| `SESSION_IDLE_TIMEOUT_SECONDS` | Production only | `1800` | Positive integer. Production requires an explicit value. Must be less than the absolute timeout. |
| `SESSION_ABSOLUTE_TIMEOUT_SECONDS` | Production only | `43200` | Positive integer. Production requires an explicit value. Must be greater than the idle timeout. |
| `SHUTDOWN_GRACE_SECONDS` | No | `10` | Positive integer; API server listener/request grace and PostgreSQL pool/task close bound for API and Worker. |
| `DATABASE_URL` | Yes | `postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx` | Runtime PostgreSQL role. `omicx_app` is `NOBYPASSRLS` with narrow grants. Do not use the migration role for API/Worker request handling. |
| `MIGRATION_DATABASE_URL` | Migration/tests | `postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx` | Migration/admin role used by `omicx-migrate` and integration-test setup. If omitted, the migration binary and tests fall back to `DATABASE_URL` for compatibility, but that fallback only works when the runtime URL is migration-capable. |
| `DATABASE_MAX_CONNECTIONS` | No | `10` | Positive integer; SQLx pool maximum connections. |
| `DATABASE_CONNECT_TIMEOUT_SECONDS` | No | `5` | Positive integer; SQLx pool acquire/connect timeout. |
| `REDIS_URL` | Yes (configuration) | `redis://127.0.0.1:55433/0` | `redis://` or `rediss://` URL with host. Runtime Redis outage is reported as `degraded`, but sensitive authentication, recovery, invitation preview, and invitation acceptance requests fail closed with `503`. |
| `REDIS_CONNECT_TIMEOUT_SECONDS` | No | `2` | Positive integer; bound for cache connection and health operations. |
| `EMAIL_SMTP_URL` | Production only | `smtp://127.0.0.1:1025` | SMTP sender URL used by the Worker. Production requires `smtps://` or `smtp://` with `tls=required`. |
| `EMAIL_FROM` | Production only | `OMICX <no-reply@omicx.local>` | Sender identity containing an email address. |
| `EMAIL_SMTP_TIMEOUT_SECONDS` | No | `10` | Positive integer; bound for SMTP delivery in the Worker. |
| `EMAIL_PAYLOAD_ENCRYPTION_KEY_ID` | Production only (API + Worker) | `dev-key-v1` | Explicit key ID/version (1-64 ASCII letters, digits, `.`, `_`, `-`). Production fails startup if missing. Stored with each outbox row and bound into AEAD AAD. |
| `EMAIL_PAYLOAD_ENCRYPTION_KEY` | Production only (API + Worker) | base64 for ASCII `0123456789abcdef0123456789abcdef` (development-only) | Base64 encoding of exactly 32 bytes. Production fails startup if missing, invalid, or not 32 bytes. Never log or reuse the development value in production. |
| `OUTBOX_POLL_INTERVAL_MS` | No (Worker) | `1000` | Positive integer >= 100; Worker polling cadence. |
| `OUTBOX_LEASE_SECONDS` | No (Worker) | `60` | Positive integer >= 5; atomic lease duration for claimed rows. |
| `OUTBOX_BATCH_SIZE` | No (Worker) | `10` | Positive integer >= 1; claimed batch size (bounded in SQL). |
| `OUTBOX_RETENTION_DAYS` | No (Worker) | `7` | Positive integer >= 1; retention window for delivered/terminal/expired outbox rows before deletion. |
| `CHANNEL_CREDENTIALS_KEY_ID` | API + Worker; production | `dev-channel-key-v1` | Explicit key ID/version (1-64 ASCII letters, digits, `.`, `_`, `-`) for encrypted channel credentials. Separate from the email outbox key. |
| `CHANNEL_CREDENTIALS_KEY` | API + Worker; production | fixed development-only base64 32-byte placeholder | Base64 encoding of exactly 32 bytes. Production fails startup if missing/invalid. Never reuse the development value in production. |
| `WHATSAPP_APP_SECRET` | API; production | non-secret development placeholder | HMAC-SHA256 secret used to validate `X-Hub-Signature-256` over raw webhook bodies. Required explicitly in production. |
| `WHATSAPP_VERIFY_TOKEN` | API; production | non-secret development placeholder | Expected Meta webhook verification token for `GET /api/v1/webhooks/whatsapp`. Required explicitly in production. |
| `WHATSAPP_GRAPH_API_VERSION` | API + Worker | `v23.0` | Graph API version segment for the direct Meta adapter. |
| `WHATSAPP_PROVIDER_MODE` | Worker | `simulated` | `simulated` (deterministic local harness) or `meta` (live direct Meta Cloud API). Production rejects `simulated`. |
| `WHATSAPP_OUTBOUND_BATCH_SIZE` | No (Worker) | `10` | Positive integer; claimed outbound batch size. |
| `WHATSAPP_OUTBOUND_LEASE_SECONDS` | No (Worker) | `60` | Positive integer >= 5; must be strictly greater than `WHATSAPP_REQUEST_TIMEOUT_SECONDS`. |
| `WHATSAPP_REQUEST_TIMEOUT_SECONDS` | No (Worker) | `10` | Positive integer >= 1; provider request timeout. Ambiguous timeout outcomes become Delivery Unknown. |

Configuration errors name the offending variable (for example `missing required environment variable: DATABASE_URL`) and never echo secret values. `Debug` output for database, cache, SMTP, and outbox payload key configuration redacts key material/URLs. Unknown keys in API request payloads are rejected, not silently ignored. Production startup fails rather than silently using development email, insecure SMTP, or a missing outbox key.

### Outbox key rotation, recovery, and retention

- **Encryption format**: outbox payloads are JSON (`recipient`, raw opaque token, optional Organization name) encrypted with AES-256-GCM using a random 96-bit nonce per row. AAD is `omicx-email-outbox-v1|{key_id}|{kind}|{context_id}`. Ciphertext, nonce, and key ID are persisted; raw tokens are never stored in plaintext in the outbox or invitation/auth tables.
- **Single active key**: this implementation supports one configured key ID/key per deployment. A Worker decrypts only rows whose stored key ID matches; a mismatch becomes a terminal failure with a safe error code and no plaintext exposure.
- **Rotation procedure**: drain pending/processing outbox rows under the old key (stop accepting new email-producing mutations or let the queue drain), deploy the new key ID/key to API and Worker together, then verify new rows carry the new key ID. Do not mix keys between API and Worker.
- **Recovery**: if retained ciphertext or a database backup must be decrypted, restore the exact key ID/key that produced it in a controlled environment. Keep archived keys in a secure secret store with access controls; never commit them or paste them into logs/tickets.
- **Retention**: the Worker periodically marks due pending/processing rows expired, expires invitations, and deletes delivered/terminal/expired rows older than `OUTBOX_RETENTION_DAYS`. Unsent rows past `expires_at` are never sent.

## Provision the runtime database role

The migration role owns the schema. Application processes must connect as `omicx_app`.

On a fresh PostgreSQL volume, Compose automatically runs `infrastructure/docker/postgres/init/001_app_role.sql`, which creates or repairs the development `omicx_app` login with the development password.

Existing Step 01/02 volumes do **not** rerun init scripts. Provision the role once:

```powershell
Get-Content .\infrastructure\docker\postgres\init\001_app_role.sql -Raw |
  docker compose -f infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d omicx -v ON_ERROR_STOP=1
```

Do not use broad Docker cleanup commands. If local Step 01 data is disposable, the alternative is `docker compose -f infrastructure/docker/compose.yaml down -v` followed by a fresh `up`; this deletes only the OMICX named volumes.

## Start PostgreSQL, Redis, and Mailpit

From the repository root:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
docker compose -f infrastructure/docker/compose.yaml ps
```

The Compose file uses:

- `postgres:17.12-alpine@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325`
- `redis:8.2.13-alpine@sha256:c2f846a0f0768d6b8049518442de3de14b71e07e12a1450fcb2573602ac0dcf3`
- `axllent/mailpit:v1.35.1@sha256:1f1a10999bb1ff72519f4d2693b1e08d878dd90f3beeb6abb5ecf1889f960721`

PostgreSQL is initialized with UTF8/`C` locale and UTC; all services run health checks. Verify loopback bindings without touching other projects:

```powershell
docker compose -f infrastructure/docker/compose.yaml port postgres 5432
docker compose -f infrastructure/docker/compose.yaml port redis 6379
docker compose -f infrastructure/docker/compose.yaml port mailpit 1025
docker compose -f infrastructure/docker/compose.yaml port mailpit 8025
```

Expected outputs are `127.0.0.1:55432`, `127.0.0.1:55433`, `127.0.0.1:1025`, and `127.0.0.1:8025`.

Open `http://127.0.0.1:8025` to inspect captured messages. Messages are development-only and are not a durable mailbox; Mailpit receives them only after the Worker delivers the corresponding encrypted outbox row.

## Apply migrations explicitly

```powershell
Set-Location backend
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
cargo run -p omicx-migrate
```

`omicx-migrate` is the dedicated migration process. It uses embedded SQLx migrations from `backend/migrations`, applies them, and exits. API and Worker startup never apply migrations.

- `0001_foundation.sql`: Step 01 foundation metadata.
- `0002_identity_organizations.sql`: identity tables, sessions, Organizations, initial Memberships, RLS, Step 02 security-definer functions, and `omicx_app` grants.
- `0003_step02_security_remediation.sql`: encrypted email outbox, append-only audit events, split credential/non-credential lookups, auth audit recording, and related grants.
- `0004_step03_workspace_access.sql`: Step 03 Client Businesses, Teams, Team Memberships, Supervisor assignments, Invitations and relational scope, RLS, validation/last-Owner triggers, security-definer mutations, and grants.
- `0005_step03_hardening.sql`: qualified function references, serialized last-active-Owner invariant, and compensating scope reconciliation/audit behavior on suspension/removal.
- `0006_step03_invitation_expiry.sql`: persistent invitation expiry lookup and defensive validation trigger hardening.
- `0007_step02_outbox_claim_qualify.sql`: qualifies outbox claim columns to prevent SQL ambiguity.
- `0008_step03_client_business_timezone_fix.sql`: forward-only fix for the `create_client_business` `pg_timezone_names` output-column `name` ambiguity; qualifies the lookup while preserving authorization, validation, Organization derivation, `Africa/Cairo` default, audit behavior, grants, security-definer ownership, and pinned `search_path`.
- `0009_step04_channels_conversation_schema.sql`: Step 04 channel, origin, credential, activation-test, customer/identity, visitor/test-identity, conversation, message, outbound-attempt, webhook-event, and routing-exception tables; composite FKs, partial unique indexes, triggers, RLS, and narrow grants.
- `0010_step04_channel_and_website_functions.sql`: channel lifecycle/configuration functions, credential storage helpers, and Website Chat bootstrap/session/message functions.
- `0011_step04_conversation_functions.sql`: conversation claim/assign/return/transfer/status, reply, outbound recovery, eligible-handler lookup, and `conversation_transferable_teams` functions.
- `0012_step04_outbound_webhook_functions.sql`: outbound claim/attempt/status functions, lease reaping, ineligible queue sweep, WhatsApp webhook ingestion/status reconciliation, routing exceptions, and 30-day terminal test-content purge.
- `0013_step04_outbound_claim_lock_message.sql`: forward-only concurrency fix for `outbound_claim_next`; locks the candidate message row together with the conversation so READ COMMITTED EvalPlanQual rechecks skip a queued row another worker already committed as `sending` instead of returning an empty claim batch.

Applied migrations are idempotent; rerunning the binary on an up-to-date database exits successfully. Do not edit an applied historical migration in place; add a new numbered forward migration. `backend/crates/omicx-runtime/build.rs` emits `cargo:rerun-if-changed` for the migrations directory so new/edited migration files trigger a rebuild of embedded migrations.

## Run the API

From `backend/` with `.env` loaded (or variables exported in the shell):

```powershell
cargo run -p omicx-api
```

Expected startup behavior:

- Fails non-zero with safe output when configuration is invalid or PostgreSQL is unavailable.
- Uses `DATABASE_URL` (`omicx_app`) for request handling.
- Logs a warning and continues when Redis is unavailable; PostgreSQL is still ready.
- Serves authentication, recovery, invitation preview/accept, workspace, channel administration, conversation/inbox, Routing Exception, public Website Chat, and WhatsApp webhook endpoints. Sensitive auth/recovery/invitation preview/accept and public Website Chat endpoints return a safe `503` while Redis is unavailable; they never bypass rate limits.
- Enqueues verification, password-reset, and invitation emails into the encrypted outbox in the same transaction as the domain write. API handlers never connect to SMTP synchronously. Agent WhatsApp replies persist message/attempt intent in PostgreSQL and are dispatched asynchronously by the Worker; the API never sends provider requests synchronously.
- Public Website Chat routes use route-specific body limits (8 KiB session, 64 KiB messages) and validate exact stored allowed origins; WhatsApp webhook routes use a 256 KiB body limit and constant-time raw-body HMAC verification.
- Binds `127.0.0.1:8080` in development and serves until Ctrl+C (or SIGTERM on Unix).
- Closes the PostgreSQL pool within `SHUTDOWN_GRACE_SECONDS` after shutdown starts.

Smoke checks from another terminal:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
Invoke-WebRequest http://127.0.0.1:8080/api/v1/openapi.json | Select-Object StatusCode, Headers
```

Expected:

- `/health/live`: HTTP `200`, `{"status":"ok"}`.
- `/health/ready`: HTTP `200` with `status: "ready"` and `checks.database: "ok"` when PostgreSQL is reachable. `checks.cache` is `"ok"` or `"degraded"`; Redis degradation alone does not change the HTTP status.
- If PostgreSQL becomes unavailable, `/health/ready` returns HTTP `503`, `status: "unavailable"`, `checks.database: "unavailable"`, and still reports `checks.cache` independently.
- Responses include restrictive security headers including `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, CSP `default-src 'none'; frame-ancestors 'none'`, and `Cache-Control: no-store`.
- No response or log entry contains database passwords, Redis passwords, SMTP credentials, session tokens, reset/verification/invitation tokens, outbox keys, or decrypted payloads.

## Run the Worker

From `backend/` in a separate terminal:

```powershell
cargo run -p omicx-worker
```

The Worker connects to PostgreSQL, verifies readiness, performs a bounded Redis health check, validates SMTP and outbox key configuration, logs dependency health, and starts the outbox loop. PostgreSQL failure exits non-zero; Redis failure reports `cache = "degraded"` and continues because outbox delivery is database-backed.

Worker behavior:

- Polls `email_outbox_claim` (atomic `FOR UPDATE SKIP LOCKED` claim with lease), decrypts matching-key rows, sends through SMTP, and marks delivered or schedules bounded retry; exhausted attempts become `terminal_failed` with a safe error code.
- Recovers abandoned leases after crashes/restarts; restarting the Worker does not duplicate already delivered rows.
- Periodically expires due Organizations invitations (`expire_organization_invitations`) and deletes delivered/terminal/expired outbox rows past retention.
- Processes WhatsApp outbound intents FIFO per conversation through the configured provider (`simulated` locally, `meta` when `WHATSAPP_PROVIDER_MODE=meta`), reaps expired WhatsApp outbound leases, marks ineligible suspended/disconnected queued sends, reconciles provider status/error callbacks, and hard-purges terminal activation-test content after 30 days while retaining minimized metadata. Ambiguous provider outcomes become Delivery Unknown and are never resent automatically.
- Validates `CHANNEL_CREDENTIALS_KEY`, `WHATSAPP_APP_SECRET`/`WHATSAPP_VERIFY_TOKEN` production requirements, and rejects `WHATSAPP_OUTBOUND_LEASE_SECONDS <= WHATSAPP_REQUEST_TIMEOUT_SECONDS` at startup.
- Logs only counts/status metrics and safe error classes; never logs recipients, tokens, decrypted payloads, channel access tokens, or provider credentials.
- Stops polling and closes its pool within `SHUTDOWN_GRACE_SECONDS` on Ctrl+C/SIGTERM.

## Run the dashboard and widget

From `frontend/`:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm dev:dashboard
pnpm dev:widget
```

Open `https://127.0.0.1:5173` for the dashboard and `http://127.0.0.1:5174` for the Website Chat widget. The dashboard uses a self-signed Vite certificate; accept the browser warning for local development. If the browser refuses the certificate, do not switch the API to insecure cookies—fix the local certificate acceptance instead.

The dashboard flow is real and English-only. Anonymous visitors to `/` see the public landing page, and `/docs` provides searchable public documentation of implemented functionality and current limitations. Start API and Worker before exercising email flows:

1. Create an account at `/register`; the API enqueues an encrypted verification email.
2. Open the verification email delivered by the Worker in Mailpit and use its link. The URL token is removed via router replacement before verification completes.
3. Sign in at `/login`.
4. Create the initial BPO Organization at `/onboarding`.
5. Use `/dashboard` and `/workspace/...` for Overview, Client Businesses, Teams/Team Memberships, Members, Invitations, and Supervisor assignments according to the server-returned role and permissions.
6. Create an invitation as Owner/Administrator, open its Mailpit link at `/accept-invitation` (or sign in with an existing invited account), and accept. Scope and role constraints apply as documented in [`../architecture/step-03-workspace-and-access.md`](../architecture/step-03-workspace-and-access.md).
7. Use `/forgot-password` and `/reset-password` to exercise recovery; old sessions are revoked after reset.
8. As Owner/Administrator use `/channels` to create/configure/activate Website Chat and direct Meta WhatsApp Cloud API connections (including safe one-time activation code display and confirmed disconnect). Use `/inbox` and `/routing-exceptions` as appropriate for the signed-in role. Local webhook simulation and deterministic provider commands are in [`step-04-channel-setup-and-simulation.md`](step-04-channel-setup-and-simulation.md).

If the API is temporarily unavailable or returns `503` while restoring `/me`, the dashboard preserves the current route/authenticated state where available and shows a retryable recovery panel instead of treating the session as anonymous. Only HTTP `401` returns to sign-in.

The widget starts in English, can switch to Arabic (`العربية`) using the language buttons, and updates `lang`, `dir="rtl"`, and translated UI text. The widget is now connected to the Step 04 public API: it stores visitor tokens only through the validated host bridge/first-party storage, polls messages, shows a test-mode banner during activation, displays a generic unavailable state without leaking configuration for suspended/disconnected/inactive channels, and requires an explicit new chat after session expiry. Typing indicators, read receipts, attachments, offline forms, and business-hours automation remain intentionally excluded from V1.0.

Official OMICX brand assets live in `frontend/apps/dashboard/public/brand/` and `frontend/apps/widget/public/brand/` as unchanged copies from the supplied official SVG package. Do not redraw or reformat them; design tokens, component rules, accessibility/motion expectations, and visual review criteria are documented in [`../design/brand-and-frontend-guidelines.md`](../design/brand-and-frontend-guidelines.md).

Production-style local builds:

```powershell
pnpm build
pnpm --filter @omicx/dashboard preview
pnpm --filter @omicx/widget preview
```

The dashboard preview at `https://127.0.0.1:4173` is a static build smoke check. It has no API proxy, so use the Vite development server for the full authentication/workspace flows. The widget preview remains a UI smoke check.

Regenerate OpenAPI artifacts after changing backend API contracts:

```powershell
# From repository root
Set-Location backend
cargo run -p omicx-api --bin generate-openapi -- ../contracts/openapi/openapi.json

Set-Location ../frontend
pnpm generate:api
```

The frontend generator is `swagger-typescript-api` because TypeScript 7.1 removed the legacy JavaScript compiler API used by older generators. It writes `frontend/packages/api-client/src/generated/api.ts`; do not edit that file by hand. Generated files are excluded from Biome formatting/linting.

## Verification commands

From `backend/` with PostgreSQL, Redis, and the provisioned runtime role available:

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

From repository root:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
```

See [`testing.md`](testing.md) for test coverage, fresh PostgreSQL 17 migration verification, live integration checks, the Redis outage drill, visual review expectations, and CI/security workflow details.

## Stop or reset local infrastructure

Stop only the OMICX project while keeping data volumes:

```powershell
docker compose -f infrastructure/docker/compose.yaml down
```

To also delete only the OMICX development volumes (destructive to local OMICX data):

```powershell
docker compose -f infrastructure/docker/compose.yaml down -v
```

Never use broad cleanup commands that remove unrelated containers, volumes, or networks. When Docker reports a port conflict, inspect only the conflicting listener and the OMICX project; do not stop unrelated `docker-*` containers.

## Troubleshooting

- **`password authentication failed for user "omicx_app"`**: the role was not provisioned. Run the provisioning command above or recreate only the OMICX volume.
- **`permission denied for table ...`**: the runtime URL is probably using the migration role or the migration grants were not applied. Run `omicx-migrate` with `MIGRATION_DATABASE_URL` and confirm `DATABASE_URL` uses `omicx_app`.
- **Browser does not store the session cookie**: use the HTTPS dashboard URL. `__Host-` cookies require `Secure`, `Path=/`, and no `Domain`; local HTTP cannot satisfy those rules.
- **Verification/reset/invitation email is missing**: confirm `omicx-worker` is running, check Mailpit at `http://127.0.0.1:8025`, and inspect Worker logs/outbox status. A key ID mismatch or exhausted retries becomes a safe terminal failure; do not inspect or copy raw tokens into logs or issue reports.
- **API fails startup with missing email payload key in production**: set explicit `EMAIL_PAYLOAD_ENCRYPTION_KEY_ID` and base64 32-byte `EMAIL_PAYLOAD_ENCRYPTION_KEY` for both API and Worker. Do not use development defaults in production.
- **Authentication or invitation preview/accept returns `503` while `/health/ready` is `200`**: Redis is degraded. Restore Redis; do not disable rate limiting to work around the outage.
- **Employee action returns `403` or `409`**: check the server-returned role/permissions and conflict code. Examples: `last_active_owner`, `scope_conflict`, `supervisor_cannot_join_team`, `invitation_email_occupied`, `organization_exists`, `conversation_claim_forbidden`, `invalid_conversation_handler`, `reply_window_closed`, `channel_disconnected`. The UI explains these errors; resolve scope conflicts rather than retrying blindly.
- **WhatsApp webhook signature fails locally**: confirm the HMAC is computed over the exact raw JSON bytes using `WHATSAPP_APP_SECRET` and sent as lowercase `sha256=<hex>` in `X-Hub-Signature-256`; do not pretty-print or re-encode the body between signing and sending. See the signed helper in `step-04-channel-setup-and-simulation.md`.
- **WhatsApp replies remain queued or fail in simulated mode**: confirm `omicx-worker` is running and `WHATSAPP_PROVIDER_MODE=simulated` (development only). Use `[sim:reject]`, `[sim:retry]`, or `[sim:ambiguous]` prefixes to exercise failed/retryable/ambiguous outcomes; remove the prefix for normal acceptance. Never use simulated mode in production.
- **Channel key or webhook configuration fails production startup**: set explicit `CHANNEL_CREDENTIALS_KEY_ID`, base64 32-byte `CHANNEL_CREDENTIALS_KEY`, `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN`, and `WHATSAPP_PROVIDER_MODE=meta` in the deployment secret configuration; do not use development defaults.
