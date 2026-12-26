# Step 04: Channels and Conversation Core

This document describes the Step 04 vertical slice implemented on top of the Step 01-03 foundation: Website Chat and direct Meta WhatsApp Cloud API Channel Connections, channel activation tests, Customer/Visitor identities, Conversations, Messages, durable WhatsApp outbound delivery, webhook ingestion, Routing Exceptions, and the operational dashboard and bilingual Website Chat widget.

No existing ADR was rewritten. Forward-only migrations add the Step 04 schema and database functions. The implementation stays inside the modular monolith (Rust/Axum API, Rust Worker, PostgreSQL 17, Redis 8.2, React dashboard/widget) and adds no new service or framework.

## Product validation and external gates

The PRD product validation gate remains **NOT PROVIDED / NOT VERIFIED**. This document distinguishes:

- **Locally implemented**: code and forward-only migrations are present in this branch.
- **Locally tested**: automated Rust integration/unit tests and frontend Vitest tests pass locally, including a fresh PostgreSQL 17 database.
- **CI verified**: GitHub Actions CI and Security workflows passed for PR #4 on the outbound-claim fix commit `dfbf8d8` (all jobs including Backend (Rust), Frontend (React/TypeScript), Compose validation, secret scan, CodeQL, dependency audits, and dependency review); local evidence remains distinguished from live/external gates.
- **Live Meta verified**: **NOT VERIFIED**. No real Meta Business account, live phone number, or live webhook endpoint was used. The direct Meta adapter is exercised by deterministic provider harnesses and request/response classification unit tests only.
- **BPO validated**: **NOT VERIFIED**. No discovery interviews, pilot commitments, pricing, or operational outcome claims were fabricated.
- **Legally reviewed**: **NOT VERIFIED**. No legal/compliance approval is claimed.

## Domain model and migrations

PostgreSQL 17 remains the source of truth. All Step 04 migrations are new forward-only files:

- `backend/migrations/0009_step04_channels_conversation_schema.sql`: tables, composite foreign keys, partial unique indexes, validation/guard triggers, RLS policies, and narrow table grants.
- `backend/migrations/0010_step04_channel_and_website_functions.sql`: channel lifecycle and website visitor security-definer functions.
- `backend/migrations/0011_step04_conversation_functions.sql`: conversation claim/assign/return/transfer/status, reply, recovery, eligible handler, and transferable Team functions.
- `backend/migrations/0012_step04_outbound_webhook_functions.sql`: outbound claim/state functions, lease reaping, ineligible queue sweep, WhatsApp webhook ingestion, delivery-status correlation, Delivery Unknown reconciliation, Routing Exceptions, and test-content purge.
- `backend/migrations/0013_step04_outbound_claim_lock_message.sql`: forward-only concurrency fix for `outbound_claim_next`; locks the candidate conversation and message rows together so a stale READ COMMITTED candidate snapshot rechecks the updated message and skips an already-claimed row instead of returning an empty batch.

### Tables

| Table | Purpose and key invariants |
| --- | --- |
| `channel_connections` | One Client Business and one default receiving Team per connection; channel type `website_chat` or direct `whatsapp`; lifecycle `draft` → `pending_verification` → `active`, plus `suspended` / `disconnected`. WhatsApp `phone_number_id` is retained as a disconnected tombstone for webhook routing. |
| `channel_allowed_origins` | At least one exact HTTPS origin required for Website Chat activation; bounded origin count; no wildcards or paths. |
| `channel_credentials` | Encrypted WhatsApp access token ciphertext/nonce/key ID; AES-256-GCM with channel-bound associated data; no API response field ever returns it; deleted on disconnect. |
| `channel_activation_tests` | One activation-test lifecycle per attempt with expiry, stored hash of the single-use code/verifier, status, and terminal outcome timestamps. |
| `customers` | Customer records scoped to exactly one Client Business; never shared or fuzzy-matched across Client Businesses. |
| `customer_channel_identities` | Verified channel identities under a Customer; provider identifier correlation. |
| `visitors` | Anonymous Website Chat visitor identities scoped to one Client Business and connection, with hashed opaque token, origin binding, and expiry; activation-test visitors link to `test_identities`. |
| `test_identities` | Flagged activation-test identities that are excluded from normal Customer matching rules. |
| `conversations` | Exactly one Client Business and Channel Connection; one participant identity except activation-test identity; one Team; optional assigned handler with Team-membership guard; at most one non-resolved conversation per identity/connection; `resolved` is terminal. |
| `messages` | Inbound/outbound/system messages; immutable body validation; outbound delivery state (`queued`, `sending`, `accepted`/`sent`, `delivered`, `read`, `failed`, `delivery_unknown`); queue release markers for Skip and Continue. |
| `outbound_attempts` | One row per provider attempt; attempt number; provider message ID correlation; provider error code; timestamps. No exactly-once claim. |
| `whatsapp_webhook_events` | Durable dedupe ledger keyed by canonical event content/provider identifiers; persisted before webhook acknowledgement. |
| `routing_exceptions` | Terminal exceptions for unknown, unmatched, disabled, invalid-team, suspended/disconnected, or archived routing; tenant-scoped rows are readable by Owners/Administrators; unscoped rows are operational-only and hidden by RLS from tenant users. |

Composite foreign keys bind Organization, Client Business, Team, connection, identity, and conversation relationships so cross-Organization or cross-Client-Business links fail at the database. Runtime role `omicx_app` is `NOBYPASSRLS`; it receives SELECT policies plus narrow `EXECUTE` grants for security-definer functions with pinned `search_path = pg_catalog, public`; direct runtime INSERT/UPDATE grants on new tables are absent. Internal helper functions revoke `PUBLIC` and `omicx_app` execute.

## Authorization additions

New permissions are derived server-side from the active Organization Membership:

| Permission | Owner | Administrator | Supervisor | Support Agent |
| --- | --- | --- | --- | --- |
| `view_channels` | Yes | Yes | Yes | Yes |
| `manage_channels` | Yes | Yes | No | No |
| `view_inbox` | Yes | Yes | Yes | Yes |
| `view_routing_exceptions` | Yes | Yes | No | No |

RLS further narrows channel/conversation visibility by Organization, assigned Client Business (Supervisor), active Team Membership (Support Agent), and conversation assignment/history. Sending replies and retrying/skipping failed outbound messages require the conversation's assigned handler; Owner/Administrator/Supervisor management scope can assign/transfer/change status but does not bypass handler assignment for customer-facing send. Owners/Administrators must hold active Team Membership to claim or send in that Team, consistent with Step 03 Team Membership rules.

## Channel lifecycle and secret handling

- Only Owners/Administrators can create, configure, verify, activate, suspend, resume, or disconnect Channel Connections.
- Credentials are validated, encrypted with a channel-bound AAD using a dedicated `CHANNEL_CREDENTIALS_KEY` (separate from the email outbox key), stored in `channel_credentials`, and never returned by any API response or written to logs/audit metadata.
- Disconnect clears credentials, configuration, allowed origins, and public widget identity while retaining the connection tombstone needed for webhook routing and history; visitors are revoked.
- Suspension blocks new inbound conversation creation, Website Chat session/send activity, and outbound sends; existing conversations and messages remain readable. Signed delivery-status callbacks may still update existing outbound delivery state without creating inbound messages or resetting windows.
- Health is local configuration/credential/lifecycle readiness (missing origins/credentials, suspended/disconnected, pending verification, inactive Client Business/Team). It is not a live Meta Graph API probe.
- One active encryption key ID is supported. Key rotation requires draining/re-encrypting credentials and retaining old key backups for retained ciphertext/backups.

## Website Chat

### Public API and visitor tokens

- `GET /api/v1/public/website-chat/{public_id}/bootstrap`
- `POST /api/v1/public/website-chat/{public_id}/session`
- `GET/POST /api/v1/public/website-chat/{public_id}/messages`

The connection's `public_id` and the `X-OMICX-Host-Origin` header are validated against stored allowed origins. Bootstrap returns a generic unavailable state without widget configuration for draft, pending, suspended, disconnected, archived Client Business, or inactive Team states.

A visitor token is 256 bits of URL-safe random data returned once; only its SHA-256 base64 hash is stored. Opening a session or sending a message refreshes the 30-day visitor expiry; polling does not. Invalid, expired, wrong-origin, or wrong-scope tokens are rejected. Public routes use route-specific body limits (8 KiB session, 64 KiB messages) and Redis-backed source/account rate limits checked before malformed-body rejection; the visitor message body is trimmed before storage/response.

### Widget and host bridge

- `frontend/apps/widget/public/omicx-chat-loader.js` injects a fixed responsive iframe from a validated HTTPS widget origin (localhost HTTP allowed for local development) and validates `postMessage` source/origin/protocol/public connection ID. Visitor tokens live only in host first-party `localStorage` (`omicx:visitor:{publicId}`) with an in-memory fallback; tokens are never placed into the widget URL.
- `frontend/apps/widget/src/bridge.ts` implements `omicx-website-chat-bridge-v1`. Token responses require exact `window.parent` source, exact `host_origin`, protocol/public ID/request ID equality, and 43-character URL-safe token shape. The initial non-secret token request uses `*` target only because the parent origin is not yet known; the response and all token writes/clears target the exact host origin.
- The widget supports English/Arabic with LTR/RTL layout, 4-second polling, generic unavailable state, explicit "Start a new chat" after expiry, a test-mode banner, and reduced-motion-compatible styling.
- Explicitly excluded in V1.0: typing indicators, read receipts, attachments, offline forms, and business-hours automation.

## WhatsApp activation and direct Meta Cloud API

### Activation test

1. Owner/Administrator enters the phone number ID, WABA ID, access token, and an authorized test recipient phone number.
2. `POST /api/v1/channels/{id}/verification` issues an 8-digit single-use code valid for 10 minutes. The plaintext code is returned once in the response to the Owner/Administrator UI; only a constant-time-comparable hash is persisted.
3. The recipient sends the code to the connected business number. A signed webhook is correlated by stored connection `phone_number_id` and normalized recipient phone; a matching code creates a flagged Test Identity and text-only Test Conversation.
4. An eligible handler replies through the normal outbound pipeline. Provider `accepted`/`sent` does not activate the channel; only a matching signed `delivered` or `read` callback completes activation to `active`.
5. Unmatched inbound webhooks become terminal Routing Exceptions. Test content is hard-purged 30 days after its terminal outcome (keyed by terminal activation-test status and `COALESCE(completed_at, expires_at)`, not creation time), retaining minimized/redacted audit metadata and terminal test bookkeeping.

### Webhook verification and ingestion

- `GET /api/v1/webhooks/whatsapp` implements Meta's verify-token handshake using `WHATSAPP_VERIFY_TOKEN`.
- `POST /api/v1/webhooks/whatsapp` verifies `X-Hub-Signature-256` HMAC-SHA256 over the raw body using `WHATSAPP_APP_SECRET` in constant time before parsing.
- Body size is capped at 256 KiB; entries/events and payload shapes are strictly parsed. Unknown event keys receive a deterministic SHA-256 fingerprint so duplicates dedupe without storing arbitrary event names as keys.
- Events are durably persisted/deduplicated before HTTP acknowledgement; duplicates never create duplicate Messages, Conversations, transitions, or window resets.
- Tenant resolution uses the stored connection `phone_number_id`; suspended/disconnected/archived/invalid-team states follow the PRD lifecycle and become terminal Routing Exceptions where required.
- Status/error processing correlates provider IDs; signed status callbacks can update existing outbound messages even during suspension. A status callback for an unknown provider ID may reconcile a `delivery_unknown` message only when the recipient phone identifies exactly one such message without a provider ID on that connection; multiple candidates remain unmatched.

### Outbound reliability

- Agent send persists the message/attempt intent first; the API never calls Meta synchronously.
- The Worker drains a FIFO per-conversation queue in Agent send order. For WhatsApp, one unresolved attempt is active per conversation; later queued messages remain paused behind a failed or Delivery Unknown message.
- Provider outcomes: `accepted` transitions to `sent` (provider acceptance ≠ delivery), `sent`/`delivered`/`read` statuses release later queue items; `failed`/`delivery_unknown` block the queue; retryable errors are bounded retries for pre-acceptance attempts only.
- Ambiguous network/timeout/5xx/malformed-success outcomes become Delivery Unknown. They are never resent automatically.
- The assigned handler can explicitly Retry as a new attempt or choose Skip and Continue. Skip keeps the failed/Delivery Unknown message state and sets `queue_released_at` / `queue_release_reason = 'skip_and_continue'`; retry is disallowed after Skip. Every recovery decision is audited.
- Worker configuration rejects `WHATSAPP_OUTBOUND_LEASE_SECONDS <= WHATSAPP_REQUEST_TIMEOUT_SECONDS` so another worker cannot reap and resend an in-flight request.
- Outbound claiming locks the candidate conversation and message rows with `FOR UPDATE ... SKIP LOCKED`; if another worker commits a queued message as `sending` after the claim statement took its READ COMMITTED snapshot, the message-row EvalPlanQual recheck excludes that row and claiming continues to the next eligible conversation instead of consuming the batch limit on a stale row.
- The simulated provider is development-only and never allowed under `APP_ENV=production`; production requires `WHATSAPP_PROVIDER_MODE=meta`, `WHATSAPP_APP_SECRET`, and `WHATSAPP_VERIFY_TOKEN`.

### 24-hour customer service window

The WhatsApp 24-hour window is computed server-side from the original qualifying inbound customer message timestamp on that conversation. Agent outbound messages, delivery receipts, reads, calls, reactions, Website Chat messages, and system events never reset it. The API rejects free-form replies outside the window with `reply_window_closed`.

## Conversation lifecycle and API

Authenticated routes:

- Channels: `GET/POST /api/v1/channels`, `GET/PATCH /api/v1/channels/{id}`, `PUT .../website-chat`, `PUT .../whatsapp`, `POST .../verification`, `POST .../activate`, `POST .../suspend`, `POST .../resume`, `POST .../disconnect`, `GET .../health`.
- Conversations: `GET /api/v1/conversations`, `GET .../{id}`, `GET/POST .../{id}/messages`, `POST .../{id}/claim`, `POST .../{id}/assign`, `POST .../{id}/return-to-queue`, `POST .../{id}/transfer`, `PATCH .../{id}/status`, `POST .../{id}/messages/{message_id}/retry`, `POST .../{id}/messages/{message_id}/skip`, `GET /api/v1/routing-exceptions`.

Conversation detail includes `eligible_handlers` and `transferable_teams`. `conversation_transferable_teams` is a security-definer function restricted to callers who can already read the conversation and returns only active Teams in the same Client Business, excluding the current Team. This lets an assigned Support Agent perform an authorized transfer without weakening Step 03 Team-list RLS for unrelated workspaces.

Conversation mutation responses are built from a pre-mutation snapshot plus the trusted security-definer mutation row so an assigned handler who loses post-mutation RLS visibility after handing off or transferring still receives the successful mutation response.

## Dashboard and widget UI

- Dashboard routes `/channels`, `/inbox`, `/inbox/:conversationId`, and `/routing-exceptions` are permission-gated and server-authority-aware.
- Channel administration supports Website Chat configuration/preview instructions, allowed origins, WhatsApp credentials, one-time activation code display, activation gating, health refresh, suspend/resume, and confirmed disconnect. The card is keyed by stable channel ID and synchronizes fields on server reloads so the one-time code and form state survive parent refreshes.
- Inbox supports filters/lists, conversation detail, message history, WhatsApp window state, assignment/claim/handoff/return/transfer, status resolution with explicit confirmation, replies, retry/skip with explicit inline confirmation for Delivery Unknown/failed attempts, and Routing Exceptions without replay controls.
- The layout preserves official OMICX branding/assets, Navy/Blue tokens, responsive B2B styling, and reduced-motion expectations. Staff dashboard remains English-only.

## Explicitly deferred and out of V1.0

Instagram, Messenger, email, SMS, voice, BSPs, Embedded Signup, templates, campaigns, AI/chatbots, workflow automation, billing, client portal, attachments, typing indicators, read receipts, offline forms, business-hours automation, round-robin assignment, Routing Exception replay, Visitor Handoff, customer timeline, and platform admin/impersonation are not implemented. Live Meta verification, BPO pilot validation, and legal review are external gates.

## Verification map

- `backend/apps/api/tests/step04.rs` (4 large end-to-end tests; serialized by a test-process mutex because the provider outbox queue is global):
  1. Website Chat activation, allowed-origin bootstrap, visitor tokens/origin/scope, bilingual body persistence, suspension/disconnect, tenant/Client Business isolation.
  2. WhatsApp activation code, signed webhook verification/rejection, malformed/duplicate/unknown/disconnected handling, 24-hour window immutability, routing exceptions, disconnect credential clear.
  3. Outbound FIFO, definitive failure, ambiguous Delivery Unknown, duplicate/out-of-order statuses, retry as new attempt, Skip and Continue, lease recovery, no automatic resend, concurrent worker/restart idempotency.
  4. Conversation claim/handoff/return/transfer/status, same-Client-Business Team transfer, cross-Client-Business rejection, pending→open, resolved terminal behavior, new conversation in current default Team, RLS visibility.
- Rust unit tests cover Meta signature vectors/classification, credential AAD/redaction, origin/phone/logo/color validation, token hashing/entropy, webhook strict parsing, and worker retry timing.
- `frontend/apps/dashboard/src/channels-inbox.test.tsx`: permission-gated navigation, channel configuration/one-time code/disconnect gating, closed-window/Disabled reply + Delivery Unknown confirmation, routing exception list without replay.
- `frontend/apps/widget/src/App.test.tsx`: bilingual branding/RTL, visitor send/agent reply rendering, suspended state without config leak, explicit expired-session recovery, forged/mismatched/wildcard/wrong-scope bridge rejection.
- Exact commands and results are recorded in `docs/development/testing.md`, `docs/development/step-04-channel-setup-and-simulation.md`, and the PR description.
