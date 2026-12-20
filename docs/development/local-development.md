# Local Development Guide

This guide covers running the Step 01 foundation on a workstation. It assumes Windows PowerShell for examples, but the Rust, pnpm, Docker Compose, and HTTP commands are cross-platform.

## Prerequisites

- Rust `1.100.1` installed with rustup. `backend/rust-toolchain.toml` selects `1.100.1` and includes `rustfmt` and `clippy`. The verified local host toolchain is `1.100.1-x86_64-pc-windows-msvc`.
- Node.js `22.23.5` and pnpm `10.13.1` (`frontend/package.json` declares the pnpm version).
- Docker with Compose v2+ (local verification used Docker Desktop with Compose v5).

## Local ports and isolation

| Component | Address | Notes |
| --- | --- | --- |
| PostgreSQL `17.12` | `127.0.0.1:55432` | Maps to container port `5432`. Named volume `omicx_postgres_data`. |
| Redis OSS `8.2.13` | `127.0.0.1:55433` | Maps to container port `6379`. Named volume `omicx_redis_data`. |
| API | `127.0.0.1:8080` | Development default `API_BIND_ADDR`. |
| Dashboard dev server | `127.0.0.1:5173` | Vite; `/health` and `/api` proxy to `127.0.0.1:8080`. |
| Widget dev server | `127.0.0.1:5174` | Vite; no API calls in Step 01. |
| Dashboard preview | `127.0.0.1:4173` | Built output preview. |
| Widget preview | `127.0.0.1:4174` | Built output preview. |

Important port decisions:

- The original proposed Redis host port was `56379`. On this Windows host, TCP range `56292-56391` is in the Windows excluded port range, which includes `56379`. The user approved changing the published Redis port to `127.0.0.1:55433`. Verify exclusions with:

  ```powershell
  netsh interface ipv4 show excludedportrange protocol=tcp
  ```

- Host ports `5432` and `6379` may be used by unrelated local containers. OMICX Compose intentionally does not publish or bind those ports, and its project name is `omicx`. Never stop, remove, reconfigure, or otherwise interfere with unrelated `docker-*` containers. Manage only the OMICX project with the explicit Compose file below.
- All published ports bind to loopback (`127.0.0.1`), not `0.0.0.0`.

## Environment configuration

Copy the example file once:

```powershell
Copy-Item .env.example .env
```

`.env` is gitignored. `.env.example` contains development-only placeholder credentials; never reuse them in production. `dotenvy::dotenv()` looks for `.env` in the current directory and parent directories, so running the backend commands from `backend/` finds the repository-root `.env`. Process environment variables already set in the shell are not overwritten by `dotenvy::dotenv()`.

| Variable | Required | Development default | Notes |
| --- | --- | --- | --- |
| `APP_ENV` | No | `development` | `development` or `production`. Unknown values fail startup. |
| `LOG_FORMAT` | No | `pretty` in development; `json` in production | `pretty` or `json`. `APP_ENV=production` requires `LOG_FORMAT=json` (explicit or defaulted); `pretty` is rejected in production. |
| `RUST_LOG` | No | `info` | `tracing-subscriber` environment filter. |
| `API_BIND_ADDR` | Production only | `127.0.0.1:8080` | API only. Required explicitly when `APP_ENV=production`. |
| `REQUEST_TIMEOUT_SECONDS` | No | `30` | Positive integer; API request timeout; timeout response is JSON `408`. |
| `CORS_ALLOWED_ORIGINS` | Production only | `http://localhost:5173,http://localhost:5174,http://127.0.0.1:5173,http://127.0.0.1:5174` | Comma-separated exact `http://` or `https://` origins. Required explicitly in production. Wildcards, credentials, paths, queries, and fragments are rejected. CORS credentials are disabled. |
| `SHUTDOWN_GRACE_SECONDS` | No | `10` | Positive integer; API server listener/request grace and PostgreSQL pool close bound for API and Worker. |
| `DATABASE_URL` | Yes | `postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx` | `postgres://` or `postgresql://` URL with host and database name. Required for API, Worker, migrate, and integration tests. |
| `DATABASE_MAX_CONNECTIONS` | No | `10` | Positive integer; SQLx pool maximum connections. |
| `DATABASE_CONNECT_TIMEOUT_SECONDS` | No | `5` | Positive integer; SQLx pool acquire/connect timeout. |
| `REDIS_URL` | Yes (configuration) | `redis://127.0.0.1:55433/0` | `redis://` or `rediss://` URL with host. Configuration is required, but a runtime Redis outage is non-fatal and reported as `degraded`. |
| `REDIS_CONNECT_TIMEOUT_SECONDS` | No | `2` | Positive integer; bound for the cache `PING` health check. |

Configuration errors name the offending variable (for example `missing required environment variable: DATABASE_URL`) and never echo secret values. `Debug` output for database and cache configuration redacts URLs as `<redacted>`.

## Start PostgreSQL and Redis

From the repository root:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
docker compose -f infrastructure/docker/compose.yaml ps
```

The Compose file uses:

- `postgres:17.12-alpine@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325`
- `redis:8.2.13-alpine@sha256:c2f846a0f0768d6b8049518442de3de14b71e07e12a1450fcb2573602ac0dcf3`

PostgreSQL is initialized with UTF8/`C` locale and UTC; both services run health checks. Verify loopback bindings without touching other projects:

```powershell
docker compose -f infrastructure/docker/compose.yaml port postgres 5432
docker compose -f infrastructure/docker/compose.yaml port redis 6379
```

Expected output is `127.0.0.1:55432` and `127.0.0.1:55433`.

## Apply migrations explicitly

```powershell
Set-Location backend
cargo run -p omicx-migrate
```

`omicx-migrate` is the dedicated migration process. It uses embedded SQLx migrations from `backend/migrations`, applies them, and exits. API and Worker startup never apply migrations.

- Applied migrations are idempotent; rerunning the binary on an up-to-date database exits successfully.
- Do not edit an applied migration in place; add a new numbered migration such as `0002_...sql`.
- Because SQLx embeds migration files at compile time, rebuild the migrate binary after changing migration files.

## Run the API

From `backend/` with `.env` loaded (or variables exported in the shell):

```powershell
cargo run -p omicx-api
```

Expected startup behavior:

- Fails non-zero with safe output when configuration is invalid or PostgreSQL is unavailable.
- Logs a warning and continues when Redis is unavailable; PostgreSQL is still ready.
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
- No response or log entry contains database passwords, Redis passwords, or connection URLs.

## Run the Worker

From `backend/`:

```powershell
cargo run -p omicx-worker
```

The Worker connects to PostgreSQL, verifies it, performs a bounded Redis health check, logs `worker dependency health` and readiness, and waits for a shutdown signal. PostgreSQL failure exits non-zero; Redis failure reports `cache = "degraded"` and continues. There is no business job loop in Step 01.

## Run the frontends

From `frontend/`:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm dev:dashboard
pnpm dev:widget
```

Open `http://127.0.0.1:5173` for the English staff dashboard shell and `http://127.0.0.1:5174` for the Website Chat widget shell. The widget starts in English, can switch to Arabic (`العربية`) using the language buttons, and updates `lang`, `dir="rtl"`, and translated UI text. Language selection is in-memory for Step 01 and resets to English on reload; there is no tenant, visitor identity, or conversation persistence yet.

Production-style local builds:

```powershell
pnpm build
pnpm --filter @omicx/dashboard preview
pnpm --filter @omicx/widget preview
```

The dashboard is English-only and displays no fake product data; neither app calls the API in Step 01. The dashboard exposes a link to `/api/v1/openapi.json`, which the Vite dev server proxies to the local API.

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

From `backend/` with PostgreSQL and Redis running:

```powershell
$env:DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

From `frontend/`:

```powershell
pnpm install --frozen-lockfile
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

See [`testing.md`](testing.md) for test coverage and CI details.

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
