# Step 05 Realtime Local Testing Guide

This guide covers local verification of persisted Notifications, durable per-Membership realtime delivery, staff multi-tab behavior, Website Chat realtime, Redis-outage recovery, and bounded retention. Use it with [`local-development.md`](local-development.md) and [`step-04-channel-setup-and-simulation.md`](step-04-channel-setup-and-simulation.md). All examples are Windows PowerShell-compatible; avoid broad Docker cleanup and manage only the `omicx` Compose project.

## 1. Prerequisites and local services

Run commands from the repository root unless noted. First confirm Docker/Compose and start only the OMICX services:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
docker compose -f infrastructure/docker/compose.yaml ps
```

Expected local bindings (loopback only): PostgreSQL `127.0.0.1:55432`, Redis `127.0.0.1:55433`, Mailpit SMTP `127.0.0.1:1025`, Mailpit UI `http://127.0.0.1:8025`. Do not touch unrelated containers or host ports.

Use a disposable database for Step 05 testing so retention/time-travel fixtures never touch other local data. Create it once using the `omicx` role inside the OMICX postgres container (skip if it already exists):

```powershell
docker compose -f infrastructure/docker/compose.yaml exec -T postgres `
  createdb -U omicx omicx_step05_dev
```

Apply migrations `0001` through `0014` explicitly (API/Worker never migrate on startup):

```powershell
Set-Location backend
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx_step05_dev'
cargo run -p omicx-migrate
Set-Location ..
```

For a truly fresh-schema check, use a brand-new empty database (or a disposable PostgreSQL 17 container/database), run `omicx-migrate`, and confirm all migrations through `0014_step05_notifications_realtime.sql` apply with no manual steps. Never edit migrations `0001`-`0013` to make a test pass.

## 2. Runtime environment and processes

API and Worker connect as the restricted `omicx_app` role. Keep the existing development email/channel/WhatsApp variables from `.env.example` (or shell environment) and point `DATABASE_URL` at the disposable database. New Step 05 settings are optional; for manual recovery checks a shorter reconcile interval is convenient:

```powershell
Set-Location backend
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx_step05_dev'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx_step05_dev'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
$env:APP_PUBLIC_URL = 'https://127.0.0.1:5173'
$env:EMAIL_SMTP_URL = 'smtp://127.0.0.1:1025'
$env:REALTIME_HEARTBEAT_SECONDS = '25'
$env:REALTIME_IDLE_TIMEOUT_SECONDS = '90'
$env:REALTIME_RECONCILE_INTERVAL_SECONDS = '15'
$env:REALTIME_MAX_CONNECTIONS = '1024'
$env:REALTIME_MAX_CONNECTIONS_PER_MEMBERSHIP = '5'
```

Start the API and Worker in separate terminals (same environment, from `backend/`):

```powershell
cargo run -p omicx-api --bin omicx-api
cargo run -p omicx-worker --bin omicx-worker
```

Start the frontend dev servers from the repository root:

```powershell
Set-Location frontend
pnpm install --frozen-lockfile
pnpm dev:dashboard   # https://127.0.0.1:5173
pnpm dev:widget      # http://127.0.0.1:5174
```

The dashboard and widget Vite proxies forward `/api` including WebSocket upgrades to `127.0.0.1:8080`. In production-like static previews (`4173`/`4174`) there is no API proxy; use the dev servers for local realtime checks.

Smoke the API before browser testing:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
Invoke-WebRequest http://127.0.0.1:8080/api/v1/openapi.json | Select-Object StatusCode
```

`/health/ready` reports Redis as `degraded` rather than failing while PostgreSQL is healthy. Authenticated active staff can inspect safe aggregate telemetry at `GET /api/v1/realtime/health` (Redis wake transport health, pending wake-up count/age, process connection counters). It must never show payloads, tokens, or credentials.

## 3. Automated Step 05 test commands

### Backend integration and WebSocket tests

The backend Step 05 suite requires all three environment variables (missing variables fail rather than skip). It uses the real `omicx_app` role/RLS, real PostgreSQL, real Redis, real HTTP/WebSocket handshakes, and reset fixtures:

```powershell
Set-Location backend
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx_step05_dev'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx_step05_dev'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
cargo test -p omicx-api --test step05 -- --test-threads=1
```

Coverage in `backend/apps/api/tests/step05.rs`:

- `me_projects_every_canonical_permission_for_role`: `/me` permission projection regression for `Permission::ALL`/role filtering.
- `notifications_realtime_replay_and_retention_are_bounded_and_scoped`: Notification creation categories/dedupe/unread/isolation/mark-one/mark-all idempotency, identifier-only payload assertions, durable replay/pagination/gap `resync_required`, Redis wake and Redis-unavailable catch-up behavior, and bounded retention with preservation of unrelated rows.
- `staff_websocket_enforces_origin_auth_limits_and_revalidation`: Origin rejection, unauthenticated/invalid handshake, forged/cross-tenant scope rejection (authorized scope hint accepted), session revocation and authorization-change closes, frame size/protocol errors, connection limits, live delivery, and catch-up/reconciliation.
- `visitor_websocket_is_ticket_scoped_and_closes_on_resolution`: visitor ticket issuance/single-use/expiry/origin mismatch/cross-scope rejection, identifier-only visitor frames, canonical cursor recovery, token expiry `4401`, and resolved conversation `4409`.

Run the committed OpenAPI contract suite too:

```powershell
cargo test -p omicx-api --test openapi_contract
```

If `openapi.json` intentionally changes, regenerate from `backend/`:

```powershell
cargo run -p omicx-api --bin generate-openapi -- ../contracts/openapi/openapi.json
```

Then from `frontend/` run `pnpm generate:api` and commit both the contract and generated client.

### Frontend tests

```powershell
Set-Location frontend
pnpm typecheck
pnpm lint
pnpm test
pnpm build
```

Focused commands while iterating:

```powershell
pnpm --filter @omicx/dashboard exec vitest run src/realtime.test.tsx
pnpm --filter @omicx/widget exec vitest run src/App.test.tsx
```

- Dashboard `src/realtime.test.tsx` covers protocol parsing/gap detection, notification loading/mark-one/mark-all/error retry, snapshot resync and live contiguous delivery, and simulated Web Locks/BroadcastChannel multi-tab leader election, follower invalidation, and failover on the shared IndexedDB cursor.
- Widget `src/App.test.tsx` covers English/Arabic RTL, visitor messages/session expiry, single-use ticket issuance and WS subscribe from the canonical cursor, canonical fetch/dedupe, resolved/expired close semantics without reconnect, and bridge message validation.

## 4. Manual browser smoke checklist

1. **Prepare an Organization**: use the existing local-development/Step 04 flow to create an Owner account, at least one Client Business, a Team, a Support Agent membership, and an active Website Chat Channel Connection with `https://127.0.0.1:5173` (or your chosen local host origin) allowed. Open the dashboard in two tabs as the same Membership.
2. **Staff WebSocket and multi-tab**: in DevTools → Network → WS for each tab, confirm only one tab holds `/api/v1/realtime/ws` when Web Locks and BroadcastChannel are supported. Confirm the URL has no session token or long-lived credential. Confirm the first client frame is a bounded JSON `subscribe` frame.
3. **Notifications and Inbox**: trigger a Notification (for example, start a Website Chat visitor Conversation in an unassigned Team queue, assign/transfer it, send an inbound visitor message, or suspend a channel). Confirm the header bell/badge updates, the panel lists the item with an identifier-only navigation link, mark-one and mark-all-read update both the badge and canonical server state, and the other tab reconciles without a full page reload. Confirm the Inbox/conversation detail refreshes canonical data while retaining existing content during loading/error.
4. **Cursor/catch-up**: stop the API process or use DevTools offline for a few seconds, create authorized business changes after the client lost its socket, then restore service. Confirm reconnect replays durable events, refreshes canonical Notifications/Inbox before acknowledging/persisting, and does not skip, duplicate, or reorder visible state. Reload the tab and confirm the cursor resumes rather than replaying old events as new UI state.
5. **Leader failover**: close the tab that owns the WS while the follower remains open. Confirm the follower acquires the leader lock, refreshes canonical Notifications/Inbox, opens the staff WS using the shared persisted cursor, and catches up events committed during handover. In a browser without Web Locks or BroadcastChannel, confirm each tab still works independently with its own cursor and no tab advances another tab's cursor.
6. **Website Chat realtime**: open the widget at `http://127.0.0.1:5174` with the configured public Website Chat ID/host-origin bridge. In Network confirm a POST to `/api/v1/public/website-chat/{public_id}/realtime-ticket` using existing visitor headers, followed by WS `ws(s)://.../api/v1/public/website-chat/realtime?ticket=...` and a `subscribe` frame with `after_message_id` once canonical history exists. Confirm the ticket is single-use and absent from storage/logs; confirm inbound staff replies and visitor sends cause identifier-only event frames then canonical message GETs. Duplicate/out-of-order frames must dedupe/sort. Disconnect/restore network and confirm canonical catch-up (or bounded 4s polling fallback if WS/ticket is unavailable). Resolve the Conversation from the dashboard and confirm the widget stops reconnecting and shows resolved; expire/invalidate the visitor session and confirm explicit new-chat behavior rather than silent session creation. Switch English/Arabic and confirm RTL/LTR layout and connection status text. Confirm no typing indicators, read receipts, or attachments appear.
7. **Accessibility/responsive review**: inspect the notification bell/panel at 1440, 1280, 768, and 390 px widths for no clipping/overflow, keyboard focus/Escape/outside-click behavior, visible focus, `aria-label` unread counts, and bottom-sheet panel adaptation on narrow screens. This is engineering smoke evidence, not a third-party WCAG certification.

## 5. Deterministic Redis-outage check

Do not stop any container outside the OMICX Compose project. Use the automated backend Step 05 test for the repeatable outage/catch-up assertion. For a manual check with a disposable database:

```powershell
# Stop only the OMICX Redis service
docker compose -f infrastructure/docker/compose.yaml stop redis
```

While Redis is stopped, Redis-dependent public Website Chat/sensitive auth endpoints fail closed with `503` by design (rate limiting/recovery controls must not be bypassed). Exercise a staff mutation that does not require Redis (for example, mark a Notification read or suspend an active test channel through the authenticated dashboard/API). Confirm the business row, Notification, and `member_realtime_events` row committed in PostgreSQL. Connected staff sockets reconcile from PostgreSQL within `REALTIME_RECONCILE_INTERVAL_SECONDS` (default 15s) rather than relying on Redis wake-ups; disconnected clients recover from their cursor when they reconnect. Pending wake-ups remain in `member_realtime_events` with `notified_at IS NULL` until the Worker re-publishes them.

Restore Redis and wait for the next Worker reconciliation/maintenance pass:

```powershell
docker compose -f infrastructure/docker/compose.yaml up -d --wait redis
```

Check `/health/ready` and `/api/v1/realtime/health`. Confirm no durable Notification or event was lost and no expired event was silently skipped.

## 6. Deterministic bounded-retention check

The integration suite performs this check automatically in `notifications_realtime_replay_and_retention_are_bounded_and_scoped`: it ages one fixture row in each Step 05 table beyond its window and asserts old rows are deleted while fresh rows and unrelated conversations/messages/audit/outbox rows remain. For a manual disposable-database check, never age rows on shared or real data. Example using the admin role only to age disposable fixtures (replace the UUID placeholders from your test rows):

```powershell
docker compose -f infrastructure/docker/compose.yaml exec -T postgres psql -U omicx -d omicx_step05_dev -v ON_ERROR_STOP=1 -c @"
UPDATE notifications SET created_at = NOW() - INTERVAL '91 days' WHERE id = '<disposable-notification-id>';
UPDATE member_realtime_events SET created_at = NOW() - INTERVAL '8 days' WHERE event_id = '<disposable-event-id>';
UPDATE visitor_realtime_tickets SET expires_at = NOW() - INTERVAL '1 minute' WHERE id = '<disposable-ticket-id>';
"@
```

Capture protected-table counts before/after, invoke the bounded purge functions as the runtime role (or let the Worker run its maintenance pass at startup and every tenth tick), and rerun them to confirm idempotency (second call deletes `0`):

```powershell
docker compose -f infrastructure/docker/compose.yaml exec -T postgres psql -U omicx_app -d omicx_step05_dev -v ON_ERROR_STOP=1 -c @"
SELECT retention_purge_notifications(1000) AS notifications_deleted,
       retention_purge_member_realtime_events(1000) AS events_deleted,
       retention_purge_expired_visitor_tickets(1000) AS tickets_deleted;
SELECT COUNT(*) AS conversations FROM conversations;
SELECT COUNT(*) AS messages FROM messages;
SELECT COUNT(*) AS audit_events FROM audit_events;
SELECT COUNT(*) AS email_outbox FROM email_outbox;
"@
```

Expected: only the aged Notification, realtime event, and expired ticket are deleted; protected business/audit/outbox rows are unchanged. Batch limits are clamped to 1-5000, deletion uses database `NOW()` and `FOR UPDATE SKIP LOCKED`, and the Worker logs non-zero deletion counts.

## 7. Verification and troubleshooting notes

- If `DATABASE_URL`/`MIGRATION_DATABASE_URL`/`REDIS_URL` are missing, backend integration tests fail with an explicit missing-variable error rather than skipping. Do not work around this by weakening test setup or using the migration role for runtime behavior.
- The dashboard development server uses HTTPS (`https://127.0.0.1:5173`) because the session cookie is `__Host-` with `Secure`; do not switch it to HTTP or relax cookie settings.
- If browser automation receives a self-signed certificate warning for the Vite dashboard, configure trust/browser context for the local dev certificate; never disable TLS verification in application code.
- Real cross-origin Website Chat host-page/iframe smoke and screenshots remain local/manual evidence. No live Meta, BPO, legal, or production readiness is claimed by these checks.
- Exact final verification commands and observed results for this branch are recorded in [`testing.md`](testing.md). Report unexecuted or environment-blocked checks explicitly.
