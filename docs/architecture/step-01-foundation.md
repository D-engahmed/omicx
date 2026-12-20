# Step 01 Foundation Architecture

Status: Implemented foundation baseline (Step 01).

This document describes the concrete Step 01 runtime and frontend structure. It is subordinate to the canonical decisions in [`docs/adr/`](../adr/README.md), especially ADR-0008 (technology stack and application architecture), ADR-0009 (Egyptian infrastructure fallback), and ADR-0013 (website chat visitor persistence and first-party storage). No Step 02 business domain is implemented here.

## Component overview

```text
Frontend workspace (no product-data fetching in Step 01)
  +-------------------------------+     +-------------------------------+
  | @omicx/dashboard (React)      |     | @omicx/widget (React)         |
  | English staff shell           |     | English/Arabic shell, RTL     |
  | links to OpenAPI via dev proxy|     | no API calls yet              |
  +---------------+---------------+     +-------------------------------+
                  |
                  | uses typed route metadata
                  v
  +-------------------------------+     +-------------------------------+
  | @omicx/api-client             |<----| contracts/openapi/openapi.json|
  | generated OpenAPI types       |     | generated from utoipa         |
  +-------------------------------+     +-------------------------------+

Backend runtime
  +------------------------------+
  | omicx-api (Axum, loopback)   |---- HTTP ---- future browser/API clients
  | /health/live, /health/ready, |      (only health/OpenAPI routes exist in Step 01)
  | /api/v1/openapi.json         |
  +----+--------------------+----+
       | SQLx               | Redis PING (future cache/wake-up use)
       v                    v
  +----+---------------+  +-+---------------------------+
  | PostgreSQL 17      |  | Redis OSS 8.2.13            |
  | durable source     |  | ephemeral, non-authoritative|
  +----+---------------+  +-----------------------------+
       ^
       | SQLx (explicit migrations)
  +----+---------------+
  | omicx-migrate      |
  +--------------------+

       ^
       | SQLx (health check; waits for shutdown)
  +----+---------------+
  | omicx-worker       |
  +--------------------+
```

All host-published development services bind to `127.0.0.1`. The dashboard link to `/api/v1/openapi.json` is served by the Vite development proxy to `127.0.0.1:8080`; the widget does not call the API in Step 01. Production deployment packaging and managed infrastructure selection are intentionally deferred.

## Rust workspace

Workspace root: `backend/Cargo.toml` (`resolver = "3"`, edition 2024, MSRV/Rust pinned to `1.100.1`). `backend/rust-toolchain.toml` pins the channel and includes `rustfmt` and `clippy`.

### `omicx-runtime`

Shared runtime capabilities used by API, Worker, and migrate binaries:

| Module | Responsibility |
| --- | --- |
| `config.rs` | Typed configuration loaded from environment variables with validation. URL values redact in `Debug` output. Production requires explicit `API_BIND_ADDR` and `CORS_ALLOWED_ORIGINS`, and requires JSON logging. Development-only defaults cover bind address, CORS origins, log format, connection pool size/timeouts, and shutdown grace. |
| `database.rs` | SQLx `PgPool` connection, bounded `SELECT 1` health check, and explicit `run_migrations` helper. Errors are intentionally generic so driver/DSN details and credentials are not surfaced. |
| `cache.rs` | Asynchronous `redis::Client` wrapper with bounded `PING` health checks. Returns `Healthy` or `Degraded`; never panics or terminates the process on outage. Redis is treated as ephemeral. |
| `telemetry.rs` | `tracing-subscriber` setup: human-readable `pretty` logs for development and structured JSON logs for production. |
| `shutdown.rs` | Cross-platform shutdown future: Ctrl+C on all platforms, plus SIGTERM on Unix. |
| `errors.rs` | Top-level safe `RuntimeError` used by binaries. |

### `omicx-api`

Binary: `omicx-api`. Entry point: `backend/apps/api/src/main.rs`. Library: `backend/apps/api/src/lib.rs`.

Startup order:

1. Load `.env` if present (problem details below).
2. Parse and validate typed `ApiConfig`.
3. Initialize tracing.
4. Connect to PostgreSQL and verify connectivity; failure exits non-zero with a safe error.
5. Construct the Redis client and perform a bounded health check. Redis failure logs a warning and continues.
6. Build the router and middleware.
7. Bind the listener (loopback by default in development) and serve until a shutdown signal.
8. Gracefully stop within `SHUTDOWN_GRACE_SECONDS` and close the PostgreSQL pool with the same bounded grace period.

Endpoints:

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/health/live` | Process liveness. Returns `200` with `{"status":"ok"}` without requiring dependencies. |
| `GET` | `/health/ready` | Readiness. Checks PostgreSQL and Redis independently. Returns `200` with `status: "ready"` when PostgreSQL is reachable; `503` with `status: "unavailable"` when PostgreSQL is unreachable. `checks.cache` is `"ok"` or `"degraded"`. Redis degradation alone never makes this endpoint return `503`. |
| `GET` | `/api/v1/openapi.json` | Serves the utoipa-generated OpenAPI 3.1 contract. |

Ready response shape:

```json
{
  "status": "ready",
  "checks": {
    "database": "ok",
    "cache": "ok"
  }
}
```

When PostgreSQL is unavailable, `status` is `"unavailable"`, `checks.database` is `"unavailable"`, HTTP status is `503`, and `checks.cache` is still reported independently.

Error responses are consistent JSON:

```json
{
  "error": {
    "code": "not_found",
    "message": "Resource not found"
  }
}
```

Implemented codes: `not_found` (404), `method_not_allowed` (405), `request_timeout` (408), and `internal_error` (500, for caught handler panics). Internal error details, connection strings, and stack traces are never returned.

Middleware and cross-cutting behavior:

- **Request/correlation IDs**: accepts safe inbound `x-request-id` and `x-correlation-id` values (ASCII alphanumeric plus `-`, `_`, `.`, maximum 128 chars); otherwise generates a UUID. Invalid and untrusted values are replaced. Both IDs are returned as response headers and included in structured request logs.
- **Structured request logs**: method, path only (no query string), status, latency, request ID, correlation ID. Headers and bodies are not logged.
- **Timeouts**: requests exceeding `REQUEST_TIMEOUT_SECONDS` receive a JSON `408` response.
- **CORS**: explicit allowlist from `CORS_ALLOWED_ORIGINS`; wildcard and credentialed origins are rejected at configuration validation. Credentials are disabled. Allowed methods: `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `OPTIONS`. Allowed/exposed headers include the request/correlation headers.
- **Security headers**: `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Permissions-Policy`, `Content-Security-Policy: default-src 'none'; frame-ancestors 'none'`, `Cache-Control: no-store`.
- **Panic safety**: `tower-http` `CatchPanicLayer` returns a generic JSON `500` without panic details.

### `omicx-worker`

Binary: `omicx-worker`. Library: `backend/apps/worker/src/lib.rs`.

- Requires PostgreSQL: connection and health check failure exits non-zero with a safe error.
- Initializes the Redis client and reports cache `ok` or `degraded` at startup; Redis outage does not prevent Worker startup or PostgreSQL-backed functionality.
- Logs dependency health and readiness, then waits for Ctrl+C/SIGTERM. There is no busy loop and no business job processing in Step 01.
- On shutdown, closes the PostgreSQL pool with a bounded grace period.
- Exposes testable `Worker::start`, `Worker::health_check`, `Worker::shutdown`, and `run_with_shutdown` library functions.

### `omicx-migrate`

Binary: `omicx-migrate`.

- Loads logging and database configuration only (no HTTP or Redis requirement).
- Connects to PostgreSQL, applies embedded SQLx migrations from `backend/migrations`, logs success, and closes the pool.
- Exits non-zero with a safe error if configuration or connectivity fails.
- This is the only production binary that runs migrations. API and Worker startup never calls `run_migrations`.

### Foundation migration

`backend/migrations/0001_foundation.sql` creates only `app_metadata`:

```sql
CREATE TABLE app_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
```

This is intentionally a schema smoke-test table. No Organizations, Customers, Conversations, messages, sessions, or other future domain tables are designed in Step 01. SQLx manages its own `_sqlx_migrations` table.

## OpenAPI contract and generated client

- Rust DTOs and route annotations using `utoipa` are the source of truth.
- `contracts/openapi/openapi.json` is generated by `omicx-api`'s `generate-openapi` binary and checked by the API test `openapi_endpoint_matches_committed_contract`.
- `frontend/packages/api-client/src/generated/api.ts` is generated from that contract by `swagger-typescript-api`; generated files are not hand-edited.
- The API client package exports generated response/request types and health route constants. In Step 01 the dashboard uses the generated route constant for its OpenAPI contract link and does not fetch product data.

Regeneration commands:

```powershell
# From repository root
Set-Location backend
cargo run -p omicx-api --bin generate-openapi -- ../contracts/openapi/openapi.json

Set-Location ../frontend
pnpm generate:api
```

## Frontend workspace

Root: `frontend/`, pnpm workspace with `apps/*` and `packages/*`.

| Package | Purpose |
| --- | --- |
| `@omicx/dashboard` | English staff dashboard foundation shell. Uses React 19, React Router single-route shell, shared package, and generated API client route metadata. Displays no fake data and performs no network calls. Vite dev/preview servers bind `127.0.0.1`; dev proxy forwards `/health` and `/api` to `127.0.0.1:8080`. |
| `@omicx/widget` | Website Chat widget foundation shell with bundled English and Arabic translations via i18next/react-i18next. Language switch updates `document.documentElement.lang` and `dir` (`ltr`/`rtl`), uses CSS logical properties for RTL correctness, and explicitly states it is not connected to a Client Business. No tenant secrets or fake conversations. |
| `@omicx/shared` | Shared constants and locale types. |
| `@omicx/api-client` | Generated OpenAPI types and typed route constants. |

TypeScript is configured in strict mode with `noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`, `isolatedModules`, and `verbatimModuleSyntax`. Linting/formatting use Biome. Vitest + Testing Library + jsdom cover the dashboard and widget (including widget language/RTL behavior).

Frontend foundations are real runnable applications, not placeholder directories. There is no authentication, no tenant resolution, no API data fetching, and no visitor identity/persistence in Step 01.

## Logging and secret handling

- Configuration `Debug` implementations for database and cache settings replace URLs with `<redacted>`.
- Connection and health errors do not include DSNs or driver messages.
- Startup logs include environment, bind address, dependency health states, and generic lifecycle events only. URLs, passwords, tokens, headers, and request bodies are never logged.
- Request logs use the path only, not the query string.
- API error responses contain fixed safe messages.
- `.env` is gitignored; `.env.example` contains development-only placeholders.

## Deferred to later steps

- Authentication and session lifetimes.
- Organizations, Customers, Conversations, messaging, WhatsApp, notifications, billing, retention/maintenance jobs.
- Durable realtime event streams and WebSocket delivery.
- Visitor identity, loader `postMessage` bridge, and first-party host-origin storage.
- Production application Dockerfiles, production deployment packaging, cloud provisioning, and managed service configuration.
- Additional API domains and generated client runtime methods beyond the health contract.
