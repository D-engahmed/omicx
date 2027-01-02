# OMICX

OMICX is a multi-tenant customer support and business messaging platform. This repository contains the Step 01 foundation plus the Step 02 identity/security remediation, Step 03 Organization Workspace and Access Management milestone, Step 04 Channels and Conversation Core vertical slice, Step 05 Realtime Notifications and Website Chat Delivery, and Step 06 Supervisor Operations and Operational Reporting: a runnable Rust/Axum API, a Rust Worker, an explicit migration binary, a React/TypeScript staff dashboard with an anonymous landing page, searchable public documentation, channel administration, an operational inbox with a Notification center and durable realtime updates, supervisor live queues and operational summary reporting, the connected bilingual Website Chat widget with host loader and realtime message delivery, official OMICX brand assets, local PostgreSQL/Redis/Mailpit infrastructure, automated tests, and CI.

Product requirements and architecture decisions live in [`docs/PRD.md`](docs/PRD.md), [`docs/GLOSSARY.md`](docs/GLOSSARY.md), and the canonical decision log in [`docs/adr/`](docs/adr/README.md). Implementation and audit evidence live in:

- [`docs/architecture/step-02-identity-and-organization.md`](docs/architecture/step-02-identity-and-organization.md)
- [`docs/architecture/step-02-security-remediation.md`](docs/architecture/step-02-security-remediation.md)
- [`docs/architecture/step-03-workspace-and-access.md`](docs/architecture/step-03-workspace-and-access.md)
- [`docs/architecture/step-04-channels-conversation-core.md`](docs/architecture/step-04-channels-conversation-core.md)
- [`docs/architecture/step-04-gap-matrix.md`](docs/architecture/step-04-gap-matrix.md)
- [`docs/architecture/step-05-realtime-notifications.md`](docs/architecture/step-05-realtime-notifications.md)
- [`docs/architecture/step-05-gap-matrix.md`](docs/architecture/step-05-gap-matrix.md)
- [`docs/architecture/step-06-supervisor-operations-reporting.md`](docs/architecture/step-06-supervisor-operations-reporting.md)
- [`docs/architecture/step-06-gap-matrix.md`](docs/architecture/step-06-gap-matrix.md)
- [`docs/security/repository-hardening.md`](docs/security/repository-hardening.md)
- [`docs/security/step-04-audit-and-threat-model.md`](docs/security/step-04-audit-and-threat-model.md)
- [`docs/security/step-05-audit-and-threat-model.md`](docs/security/step-05-audit-and-threat-model.md)
- [`docs/security/step-06-audit-and-threat-model.md`](docs/security/step-06-audit-and-threat-model.md)
- [`docs/development/step-04-channel-setup-and-simulation.md`](docs/development/step-04-channel-setup-and-simulation.md)
- [`docs/development/step-05-realtime-local-testing.md`](docs/development/step-05-realtime-local-testing.md)
- [`docs/development/skills-report-step-05.md`](docs/development/skills-report-step-05.md)
- [`docs/development/skills-report-step-06.md`](docs/development/skills-report-step-06.md)
- [`docs/design/brand-and-frontend-guidelines.md`](docs/design/brand-and-frontend-guidelines.md)

The PRD product validation gate remains **NOT PROVIDED / NOT VERIFIED**; this repository does not invent validation results or claim Step 04/Step 05/Step 06 completes the V1 freeze gate. Live Meta verification, BPO validation, and legal review remain external gates and are not claimed. Step 04/Step 05/Step 06 distinguish locally implemented, locally tested, CI pending/verified, and externally unverified behavior.

## Implemented scope

### Step 02 identity and security remediation

- Public email + password registration with mandatory email verification.
- Argon2id password hashing, password policy enforcement, and timing-resistant unknown-account login.
- Opaque, server-managed sessions with hashed tokens, fixed `__Host-omicx_session` cookie attributes, idle and absolute expiry, independent revocation, and suspension-triggered revocation.
- Password recovery with 30-minute single-use hashed tokens and session revocation after reset.
- Split credential login lookup from non-credential account lookup; the runtime role has narrow grants, RLS, pinned `search_path` security-definer functions, and no direct credential/token hash reads.
- Durable encrypted transactional email outbox (`aes-gcm = "=0.10.3"`, AES-256-GCM with unique nonces and authenticated metadata) integrated with `omicx-worker`: atomic claim/lease, bounded retries, abandoned-job recovery, terminal failures, expiry/cleanup, restart idempotency, and safe metrics. API requests never call SMTP synchronously.
- Append-only `audit_events` history with mutation/truncate triggers, no runtime DML, server-derived actor/Organization, and allowlisted safe metadata for all security-relevant auth/workspace events.
- Redis-backed fail-closed rate limiting for authentication/recovery and public invitation preview/accept endpoints, strict Origin validation for unsafe `/api/v1/` requests, non-credentialed CORS, restrictive `Referrer-Policy`, and browser URL token cleanup without reload.
- Dashboard session state distinguishes loading/anonymous/authenticated/unavailable; only HTTP `401` means unauthenticated, while temporary failures preserve context and offer retry.

### Step 03 Organization Workspace and Access Management

- Atomic creation of a BPO Organization and its initial `owner` / `active` Organization Membership.
- Client Businesses: exactly one Organization, composite constraints, IANA timezone defaulting to `Africa/Cairo`, active/archived lifecycle field, create/list/read/update.
- Teams: exactly one Client Business and Organization with composite foreign keys preventing cross-Organization links; create/list/read/update. Archival/restore transitions are deferred.
- Organization Memberships: roles `owner`, `administrator`, `supervisor`, `support_agent`; states `active`, `suspended`, `removed`; multiple Owners allowed; Owner promote/demote with database-enforced last-active-Owner invariant; Administrator cannot modify Owners/Administrators; removal is terminal; suspension/removal reconciles dependent scopes with audit history.
- Team Memberships: same-Organization composite FKs, active Membership required, Support Agents may join multiple Teams, Owner/Administrator membership optional, Supervisors cannot join Teams, historical attribution retained on deactivate/remove.
- Supervisor-to-Client-Business assignments: separate table, same-Organization, active Supervisor Membership required, multiple Client Businesses allowed, assigned-business read scope; no Team Membership or customer-facing reply permission.
- Organization Invitations: 7-day expiry, single-use 256-bit opaque token stored only as SHA-256 hash, role-specific relational scope storage, Owner/Administrator restrictions (Owner cannot directly invite Owner; Administrator limited to Supervisor/Support Agent invitations), resend token rotation, revocation, encrypted outbox delivery, atomic existing-account/new-account acceptance, occupying-Membership conflict handling, and immutable scope at runtime.
- Real English-only dashboard workspace UI for Overview, Client Businesses, Teams and Team Memberships, Members/roles/states, Invitations, Supervisor assignments, and `/accept-invitation`, with server-derived permissions, conflict/expiry explanations, loading/empty/error states, accessibility, and duplicate-submit prevention.
- Official OMICX brand integration and frontend redesign: official SVG logo/icon assets copied unchanged, Navy (`#172B4D`) / Blue (`#2457C5`) design tokens, an anonymous landing page at `/` with implemented-scope-only copy and real CTAs, public searchable documentation at `/docs`, split navy/white authentication and onboarding panels, a navy workspace shell with responsive mobile navigation, and a restyled bilingual widget shell preserving English/Arabic, LTR/RTL, metadata, and tests.
- Forward-only migration `0008_step03_client_business_timezone_fix.sql` qualifies the `pg_timezone_names` lookup in `create_client_business()` to resolve the output-column `name` ambiguity while preserving authorization, validation, defaults, grants, security-definer ownership, pinned `search_path`, and audit behavior.
- Generated OpenAPI contract and TypeScript API client types, contract tests, and CI drift checks.

### Step 04 Channels and Conversation Core

- Website Chat and direct Meta WhatsApp Cloud API Channel Connections only: one Client Business and one default receiving Team per connection; lifecycle `draft` → `pending_verification` → `active`, plus `suspended` and `disconnected`.
- Credentials encrypted at rest with a dedicated channel credential key and channel-bound AAD, never returned by API responses or logged, and removed on disconnect. Only Owners/Administrators configure channels; runtime uses the `omicx_app` role with RLS and narrow security-definer grants.
- Website Chat public API with exact allowed HTTPS origin validation, hashed 256-bit visitor tokens refreshed only on session/send, route-specific body limits, Redis rate limits, bilingual English/Arabic RTL/LTR widget, validated first-party `postMessage` bridge, and generic unavailable state without configuration leakage for suspended/disconnected/inactive connections.
- Direct Meta webhook verification handshake, constant-time `X-Hub-Signature-256` validation over raw bodies, strict parsing, tenant resolution through stored connection configuration, durable dedupe before acknowledgement, status/error correlation, and terminal Routing Exceptions for unknown/unmatched/invalid/disconnected/suspended events.
- WhatsApp activation with an authorized test recipient, single-use 10-minute hashed code shown once, signed test inbound creating a flagged Test Identity/Conversation, eligible handler reply through the normal outbound pipeline, and activation only on matching `delivered`/`read` status. Website Chat activation requires a real flagged test conversation answered and resolved.
- Customer/Visitor identities, Conversations, Messages, assignment/claim/handoff/return/transfer rules, terminal `resolved` state, at most one non-resolved conversation per identity/connection, same-Client-Business Team transfers, and server-authoritative 24-hour WhatsApp customer service window derived from the original inbound timestamp.
- ADR-0004 outbound reliability: persist intent first, FIFO per-conversation queue, one unresolved WhatsApp attempt, provider acceptance ≠ delivery, conservative `Delivery Unknown` for ambiguous outcomes, no automatic resend, explicit assigned-handler Retry as a new attempt or Skip and Continue with audited decisions, lease > request timeout, concurrent-worker claim recheck via message-row locking, and development-only deterministic simulated provider.
- Operational English-only dashboard `/channels`, `/inbox`, `/inbox/:conversationId`, and `/routing-exceptions` pages with permission-aware actions, explicit confirmations for retry/resolve/disconnect, loading/empty/error states, and preserved OMICX brand/design tokens.
- Forward-only migrations `0009`-`0013` (including the outbound-claim concurrency fix), regenerated OpenAPI contract and TypeScript client, Step 04 end-to-end/unit/UI tests, audit/threat-model/gap-matrix docs, local channel setup and webhook simulation guide, and safe development env placeholders.

### Step 05 Realtime Notifications and Website Chat Delivery

- Persisted per-Membership Notification inbox using the six PRD §5.7 categories (`conversation_queue`, `conversation_assigned`, `conversation_transferred`, `inbound_message`, `outbound_intervention`, `channel_health_failure`), unread count, idempotent mark-one/mark-all-read, Organization/Membership composite constraints, RLS/narrow grants, and identifier-only metadata with no message bodies, tokens, credentials, or PII.
- ADR-0010 durable per-Membership realtime event streams with monotonic sequences written atomically with business changes, dedupe/idempotency constraints, cursor replay/pagination/gap detection/acknowledgement, seven-day event retention with explicit `resync_required`, and current authorization on every event/link.
- Redis Pub/Sub used only for ephemeral wake-up IDs/sequences; Redis outages never lose durable Notifications/events. Worker pending-wake publishing, periodic PostgreSQL reconciliation, and authenticated safe realtime health telemetry recover missed wake-ups.
- Staff WebSocket `/api/v1/realtime/ws` using the existing session cookie, exact Origin validation, current Membership/role/Team/Supervisor/Client-Business revalidation with `4401`/`4403` closes, bounded handshake/frame/timeout/connection limits, bounded/authorized scope hints, and no long-lived credentials in URLs.
- Dashboard Notification center (bell/unread badge, inbox panel, loading/empty/error states, read/unread actions, authorized navigation, Inbox invalidation without full reload) and ADR-0010 multi-tab coordination (Web Locks leader, BroadcastChannel follower updates, IndexedDB shared cursor, safe failover, conservative tab-isolated fallback).
- Website Chat realtime scoped to one authorized Conversation via short-lived single-use hashed tickets with exact host-origin equality, identifier-only `conversation_id`/`message_id` frames, canonical public-API message fetch/merge/dedupe/ordering, cursor recovery, translated English/Arabic RTL/LTR status, token expiry/resolved semantics, and bounded polling fallback; no typing indicators, read receipts, or attachments.
- Forward-only migration `0014_step05_notifications_realtime.sql` with bounded, idempotent, concurrent-safe retention deleting only expired Notifications (90 days), realtime events (7 days), and expired visitor tickets using database time, run by the existing Worker loop. Full ADR-0011 scheduler is not implemented.
- Regenerated OpenAPI contract/TypeScript client, Step 05 backend integration/WebSocket/Redis-outage/retention tests, dashboard/widget realtime tests, architecture/security/local-testing/skills/gap-matrix docs, and a non-blocking baseline audit remediation (`AUD-05-01`: canonical `Permission::ALL` and `/me` projection).

### Step 06 Supervisor Operations and Operational Reporting

- Forward-only migration `0015_step06_supervisor_operations_reporting.sql`: adds `conversations.unassigned_since` with backfill/consistency constraint and trigger resetting the queue clock on assignment loss, return-to-queue/reopen, Team transfer (including already-unassigned transfer), and Pending-to-Open reopening; adds partial reporting indexes and pinned-`search_path` security-definer reporting functions with `PUBLIC` revoked and only four execute-granted to `omicx_app`.
- `GET /api/v1/operations/live` returns active authorized Client Business/Team queues, unassigned and delayed Open Conversation lists capped at 500 matching rows total with an explicit `truncated` signal, and current individually assigned Open+Pending workload. `GET /api/v1/operations/summary?from=YYYY-MM-DD&to=YYYY-MM-DD` returns all authorized Client Businesses (archived for historical cohorts with empty current workload), local period UTC bounds, FRT cohort count/answered/unanswered/average, current delayed count, and nested current workload.
- Server-side authorization requires `Permission::ViewOperations` (Owner, Administrator, Supervisor only), derives scope from the active Platform Membership and active Supervisor Client Business assignments, enforces Organization isolation/RLS, and returns zero rows from direct SQL calls under Support Agent context. No reporting endpoint accepts a Client Business, Team, or Organization selector from the client.
- PRD §5.8 metric definitions: Delayed Conversation is Open and either unassigned for strict `> 15` minutes or with latest qualifying inbound unanswered by a successful Agent reply for strict `> 60` minutes; Agent Workload is non-test Open plus Pending individually assigned Conversations; FRT is first qualifying inbound Message to first successful outbound Agent text reply (WhatsApp `sent`/`delivered`/`read`; Website Chat `delivered`), with Test Conversations and duplicate/non-qualifying events excluded. Period bounds use each Client Business's IANA timezone converted to UTC half-open intervals.
- Dashboard `/operations` page with permission-gated navigation, 30-second visible-only live polling plus manual/focus/online/visibility/realtime-invalidation coalesced refresh, summary period form defaulting to the viewer's local last seven days with client validation and server error display, preserved data with retry on failure, timezone-aware timestamps, truncation warnings, accessible tables/lists/metric-definition cards, and responsive styling.
- Server-side `js-yaml` toolchain override upgraded to patched `4.3.3` to remediate `GHSA-2xrw-5p2q-h55j` / `CVE-2026-162278`; both production and all-dependency frontend audits plus Rust audit clean locally (see [`docs/security/repository-hardening.md`](docs/security/repository-hardening.md) and [`docs/development/testing.md`](docs/development/testing.md)).
- Regenerated OpenAPI contract and TypeScript client exports for Step 06, backend unit/integration tests, dashboard component tests covering permissions/live/summary/validation/failure recovery, architecture/gap-matrix/security/skills docs. Audit Log UI, full maintenance scheduler, custom report builder, scheduled reports, and CSV/PDF export remain absent.

### Brand and frontend guidelines

- The official OMICX SVG package is the sole source for logo, symbol, favicon, and app-icon assets; assets are copied unchanged and never redrawn. Only runtime assets are committed; reference archives are not tracked.
- Reusable React surfaces, CSS token modules, accessibility rules, motion/reduced-motion expectations, copy boundaries, responsive targets, and visual review evidence are documented in [`docs/design/brand-and-frontend-guidelines.md`](docs/design/brand-and-frontend-guidelines.md).
- Public landing and documentation copy describes only implemented functionality and explicitly states current limitations. Implemented Website Chat/WhatsApp/inbox behavior is described accurately; Instagram, Messenger, email, SMS, voice, BSPs, templates, campaigns, advanced analytics/export, billing, automation, and AI tools remain unimplemented and are not claimed. No fake business data is shown.

### Out of scope / deferred

- Deferred from Step 03: Client Business/Team archive and restore transitions and archive-dependent constraints, multi-Organization occupying Memberships or Organization switching, email changes, account deletion/export, SSO/MFA/passkeys, and bulk/custom-duration invitations.
- Out of scope for V1.0 and intentionally absent: Instagram, Messenger, email, SMS, voice, BSPs, Embedded Signup, templates/campaigns, AI/chatbots/workflow automation, billing/Paymam, client portal, attachments, typing indicators/read receipts/presence, offline forms, business-hours automation, round-robin assignment, Routing Exception replay, Visitor-to-Customer handoff, customer timeline, Audit Log UI, custom report builder, scheduled report delivery, CSV/PDF export, SLA timers, platform-admin features, tenant impersonation, push/sound/email/SMS/digest notifications, and Notification preferences.
- Production application Dockerfiles/deployment packaging, live Meta verification, BPO validation, and legal review are not part of this repository milestone and are not claimed.

## Pinned technology versions

| Area | Version |
| --- | --- |
| Rust (local installed toolchain) | `1.100.1` (`1.100.1-x86_64-pc-windows-msvc`) |
| Rust edition | `2024` |
| Axum | `0.8.9` |
| Tokio | `1.54.2` |
| SQLx | `0.9.1` |
| Redis Rust crate | `1.8.5` |
| utoipa | `6.0.0` |
| Argon2 password hashing | `argon2 0.5.3` |
| Outbox payload encryption | `aes-gcm 0.10.3` |
| SMTP email | `lettre 0.11.26` |
| Meta HTTP client | `reqwest 0.12.28` (`rustls-tls`, JSON, redirects disabled) |
| PostgreSQL image | `postgres:17.12-alpine` |
| PostgreSQL image digest | `sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325` |
| Redis OSS image | `redis:8.2.13-alpine` (Redis OSS 8.2.13) |
| Redis image digest | `sha256:c2f846a0f0768d6b8049518442de3de14b71e07e12a1450fcb2573602ac0dcf3` |
| Mailpit image | `axllent/mailpit:v1.35.1` |
| Mailpit image digest | `sha256:1f1a10999bb1ff72519f4d2693b1e08d878dd90f3beeb6abb5ecf1889f960721` |
| Node.js | `22.23.5` |
| pnpm | `10.13.1` |
| React / React DOM | `19.3.1` |
| TypeScript | `7.1.2` |
| Vite | `8.4.4` |
| `@vitejs/plugin-react` | `6.3.1` |
| `@vitejs/plugin-basic-ssl` | `2.3.0` |
| React Router | `8.5.5` |
| i18next / react-i18next | `27.2.15` / `18.0.4` |
| Vitest | `5.1.2` |
| Testing Library React / jest-dom | `16.3.3` / `8.0.0` |
| Biome | `2.6.11` |
| OpenAPI client generator | `swagger-typescript-api` `13.15.0` |

Exact Rust dependency versions are pinned in [`backend/Cargo.toml`](backend/Cargo.toml) and resolved in [`backend/Cargo.lock`](backend/Cargo.lock). Frontend dependency versions are pinned in the workspace manifests and resolved in [`frontend/pnpm-lock.yaml`](frontend/pnpm-lock.yaml). Docker images are pinned to exact patch versions and immutable digests in [`infrastructure/docker/compose.yaml`](infrastructure/docker/compose.yaml). `js-yaml` is overridden to patched `4.3.3` for the development-only generator toolchain (`GHSA-2xrw-5p2q-h55j` / `CVE-2026-162278`); both frontend audit scopes and `cargo audit` were clean locally on 2027-01-02 after that override (details, local registry TLS mirror note, and historical network notes in [`docs/security/repository-hardening.md`](docs/security/repository-hardening.md)).

The project type-checks with TypeScript `7.1.2`. TypeScript 7 removed the legacy JavaScript compiler API that older OpenAPI generators rely on, so API types are generated with `swagger-typescript-api` (which bundles its own generator toolchain) from the committed OpenAPI contract.

## Local ports

| Service | Address |
| --- | --- |
| PostgreSQL 17 | `127.0.0.1:55432` |
| Redis-compatible cache | `127.0.0.1:55433` |
| Mailpit SMTP | `127.0.0.1:1025` |
| Mailpit web UI | `http://127.0.0.1:8025` |
| API | `127.0.0.1:8080` |
| Dashboard dev server | `https://127.0.0.1:5173` |
| Widget dev server | `http://127.0.0.1:5174` |
| Dashboard preview | `https://127.0.0.1:4173` |
| Widget preview | `http://127.0.0.1:4174` |

The original proposed Redis port `56379` falls inside the Windows TCP exclusion range `56292-56391` on the development host. The approved fallback is `127.0.0.1:55433`, which is verified free and outside excluded ranges. Existing unrelated containers on `5432` and `6379` are not used, stopped, modified, or removed.

## Quick start

Prerequisites: Rust `1.100.1` (rustup reads `backend/rust-toolchain.toml`), Node.js `22.23.5`, pnpm `10.13.1`, Docker with Compose v2+, and a browser that can accept the local Vite certificate.

```powershell
# 1. From the repository root: start infrastructure and configure local env
docker compose -f infrastructure/docker/compose.yaml up -d --wait
Copy-Item .env.example .env

# Existing Step 01 volumes do not rerun init scripts. Provision the runtime role once:
Get-Content .\infrastructure\docker\postgres\init\001_app_role.sql -Raw |
  docker compose -f infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d omicx -v ON_ERROR_STOP=1

# Terminal 1, from repository root: backend/rust-toolchain.toml selects Rust 1.100.1
Set-Location backend
cargo run -p omicx-migrate
cargo run -p omicx-api

# Terminal 2, from repository root: run the Worker (required for email outbox delivery)
Set-Location backend
cargo run -p omicx-worker

# Terminal 3, from repository root: run the frontends
Set-Location frontend
pnpm install --frozen-lockfile
pnpm generate:api
pnpm dev:dashboard
pnpm dev:widget
```

Open `https://127.0.0.1:5173` for the dashboard (accept the self-signed development certificate), `http://127.0.0.1:5174` for the widget, and `http://127.0.0.1:8025` for Mailpit. Anonymous visitors to `/` see the public landing page and can read `/docs`; authenticated users continue to `/onboarding` or `/workspace`; Owners, Administrators, and Supervisors can open `/operations` for live operations and summary reporting. Verification, reset, and invitation emails are encrypted in the transactional outbox by the API and delivered by the Worker to Mailpit; if the Worker is not running, no email is delivered. The `.env.example` runtime URL uses `omicx_app`; migrations use `MIGRATION_DATABASE_URL` for the schema-owning role. Never run the API or Worker as the migration role.

Smoke checks:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
```

Detailed setup, environment variables, encrypted outbox/channel key handling, ports, role provisioning, migration flow, and the identity/workspace walkthrough: [`docs/development/local-development.md`](docs/development/local-development.md). Step 04 channel setup, local seed scenario, webhook simulation, safe credential guidance, and the deterministic provider harness: [`docs/development/step-04-channel-setup-and-simulation.md`](docs/development/step-04-channel-setup-and-simulation.md). Step 05 realtime/notification local testing, Redis-outage recovery, multi-tab, Website Chat realtime, and bounded-retention checks: [`docs/development/step-05-realtime-local-testing.md`](docs/development/step-05-realtime-local-testing.md).

## Verification

Backend (PostgreSQL, Redis, and local SMTP values must be available; values below match `.env.example`):

```powershell
cd backend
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

Frontend:

```powershell
cd frontend
pnpm install --frozen-lockfile
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
pnpm audit --prod --audit-level high
pnpm audit --audit-level high
```

Infrastructure:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml ps
```

Local secret scan (gitleaks `8.30.1`):

```powershell
gitleaks git --no-banner --redact --exit-code 1 .
```

The repository contains one exact-fingerprint `.gitleaksignore` entry for the documented non-secret development placeholder in `.env.example`; there is no broad allowlist and scanning is not disabled. See [`docs/security/repository-hardening.md`](docs/security/repository-hardening.md) for classification details.

Test architecture, CI jobs, security workflow, and manual live integration expectations are documented in [`docs/development/testing.md`](docs/development/testing.md). Remote PR #3 CI and Security checks passed on 2026-12-22 (including `Dependency review` after enabling GitHub Dependency Graph); GitHub branch protection is not claimed to be enabled. Step 06 local verification is recorded in [`docs/development/testing.md`](docs/development/testing.md); remote CI/Security confirmation for the Step 06 branch/PR is not claimed in this document. Required manual settings, Dependency Graph/Dependency Review verification and fallback steps, the Rust static-analysis coverage note, and the advisory exception process are in [`docs/security/repository-hardening.md`](docs/security/repository-hardening.md). No advisory exceptions are currently required.

## Repository structure

```text
.
├── .env.example
├── .github/workflows/{ci.yml,security.yml}
├── backend/
│   ├── Cargo.toml / Cargo.lock
│   ├── rust-toolchain.toml
│   ├── migrations/{0001_foundation.sql,0002_identity_organizations.sql,0003_step02_security_remediation.sql,0004_step03_workspace_access.sql,0005_step03_hardening.sql,0006_step03_invitation_expiry.sql,0007_step02_outbox_claim_qualify.sql,0008_step03_client_business_timezone_fix.sql,0009_step04_channels_conversation_schema.sql,0010_step04_channel_and_website_functions.sql,0011_step04_conversation_functions.sql,0012_step04_outbound_webhook_functions.sql,0013_step04_outbound_claim_lock_message.sql,0014_step05_notifications_realtime.sql,0015_step06_supervisor_operations_reporting.sql}
│   ├── crates/omicx-runtime/
│   └── apps/{api,migrate,worker}/
├── contracts/openapi/openapi.json
├── docs/
│   ├── PRD.md and GLOSSARY.md
│   ├── adr/ (canonical decision log, ADR-0001 through ADR-0013)
│   ├── architecture/{step-01-foundation.md,step-02-identity-and-organization.md,step-02-security-remediation.md,step-03-workspace-and-access.md,step-04-channels-conversation-core.md,step-04-gap-matrix.md,step-05-realtime-notifications.md,step-05-gap-matrix.md,step-06-supervisor-operations-reporting.md,step-06-gap-matrix.md}
│   ├── design/brand-and-frontend-guidelines.md
│   ├── development/{local-development.md,testing.md,step-04-channel-setup-and-simulation.md,step-05-realtime-local-testing.md,skills-report-step-04.md,skills-report-step-05.md,skills-report-step-06.md}
│   └── security/{repository-hardening.md,step-04-audit-and-threat-model.md,step-05-audit-and-threat-model.md,step-06-audit-and-threat-model.md}
├── frontend/
│   ├── package.json / pnpm-lock.yaml / pnpm-workspace.yaml
│   ├── apps/{dashboard,widget}/
│   └── packages/{api-client,shared}/
└── infrastructure/docker/
    ├── compose.yaml
    └── postgres/init/001_app_role.sql
```

## Foundation guarantees

- **PostgreSQL is mandatory** for API and Worker readiness. `/health/ready` returns HTTP `503` when PostgreSQL is unreachable, while still reporting Redis state.
- **Redis is not authoritative, but sensitive actions fail closed.** `/health/ready` reports `cache: "ok"` or `cache: "degraded"` and remains HTTP `200` when PostgreSQL is healthy. Registration, login, verification, resend, recovery, reset, invitation preview/acceptance, and public Website Chat routes return a safe `503` while Redis is unavailable rather than bypassing rate limits.
- **Migrations are explicit and forward-only.** Only `omicx-migrate` (and migration tests) call SQLx migrations. API and Worker never auto-migrate. Historical migrations are not edited; runtime traffic uses `omicx_app`, not the schema-owning migration role.
- **Email delivery is transactional and encrypted.** Verification, reset, and invitation intents and their encrypted outbox rows commit with the database mutation; the Worker owns claim/lease/retry/expiry/cleanup. Outbox rows never store raw tokens in plaintext (only authenticated ciphertext); production requires explicit `EMAIL_PAYLOAD_ENCRYPTION_KEY_ID` and 32-byte base64 `EMAIL_PAYLOAD_ENCRYPTION_KEY`.
- **Messaging dispatch is durable and conservative.** Channel credentials use a separate encrypted key and are never returned; WhatsApp agent sends persist first and drain FIFO with one unresolved attempt at a time. Provider acceptance is not delivery; ambiguous outcomes become `delivery_unknown` and are never automatically resent. Recovery decisions are assigned-handler-only and audited. Production requires `WHATSAPP_PROVIDER_MODE=meta` and explicit `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN`, and channel credential key material; the simulated provider is development/test-only.
- **Public widget and webhook boundaries validate independently.** Website Chat bootstrap/session/messages validate exact stored host origins and opaque hashed visitor tokens; webhooks validate constant-time HMAC-SHA256 over raw bodies and dedupe/persist before acknowledgement. Suspended/disconnected/inactive Website Chat connections show no widget configuration. Staff dashboard remains English-only; widget supports English and Arabic RTL/LTR.
- **Identity and access are server-authoritative.** Session and recovery/invitation tokens are opaque, stored only as SHA-256 hashes, and validated in PostgreSQL. Session cookies are `__Host-`, `Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`, and have no `Domain`. Browser-supplied owner, role, Membership, permission, or Organization identifiers are never trusted for authorization. The dashboard derives navigation from server-returned permissions; the API and RLS enforce access.
- **Tenant isolation is enforced in depth.** RLS is enabled on identity/organization/workspace tables, tenant context is transaction-local, composite foreign keys prevent cross-Organization links, and runtime has narrow grants with no direct workspace/audit writes. Every security-definer function is audited for pinned `search_path`, revoked `PUBLIC`, and least privilege. Operational reporting additionally enforces `Permission::ViewOperations`, active Membership role, active Supervisor Client Business assignment, and Organization scope in both the API handler and security-definer SQL.
- **Audit history is append-only.** `audit_events` rejects update/delete/truncate and has no direct runtime DML; security and workspace mutations record transactional audit rows with allowlisted metadata and no tokens, credentials, hashes, bodies, or email content.
- **Email configuration fails safely.** Development uses Mailpit with a documented development-only payload key default. Production requires explicit SMTP sender configuration and TLS (`smtps://` or `smtp://` with `tls=required`) plus explicit outbox key ID and key; startup fails when required configuration is missing or insecure.
- **Browser token handling is hygienic.** Verification, reset, and invitation pages remove URL tokens with router replacement (preserving the route, without reload), handle missing/invalid/expired states, prevent StrictMode duplicate consumption, and document/send restrictive `Referrer-Policy: no-referrer`.
- **Logs avoid secrets.** Database/Redis/SMTP URLs and outbox keys are redacted in debug output and never logged. Request logs include method, path only (no query string), status, latency, request ID, and correlation ID. Headers, bodies, passwords, tokens, decrypted outbox payloads, and invitation/reset token values are not logged.
- **Safe API errors.** Unknown routes and methods return consistent JSON errors; handler panics are caught and returned as a generic `500` JSON response; timeout responses use JSON.
- **Loopback-only local services.** Compose publishes PostgreSQL, Redis, and Mailpit only on `127.0.0.1`; PostgreSQL and Redis use named volumes.
