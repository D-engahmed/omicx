# OMICX

OMICX is a multi-tenant customer support and business messaging platform. This repository contains the Step 01 foundation: a runnable Rust/Axum API, a Rust Worker, an explicit migration binary, a React/TypeScript staff dashboard and bilingual Website Chat widget, local PostgreSQL/Redis-compatible infrastructure, automated tests, and CI.

Product requirements and architecture decisions live in [`docs/PRD.md`](docs/PRD.md), [`docs/GLOSSARY.md`](docs/GLOSSARY.md), and the canonical decision log in [`docs/adr/`](docs/adr/README.md).

## Step 01 scope

Implemented:

- Rust Edition 2024 workspace with:
  - `omicx-runtime`: typed configuration, secret-redacted debugging, PostgreSQL/SQLx access, Redis-compatible cache client, tracing setup, shutdown signal handling.
  - `omicx-api`: Axum HTTP API with liveness/readiness endpoints, OpenAPI contract, request/correlation IDs, timeout handling, allowlisted CORS, security headers, safe errors, and graceful shutdown.
  - `omicx-worker`: dependency health checks, PostgreSQL required, Redis degradation tolerated, bounded graceful shutdown; no business jobs or busy loop.
  - `omicx-migrate`: dedicated migration binary; API and Worker startup never apply migrations.
- PostgreSQL 17 foundation migration with SQLx migration metadata.
- React 19 + TypeScript 7.1 + Vite 8 frontend workspace:
  - `@omicx/dashboard`: English staff dashboard foundation shell.
  - `@omicx/widget`: English/Arabic Website Chat widget shell with RTL document updates and logical CSS properties.
  - `@omicx/shared` and `@omicx/api-client` workspace packages.
- Version-pinned local Docker Compose infrastructure on loopback ports.
- Rust, React, OpenAPI contract, and Worker/API lifecycle tests.
- GitHub Actions CI with disposable PostgreSQL 17 and Redis 8.2.13 services.

Not implemented by design in Step 01:

- Authentication, Organizations, Customers, Conversations, messaging, WhatsApp, notifications, billing, retention jobs, or any other Step 02+ domain feature.
- Fake endpoints, sample business data, or empty future-domain modules.
- Production application Dockerfiles or production deployment packaging.

Out of scope for this bootstrap working session: cloud provisioning, remote repository creation, commits/pushes, or deployment.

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
| PostgreSQL image | `postgres:17.12-alpine` |
| PostgreSQL image digest | `sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325` |
| Redis OSS image | `redis:8.2.13-alpine` (Redis OSS 8.2.13) |
| Redis image digest | `sha256:c2f846a0f0768d6b8049518442de3de14b71e07e12a1450fcb2573602ac0dcf3` |
| Node.js | `22.23.5` |
| pnpm | `10.13.1` |
| React / React DOM | `19.3.1` |
| TypeScript | `7.1.2` |
| Vite | `8.4.4` |
| `@vitejs/plugin-react` | `6.3.1` |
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
| API | `127.0.0.1:8080` |
| Dashboard dev server | `127.0.0.1:5173` |
| Widget dev server | `127.0.0.1:5174` |
| Dashboard preview | `127.0.0.1:4173` |
| Widget preview | `127.0.0.1:4174` |

The original proposed Redis port `56379` falls inside the Windows TCP exclusion range `56292-56391` on the development host. The approved fallback is `127.0.0.1:55433`, which is verified free and outside excluded ranges. The existing unrelated containers on `5432` and `6379` are not used, stopped, modified, or removed.

## Quick start

Prerequisites: Rust `1.100.1` (rustup reads `backend/rust-toolchain.toml`), Node.js `22.23.5`, pnpm `10.13.1`, Docker with Compose v2+.

```powershell
# 1. From the repository root: start infrastructure and configure local env
docker compose -f infrastructure/docker/compose.yaml up -d --wait
Copy-Item .env.example .env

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

Smoke checks:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
```

Detailed setup, environment variables, ports, migration flow, and Windows notes: [`docs/development/local-development.md`](docs/development/local-development.md).

## Verification

Backend (PostgreSQL and Redis must be running; values below match `.env.example`):

```powershell
cd backend
$env:DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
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
│   ├── migrations/0001_foundation.sql
│   ├── crates/omicx-runtime/
│   └── apps/{api,migrate,worker}/
├── contracts/openapi/openapi.json
├── docs/
│   ├── PRD.md and GLOSSARY.md
│   ├── adr/ (canonical decision log, ADR-0001 through ADR-0013)
│   ├── architecture/step-01-foundation.md
│   └── development/{local-development.md,testing.md}
├── frontend/
│   ├── package.json / pnpm-lock.yaml / pnpm-workspace.yaml
│   ├── apps/{dashboard,widget}/
│   └── packages/{api-client,shared}/
└── infrastructure/docker/compose.yaml
```

## Foundation guarantees

- **PostgreSQL is mandatory** for API and Worker readiness. `/health/ready` returns HTTP `503` when PostgreSQL is unreachable, while still reporting Redis state.
- **Redis is non-authoritative and optional at runtime.** `/health/ready` reports `cache: "ok"` or `cache: "degraded"`, and remains HTTP `200` when PostgreSQL is healthy. API and Worker start and operate with a degraded cache.
- **Migrations are explicit.** Only `omicx-migrate` (and migration tests) call SQLx migrations. API and Worker never auto-migrate.
- **Logs avoid secrets.** Database/Redis URLs are redacted in debug output and never logged. Request logs include method, path only (no query string), status, latency, request ID, and correlation ID. Headers and bodies are not logged.
- **Safe API errors.** Unknown routes and methods return consistent JSON errors; handler panics are caught and returned as a generic `500` JSON response; timeout responses use JSON.
- **Loopback-only local services.** Compose publishes PostgreSQL and Redis only on `127.0.0.1` with named volumes.
