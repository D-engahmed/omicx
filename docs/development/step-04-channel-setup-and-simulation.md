# Step 04 Local Channel Setup, Seed Data, Webhook Simulation, and Deterministic Provider Harness

This guide extends [`local-development.md`](local-development.md) for the Step 04 Website Chat and direct Meta WhatsApp Cloud API vertical slice. Commands assume Windows PowerShell, Docker Compose, a fresh local PostgreSQL database, and the ports documented in `local-development.md` (API `127.0.0.1:8080`, Dashboard `https://127.0.0.1:5173`, Widget `http://127.0.0.1:5174`, PostgreSQL `127.0.0.1:55432`, Redis `127.0.0.1:55433`).

## 1. Environment variables added in Step 04

Copy `.env.example` to `.env` once and adjust only if needed. Development defaults are placeholders; production rejects missing placeholders and simulated provider mode.

| Variable | Required | Development default | Notes |
| --- | --- | --- | --- |
| `CHANNEL_CREDENTIALS_KEY_ID` | API + Worker; production | `dev-channel-key-v1` | 1-64 ASCII letters/digits/`.`/`_`/`-`; stored per channel credential and bound into AEAD AAD. |
| `CHANNEL_CREDENTIALS_KEY` | API + Worker; production | fixed non-secret development placeholder | Base64 for exactly 32 bytes. Deliberately separate from the email outbox key. Production fails startup if missing/invalid. |
| `WHATSAPP_APP_SECRET` | API; production | non-secret development placeholder | Verifies `X-Hub-Signature-256` HMAC-SHA256 over raw webhook body bytes. |
| `WHATSAPP_VERIFY_TOKEN` | API; production | non-secret development placeholder | Expected `hub.verify_token` for `GET /api/v1/webhooks/whatsapp` handshake. |
| `WHATSAPP_GRAPH_API_VERSION` | API + Worker | `v23.0` | Graph API version segment used by the direct Meta adapter. |
| `WHATSAPP_PROVIDER_MODE` | Worker | `simulated` | `simulated` or `meta`. Production rejects `simulated` and requires `meta`. |
| `WHATSAPP_OUTBOUND_BATCH_SIZE` | No (Worker) | `10` | Positive integer; bounded outbound claim batch size. |
| `WHATSAPP_OUTBOUND_LEASE_SECONDS` | No (Worker) | `60` | Must be strictly greater than `WHATSAPP_REQUEST_TIMEOUT_SECONDS` so an in-flight request cannot be reaped and resent by another worker. |
| `WHATSAPP_REQUEST_TIMEOUT_SECONDS` | No (Worker) | `10` | Provider HTTP timeout. Ambiguous timeout/5xx/malformed-success outcomes become Delivery Unknown and are not automatically resent. |

### Safe credential handling

- Never commit `.env` or real credentials. `.env` is gitignored; `.env.example` contains only development placeholders or commented placeholders.
- Per-connection Meta access tokens are entered by an Owner/Administrator in the dashboard or `PUT /api/v1/channels/{id}/whatsapp`. They are encrypted at rest with `CHANNEL_CREDENTIALS_KEY`, never returned by channel APIs, and deleted on disconnect. Do not put Meta access tokens in process environment variables or logs.
- `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN`, and `CHANNEL_CREDENTIALS_KEY` belong in the deployment secret store in production. Generate the 32-byte channel key from a secure random source, for example:
  ```powershell
  # Generate a base64 32-byte key and place it directly into the secret store,
  # not into a command transcript or committed file.
  $bytes = [byte[]]::new(32)
  [System.Security.Cryptography.RandomNumberGenerator]::Fill($bytes)
  [Convert]::ToBase64String($bytes)
  ```
- One active `CHANNEL_CREDENTIALS_KEY_ID` is supported. Drain/re-encrypt stored channel credentials and archive the old key securely before rotating; keep old keys available only for retained ciphertext/backups.
- Development placeholder secrets are not production credentials. Do not paste raw activation codes or visitor tokens into issues, screenshots, or logs.

## 2. Start local infrastructure and migrate

From the repository root:

```powershell
docker compose -f infrastructure/docker/compose.yaml config --quiet
docker compose -f infrastructure/docker/compose.yaml up -d --wait
```

If this is an existing PostgreSQL volume from before the runtime role init script, provision `omicx_app` once as shown in [`local-development.md`](local-development.md). Apply all migrations as the migration role:

```powershell
Set-Location backend
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx'
cargo run -p omicx-migrate
```

Step 04 adds forward-only migrations `0009`-`0012`; do not edit an applied migration in place. For a disposable fresh database verification (recommended before merging), drop/create a separate database and point `MIGRATION_DATABASE_URL` at it as in `testing.md`.

Start API, Worker, and frontend in three terminals:

```powershell
# Terminal 1 (from backend/)
$env:APP_ENV = 'development'
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
$env:WHATSAPP_PROVIDER_MODE = 'simulated'
cargo run -p omicx-api

# Terminal 2 (from backend/)
$env:APP_ENV = 'development'
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx'
$env:REDIS_URL = 'redis://127.0.0.1:55433/0'
$env:WHATSAPP_PROVIDER_MODE = 'simulated'
cargo run -p omicx-worker

# Terminal 3 (from frontend/)
pnpm dev:dashboard
pnpm dev:widget
```

Smoke check:

```powershell
Invoke-RestMethod http://127.0.0.1:8080/health/live
Invoke-RestMethod http://127.0.0.1:8080/health/ready
```

## 3. Local seed scenario

There is no committed production seed or default user. Seed a realistic local scenario through the real API/dashboard flows so password hashing, encryption, outbox delivery, RLS, and activation invariants are exercised:

1. Open `https://127.0.0.1:5173/register`, accept the local Vite certificate, register a unique Owner account, verify the email through Mailpit (`http://127.0.0.1:8025`), and sign in.
2. Create an Organization at `/onboarding`.
3. At `/workspace/client-businesses`, create a Client Business (for example `Demo BPO Client`; default timezone `Africa/Cairo`). At `/workspace/teams`, create a Team (for example `Support Team`).
4. Invite a Support Agent scoped to that Team, accept the invitation in a second browser/incognito session (or use one Owner + one Support Agent account in separate profiles), and sign in as the agent for the Inbox walkthrough.
5. At `/channels`, create and activate one `website_chat` connection for the Client Business and Team. Use `https://shop.example.test` as the allowed origin in the dashboard (HTTPS is required; localhost HTTP is permitted only for the widget iframe/loader dev server, not as a stored allowed origin).
6. At `/channels`, create a `whatsapp` connection with local-only placeholder identifiers and access token, for example:
   - `phone_number_id`: unique 15 digits (for example `100000000000001`)
   - `waba_id`: unique 15 digits (for example `200000000000001`)
   - `access_token`: any clearly local-only placeholder string (never a real token)
   - authorized test recipient phone: unique international digits without `+` (for example `201000001234`)
   The verification response displays an 8-digit single-use code once. In local development, simulate the recipient's signed inbound webhook containing that code (below), claim the resulting Test Conversation as the Support Agent, reply, and send a signed `delivered` or `read` status callback for the provider message ID to complete activation.

Keep local screenshots free of real tokens, session cookies, visitor tokens, activation codes, and personal phone numbers. Use synthetic numbers and placeholder credentials.

## 4. Website Chat local walkthrough

1. With an active Website Chat connection and at least one allowed HTTPS origin, call `GET /api/v1/public/website-chat/{public_id}/bootstrap` with header `X-OMICX-Host-Origin: https://shop.example.test`. In `pending_verification`, bootstrap status is `test`; in `active`, it is `active`.
2. Load the widget with the host origin for local preview, for example `http://127.0.0.1:5174/?public_id=<public_id>&host_origin=https://shop.example.test`. The standalone preview validates `host_origin` and exercises the same API contract; production embedding uses `public/omicx-chat-loader.js` on the host page and first-party host storage.
3. Create a visitor session: `POST /api/v1/public/website-chat/{public_id}/session` with body `{}` and headers `X-OMICX-Host-Origin` plus `Content-Type: application/json`. The returned `visitor_token` is shown once; store it only in the widget/host first-party storage for testing. Send messages with `POST .../messages` and header `X-OMICX-Visitor-Token: <token>` and JSON body `{ "body": "hello" }`. Poll with `GET .../messages` and the same headers.
4. During `pending_verification`, the first test visitor conversation is flagged `is_activation_test: true` and visible to the receiving Team. The assigned Support Agent claims it, replies, and resolves it (the UI requires explicit confirmation for resolve). Resolving after a real reply completes activation in the local workflow; `POST /api/v1/channels/{id}/activate` requires the activation test to be succeeded and is idempotent once active.
5. Test suspension/disconnect: as Owner/Administrator call `POST /api/v1/channels/{id}/suspend` with body `{ "reason_code": "maintenance" }`. Bootstrap must return a generic unavailable response with no widget display name/color/welcome/origins, and existing conversation/message reads remain available to authorized staff. `POST /api/v1/channels/{id}/resume` restores active state. Disconnect (`POST .../disconnect` with a reason code) clears credentials/origins and revokes visitors; the widget bootstrap stays unavailable.

Public routes require exact stored origin matching. Missing/foreign `X-OMICX-Host-Origin` and expired/wrong-scope visitor tokens are rejected. Rate limits are enforced through Redis; if Redis is unavailable, public routes fail closed rather than bypassing limits.

## 5. WhatsApp webhook simulation and handshake

The API/Worker development defaults for `WHATSAPP_APP_SECRET` and `WHATSAPP_VERIFY_TOKEN` are fixed non-secret placeholders defined in `backend/crates/omicx-runtime/src/config.rs` when those variables are unset in `.env`/shell. Use the exact values from your local environment; the commands below read them from shell variables so this guide never embeds even development secret-like literals:

```powershell
# Copy the local non-secret development placeholders from config.rs if your
# environment does not already set these variables.
$env:WHATSAPP_APP_SECRET = '<local development placeholder from config.rs>'
$env:WHATSAPP_VERIFY_TOKEN = '<local development placeholder from config.rs>'
```

### Verification handshake

```powershell
Invoke-WebRequest -Uri "http://127.0.0.1:8080/api/v1/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token=$env:WHATSAPP_VERIFY_TOKEN&hub.challenge=local-challenge-123" |
  Select-Object StatusCode, Content
```

Expected: HTTP `200` and body `local-challenge-123` (plain text). A wrong token/mode returns `403`; missing/invalid challenge is rejected with `400`.

### Signed POST helper

The signature is HMAC-SHA256 over the exact raw JSON bytes, formatted as lowercase hexadecimal with prefix `sha256=`. Use the same UTF-8 byte array for signing and transmission:

```powershell
function Send-SignedWhatsAppWebhook {
  param(
    [Parameter(Mandatory)] [string] $Body,
    [Parameter(Mandatory)] [string] $Secret,
    [string] $Uri = 'http://127.0.0.1:8080/api/v1/webhooks/whatsapp'
  )
  $bytes = [System.Text.Encoding]::UTF8.GetBytes($Body)
  $hmac = [System.Security.Cryptography.HMACSHA256]::new(
    [System.Text.Encoding]::UTF8.GetBytes($Secret)
  )
  try {
    $hex = -join ($hmac.ComputeHash($bytes) | ForEach-Object { $_.ToString('x2') })
  } finally {
    $hmac.Dispose()
  }
  Invoke-RestMethod -Method Post -Uri $Uri -ContentType 'application/json' `
    -Headers @{ 'X-Hub-Signature-256' = "sha256=$hex" } -Body $bytes
}
```

Pass the configured local app secret as `-Secret` (for example `Send-SignedWhatsAppWebhook -Body $body -Secret $env:WHATSAPP_APP_SECRET`). Sending unsigned, wrong-signature, or non-UTF-8/duplicate-JSON bodies returns `401`/`400` as appropriate and never mutates inbox state. A signed payload is acknowledged only after durable dedupe/persistence; resend the exact same signed body to verify dedupe returns `duplicates` without new messages.

### Inbound text payload

Set `PHONE_NUMBER_ID`, `FROM_PHONE`, `PROVIDER_MESSAGE_ID`, and a Unix timestamp in seconds (use current time for the 24-hour window):

```powershell
$phoneNumberId = '<configured phone_number_id>'
$fromPhone = '201000001234'
$providerMessageId = 'wamid.local.inbound.unique-1'
$unixNow = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$body = @"
{
  "object": "whatsapp_business_account",
  "entry": [{
    "id": "123456789012345",
    "changes": [{
      "field": "messages",
      "value": {
        "messaging_product": "whatsapp",
        "metadata": {
          "display_phone_number": "201000000000",
          "phone_number_id": "$phoneNumberId"
        },
        "contacts": [{
          "profile": { "name": "Local Tester" },
          "wa_id": "$fromPhone"
        }],
        "messages": [{
          "from": "$fromPhone",
          "id": "$providerMessageId",
          "timestamp": "$unixNow",
          "type": "text",
          "text": { "body": "Hello from local webhook simulation" }
        }]
      }
    }]
  }]
}
"@
Send-SignedWhatsAppWebhook -Body $body -Secret $env:WHATSAPP_APP_SECRET
```

For WhatsApp activation, put the 8-digit activation code from the dashboard/verification response in `text.body` and use the authorized test recipient in `from`. The response reports `processed`, `duplicates`, and `routing_exceptions`. Unknown `phone_number_id`, expired/no activation code, suspended/disconnected connections, unsupported event types, and invalid Team/CB states become routing exceptions or ignored/terminal outcomes as defined by the PRD; never paste a real Meta payload into local tools without redacting customer PII.

### Status callback payload

Use the provider message ID correlated from the outbox/attempt (in simulated mode the accepted provider ID is `simulated:{message_id}:{attempt_id}`, visible in `messages`/`outbound_attempts` through a database read as migration role or through inbox message state). `status` must be one of `sent`, `delivered`, `read`, `failed`:

```powershell
$providerMessageId = 'simulated:<message_id>:<attempt_id>'
$status = 'delivered'   # or sent / read / failed
$unixNow = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$statusBody = @"
{
  "object": "whatsapp_business_account",
  "entry": [{
    "id": "123456789012345",
    "changes": [{
      "field": "messages",
      "value": {
        "messaging_product": "whatsapp",
        "metadata": { "phone_number_id": "$phoneNumberId" },
        "statuses": [{
          "id": "$providerMessageId",
          "status": "$status",
          "timestamp": "$unixNow",
          "recipient_id": "$fromPhone"
        }]
      }
    }]
  }]
}
"@
Send-SignedWhatsAppWebhook -Body $statusBody -Secret $env:WHATSAPP_APP_SECRET
```

To simulate a failed status with provider error details, add:

```json
"errors": [{ "code": 131047, "title": "Provider failure" }]
```

Out-of-order statuses are ignored or applied monotonically; duplicates dedupe. A `sent` callback does not activate WhatsApp; only a matching `delivered` or `read` callback completes activation. A status callback whose provider ID is absent can reconcile an ambiguous `delivery_unknown` message only when `recipient_id` matches exactly one such attempt without a provider ID on that connection; multiple candidates stay unmatched.

## 6. Deterministic provider harness

### Worker simulated provider (manual local testing)

Set `WHATSAPP_PROVIDER_MODE=simulated` for the Worker. No HTTP request leaves the machine. Message body prefixes at the start of the trimmed body select deterministic outcomes:

| Agent message prefix | Provider outcome | Inbox behavior |
| --- | --- | --- |
| `[sim:reject]` | Definitive failure (`simulated_rejection`) | Message becomes `failed`; later queued messages for the conversation are paused. Assigned handler may **Retry** as a new attempt or **Skip and Continue**; both decisions are audited. |
| `[sim:retry]` | Retryable failure (`simulated_temporary_error`) | Pre-acceptance retry with bounded backoff until exhausted, then `failed`; no Delivery Unknown. |
| `[sim:ambiguous]` | Ambiguous (`simulated_ambiguous_outcome`) | Message becomes `delivery_unknown`, never auto-resent; recovery requires explicit **Retry** (new attempt) after provider acceptance is unknown or **Skip and Continue**. |
| anything else | Accepted with deterministic provider ID `simulated:{message_id}:{attempt_id}` | Message becomes `sent` (provider accepted); later status callbacks drive `delivered`/`read`/`failed`. |

These prefixes are test controls, not product features. Never run simulated mode in production; production config rejects it. To run the real direct Meta adapter locally, set `WHATSAPP_PROVIDER_MODE=meta`, configure valid `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN`, `WHATSAPP_GRAPH_API_VERSION`, and enter a real access token in the dashboard only if you have an authorized Meta test setup. This repository has **not** been live Meta verified.

### Rust deterministic provider harness (automated tests)

`backend/apps/api/tests/step04.rs` contains `SequenceProvider`, an in-memory `WhatsAppProvider` implementation that returns a pre-programmed FIFO of `ProviderOutcome` values (`Accepted`, `DefinitiveFailure`, `RetryableFailure`, `Ambiguous`) and records outbound bodies. It drives `process_whatsapp_outbound_batch` without network access, so tests deterministically exercise provider acceptance, rejection, timeout ambiguity, duplicate/out-of-order statuses, FIFO ordering, retry/skip, lease recovery, concurrent worker/restart behavior, and no automatic resend. Run targeted tests on a disposable migrated database:

```powershell
# From backend/; recreate the disposable DB first if migration files changed.
docker exec omicx-postgres-1 psql -U omicx -d postgres -v ON_ERROR_STOP=1 `
  -c "DROP DATABASE IF EXISTS omicx_step04_test WITH (FORCE);" `
  -c "CREATE DATABASE omicx_step04_test OWNER omicx;"
$env:APP_ENV = 'development'
$env:DATABASE_URL = 'postgres://omicx_app:omicx_app_dev_password@127.0.0.1:55432/omicx_step04_test'
$env:MIGRATION_DATABASE_URL = 'postgres://omicx:omicx_dev_password@127.0.0.1:55432/omicx_step04_test'
$env:REDIS_URL = 'redis://127.0.0.1:55433/2'
cargo test -p omicx-api --test step04
```

The Step 04 tests share the global provider outbox queue and serialize themselves inside the test binary with an async mutex, so they are safe under normal parallel `cargo test --workspace` execution. Use a fresh database for an isolated clean run; the full suite mutates its target database with unique test accounts/Organizations.

## 7. Testing and verification summary

Local checks run for this branch are recorded in [`testing.md`](testing.md). Minimum commands for Step 04 changes:

```powershell
# backend/
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit --deny warnings
cargo run -p omicx-api --bin generate-openapi -- ../contracts/openapi/openapi.json

# frontend/
pnpm generate:api
pnpm lint
pnpm typecheck
pnpm test
pnpm build
pnpm audit --prod --audit-level high
pnpm audit --audit-level high

# repository root
docker compose -f infrastructure/docker/compose.yaml config --quiet
```

Local tests use synthetic Meta payloads/signatures and the deterministic provider harness. They do **not** prove live Meta account behavior, live webhook delivery from Meta, BPO validation, or legal compliance; those remain external gates.

## 8. Known local-development limitations

- No live Meta Graph API calls or Embedded Signup; direct Cloud API credentials must be supplied by an Owner/Administrator for real mode.
- The simulated provider is development/test-only and rejected in production.
- The widget loader should be smoke-tested in a real browser on an allowed HTTPS origin before pilot deployment; unit/jsdom tests cover bridge validation, bilingual UI, polling, expiry, and unavailable state.
- Channel health is local configuration/lifecycle/credential readiness, not a live Meta Graph API probe.
- Attachments, templates, campaigns, automation, typing indicators, read receipts, offline forms, business-hours automation, and Routing Exception replay are out of V1.0 scope.
- One active channel credential key ID is supported; key rotation requires a drain/re-encryption procedure and secure old-key backup.
- No committed seed script or production fixture accounts; create local seed data through the real UI/API as described above.
