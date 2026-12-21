# OMICX

OMICX is a multi-tenant customer support and business messaging platform. This repository contains the Step 01 foundation plus the Step 02 identity and organization milestone: a runnable Rust/Axum API, a Rust Worker, an explicit migration binary, a React/TypeScript staff dashboard, the bilingual Website Chat widget shell, local PostgreSQL/Redis/Mailpit infrastructure, automated tests, and CI.

Product requirements and architecture decisions live in [`docs/PRD.md`](docs/PRD.md), [`docs/GLOSSARY.md`](docs/GLOSSARY.md), and the canonical decision log in [`docs/adr/`](docs/adr/README.md). Step 02 implementation details are in [`docs/architecture/step-02-identity-and-organization.md`](docs/architecture/step-02-identity-and-organization.md).

## Step 02 scope

Implemented:

- Public email + password registration with mandatory email verification.
- Argon2id password hashing, password policy enforcement, and timing-resistant unknown-account login.
- Opaque, server-managed sessions with hashed tokens, idle and absolute expiry, independent revocation, and suspension-triggered revocation.
- Password recovery with 30-minute single-use hashed tokens and session revocation after reset.
- Atomic creation of a BPO Organization and its initial `owner` / `active` Membership.
- A real English-only dashboard flow for registration, verification, login, recovery, reset, onboarding, dashboard shell, and sign-out.
- Redis-backed, fail-closed rate limiting for all sensitive authentication and recovery endpoints.
- A provider-neutral email abstraction with SMTP delivery and local Mailpit capture.
- PostgreSQL RLS, a least-privilege runtime role, security-definer functions, and narrow tenant context.
- Generated OpenAPI contract and TypeScript API client types.

Not implemented in Step 02:

- Invitations, member administration, role changes, suspension/removal screens, email changes, SSO, MFA, or passkeys.
- Client Businesses, Teams, Channel Connections, Customers, Visitors, Conversations, messaging, WhatsApp, notifications, billing, retention jobs, or other later-domain features.
- Fake endpoints, sample business data, or empty future-domain modules.
- Production application Dockerfiles or production deployment packaging.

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
| SMTP email | `lettre 0.11.26` |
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

Exact Rust dependency versions are pinned in [`backend/Cargo.toml`](backend/Cargo.toml) and resolved in `backend/Cargo.lock`. Frontend dependency versions are pinned in the workspace manifests and resolved in `frontend/pnpm-lock.yaml`. Docker images are pinned to exact patch versions and immutable digests in [`infrastructure/docker/compose.yaml`](infrastructure/docker/compose.yaml).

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

The original proposed Redis port `56379` falls inside the Windows TCP exclusion range `56292-56391` on the development host. The approved fallback is `127.0.0.1:55433`, which is verified free and outside excluded ranges. The existing unrelated containers on `5432` and `6379` are not used, stopped, modified, or removed.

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

# Terminal 2, from repository root: run the Worker
Set-Location backend
cargo run -p omicx-worker

# Terminal 3, from repository root: run the frontends
Set-Location frontend
pnpm install --frozen-lockfile
pnpm generate:api
pnpm dev:dashboard
pnpm dev:widget
```

Open `https://127.0.0.1:5173` for the dashboard (accept the self-signed development certificate), `http://127.0.0.1:5174` for the widget, and `http://127.0.0.1:8025` for Mailpit. The `.env.example` runtime URL uses `omicx_app`; migrations use `MIGRATION_DATABASE_URL` for the schema-owning role. Never run the API or Worker as the migration role.

Smoke checks:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
```

Detailed setup, environment variables, ports, role provisioning, migration flow, the identity walkthrough, and Windows notes: [`docs/development/local-development.md`](docs/development/local-development.md).

## Verification

Backend (PostgreSQL and Redis must be running; values below match `.env.example`):

```powershell
cd backend
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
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
```

Infrastructure:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml ps
```

Test architecture, CI jobs, and manual verification expectations are documented in [`docs/development/testing.md`](docs/development/testing.md).

## Repository structure

```text
.
├── .env.example
├── .github/workflows/ci.yml
├── backend/
│   ├── Cargo.toml / Cargo.lock
│   ├── rust-toolchain.toml
│   ├── migrations/{0001_foundation.sql,0002_identity_organizations.sql}
│   ├── crates/omicx-runtime/
│   └── apps/{api,migrate,worker}/
├── contracts/openapi/openapi.json
├── docs/
│   ├── PRD.md and GLOSSARY.md
│   ├── adr/ (canonical decision log, ADR-0001 through ADR-0013)
│   ├── architecture/{step-01-foundation.md,step-02-identity-and-organization.md}
│   └── development/{local-development.md,testing.md}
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
- **Redis is not authoritative, but sensitive actions fail closed.** `/health/ready` reports `cache: "ok"` or `cache: "degraded"` and remains HTTP `200` when PostgreSQL is healthy. Registration, login, verification, resend, recovery, and reset return a safe `503` while Redis is unavailable rather than bypassing rate limits.
- **Migrations are explicit.** Only `omicx-migrate` (and migration tests) call SQLx migrations. API and Worker never auto-migrate. Runtime traffic uses `omicx_app`, not the schema-owning migration role.
- **Identity is server-authoritative.** Session and recovery tokens are opaque, stored only as SHA-256 hashes, and validated in PostgreSQL. Session cookies are `__Host-`, `Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`, and have no `Domain`. Browser-supplied owner, role, Membership, or Organization identifiers are never trusted for bootstrap authorization.
- **Tenant isolation is enforced in depth.** RLS is enabled on identity/organization tables, tenant context is transaction-local, and the runtime role has column-limited grants with no direct writes to Organizations or Memberships.
- **Email configuration fails safely.** Development uses Mailpit. Production requires explicit SMTP sender configuration and TLS (`smtps://` or `smtp://` with `tls=required`) and fails startup when configuration is missing or insecure.
- **Logs avoid secrets.** Database/Redis/SMTP URLs are redacted in debug output and never logged. Request logs include method, path only (no query string), status, latency, request ID, and correlation ID. Headers, bodies, passwords, and tokens are not logged.
- **Safe API errors.** Unknown routes and methods return consistent JSON errors; handler panics are caught and returned as a generic `500` JSON response; timeout responses use JSON.
- **Loopback-only local services.** Compose publishes PostgreSQL, Redis, and Mailpit only on `127.0.0.1`; PostgreSQL and Redis use named volumes.
