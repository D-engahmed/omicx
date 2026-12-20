# Testing and CI

## Local backend checks

Start local PostgreSQL and Redis first (see [`local-development.md`](local-development.md)), then run from `backend/`:

```powershell
$env:DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration tests intentionally require `DATABASE_URL` and `REDIS_URL`; missing variables fail with a message pointing to the local-development guide rather than silently skipping coverage.

### Rust test inventory

| Area | Test(s) | Coverage |
| --- | --- | --- |
| Configuration (`omicx-runtime` unit tests) | `development_defaults_are_typed_and_secrets_are_not_debug_printed`, `production_requires_explicit_bind_and_cors_and_json_logs`, `wildcard_or_pathful_cors_origins_are_rejected`, `invalid_urls_are_rejected_without_echoing_secret_values`, `zero_or_negative_durations_are_rejected`, `missing_database_url_is_reported_by_name_only` | Typed defaults, production explicit bind/CORS and JSON logs, CORS origin validation, URL validation without secret leakage, positive duration enforcement, redacted debug output. |
| API unit tests (`omicx-api`) | `header_ids_are_sanitized_and_bounded`, `error_response_has_consistent_shape` | Request/correlation ID sanitization and error envelope shape. |
| API integration (`apps/api/tests/health.rs`) | `live_endpoint_returns_200_without_dependencies_and_sets_headers`, `live_endpoint_does_not_echo_untrusted_request_id`, `ready_returns_503_when_postgres_is_unavailable_and_reports_cache_degraded`, `ready_returns_200_when_postgres_is_available_and_reports_redis_degraded`, `ready_returns_200_when_postgres_and_redis_are_available`, `unknown_routes_and_methods_return_consistent_json_errors` | Liveness without dependencies, ID generation/sanitization, CORS allowlist, security headers, readiness 503 when PostgreSQL is unavailable, readiness 200 with Redis degraded, both dependencies healthy, JSON 404/405. |
| API lifecycle (`apps/api/tests/api_lifecycle.rs`) | `api_serves_requests_and_shuts_down_when_signal_resolves` | Real TCP listener serves `/health/live` and terminates cleanly after shutdown resolves. |
| OpenAPI contract (`apps/api/tests/openapi_contract.rs`) | `openapi_endpoint_matches_committed_contract` | Served OpenAPI JSON equals `contracts/openapi/openapi.json`; health paths are present; self-referential OpenAPI path is not in the contract. |
| Runtime database/cache (`crates/omicx-runtime/tests/database_integration.rs`) | `migrations_apply_and_foundation_metadata_table_is_usable`, `database_health_check_reports_unavailable_for_unreachable_database`, `cache_health_check_reports_degraded_when_redis_is_unreachable`, `cache_health_check_reports_healthy_when_redis_is_available` | Explicit migration apply/idempotence and `app_metadata` usability, PostgreSQL health failure, Redis degraded/healthy PING. |
| Worker (`apps/worker/tests/worker_lifecycle.rs`) | `worker_starts_reports_health_and_shuts_down`, `worker_runs_until_shutdown_future_resolves` | PostgreSQL-required startup, cache health status, dependency health, bounded pool shutdown, run-until-signal lifecycle. |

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
- `pnpm test` runs Vitest with jsdom and Testing Library in dashboard and widget. Dashboard: renders the real shell without network fetches and exposes the OpenAPI link. Widget: verifies default English/LTR metadata and switching to Arabic with translated heading, `lang="ar"`, `dir="rtl"`, and Arabic document title.
- `pnpm build` runs strict `tsc` and Vite production builds for both apps.

## Local infrastructure checks

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
docker compose -f infrastructure/docker/compose.yaml ps
docker compose -f infrastructure/docker/compose.yaml port postgres 5432
docker compose -f infrastructure/docker/compose.yaml port redis 6379
```

## Continuous integration

Workflow file: [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml). All versions are pinned and no step uses `continue-on-error`.

| Job | Runner | Services / checks |
| --- | --- | --- |
| `backend` | `ubuntu-latest` | Disposable PostgreSQL `postgres:17.12-alpine@sha256:84962f...` on `127.0.0.1:5432` and Redis `redis:8.2.13-alpine@sha256:c2f846...` on `127.0.0.1:6379` with health checks. Installs Rust `1.100.1` with `rustfmt` and `clippy`; runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`; regenerates the OpenAPI contract and fails if `contracts/openapi/openapi.json` changes. |
| `frontend` | `ubuntu-latest` | Installs pnpm `10.13.1` and Node.js `22.23.5`, runs `pnpm install --frozen-lockfile`, regenerates API client types and fails if `frontend/packages/api-client/src/generated` changes, then runs lint, typecheck, tests, and builds. |
| `infrastructure` | `ubuntu-latest` | Runs `docker compose -f infrastructure/docker/compose.yaml config --quiet`. |

CI runs on pushes to `main` and pull requests. No remote or commit is configured in the Step 01 local environment, so remote CI execution is deferred until the repository is pushed by an authorized owner.
