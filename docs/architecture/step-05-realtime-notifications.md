# Step 05 Realtime Notifications and Website Chat Delivery

Status: implemented on branch `feat/step-05-realtime-notifications` from `main` at `123579d9726ef9b40b310ad53f0b7795929f9f02`. This document describes the code and controls present in the repository. External gates (live Meta, BPO/pilot readiness, legal approval, production deployment) are not claimed.

## 1. Scope and invariants

- PostgreSQL is authoritative for Notifications, durable per-Membership realtime events, Visitor realtime tickets, and all business state.
- Redis Pub/Sub carries only ephemeral wake-up identifiers and sequences. A Redis outage never rolls back or deletes a durable Notification or event; the Worker re-publishes pending wake-ups and the WebSocket gateway runs periodic PostgreSQL reconciliation.
- The implementation remains one Rust modular monolith (API + Worker), one PostgreSQL 17 database, one Redis instance, and the existing React dashboard/widget. No new service or infrastructure dependency was introduced.
- Migration `0014_step05_notifications_realtime.sql` is forward-only. Migrations `0001`-`0013` are unchanged.
- Realtime payloads contain identifiers, entity versions, and synchronization metadata only. They never contain message bodies, visitor tokens, session cookies, channel credentials, or Customer/Visitor PII.
- Every REST read and WebSocket subscription is re-authorized against current server-side Membership state, role, Team Memberships, Supervisor assignments, and (for links) the dashboard permission vocabulary.

Out of scope and intentionally absent: AI/chatbots/automation, billing/Paymam, client portal, additional channels, WhatsApp templates/campaigns, typing indicators, presence, read receipts, attachments, Timeline, advanced analytics/export, round-robin, Routing Exception replay, fabricated Supervisor views, push notifications, sound, email/SMS/digest notification delivery, and Notification preferences. Full ADR-0011 scheduling is not implemented; bounded retention maintenance is run from the existing Worker loop.

## 2. Persisted Notification inbox

### Data and constraints

`notifications` stores `organization_id`, `recipient_membership_id`, `notification_type`, `entity_type`, `entity_id`, JSONB identifier-only `metadata`, a server-generated `dedupe_key`, `read_at`, and database timestamps. Composite foreign keys bind the Organization and Membership; `UNIQUE (organization_id, recipient_membership_id, dedupe_key)` makes notification creation idempotent under duplicate triggers/retries. Indexes cover the newest-first inbox, unread queries, and retention (`created_at, id`).

The six notification categories emitted by migration `0014` triggers include:

| Notification type | Trigger source | Identifier metadata |
| --- | --- | --- |
| `conversation_queue` | New active unassigned Conversation in a Team queue | `conversation_id`, `client_business_id`, `team_id` |
| `conversation_assigned` | Conversation assigned/claimed to a Membership | `conversation_id`, `client_business_id`, `team_id`, `assigned_membership_id` |
| `conversation_transferred` | Conversation transferred to another Team | `conversation_id`, `client_business_id`, destination `team_id` |
| `inbound_message` | New inbound customer/visitor Message on an assigned Conversation | `conversation_id`, `message_id`, `client_business_id`, `team_id`, `direction` |
| `outbound_intervention` | Terminal outbound failure (`failed`/`delivery_unknown`) needing attention | `conversation_id`, `message_id`, `client_business_id`, `team_id`, `delivery_status`, `queue_released` |
| `channel_health_failure` | Active Channel Connection suspended/failed transition | `channel_connection_id`, `client_business_id`, `channel_type` |

All creation is performed inside security-definer functions/triggers in the same PostgreSQL transaction as the triggering business mutation. A failed business transaction cannot commit an orphan Notification or event. Recipient resolution uses the established active Membership/Team/Supervisor/Client-Business scope rules; trigger helpers are not executable by `omicx_app` or `PUBLIC`.

### API and authorization

All Notification endpoints require the existing authenticated staff session cookie and an active Membership (`load_active_actor` in a transaction using the runtime `omicx_app` role with RLS context):

| Method / path | Behavior |
| --- | --- |
| `GET /api/v1/notifications` | Newest-first keyset page (`limit` 1-200 default 100, `unread_only`, `before_notification_id`) scoped to the authenticated Membership, plus `unread_count`. |
| `GET /api/v1/notifications/unread-count` | Unread count for the authenticated Membership. |
| `POST /api/v1/notifications/{notification_id}/read` | Idempotently marks one Notification read via `notification_mark_read`; returns 404 for a Notification outside the caller's Membership/Organization. Repeating the call returns the already-read row without double-counting. |
| `POST /api/v1/notifications/read-all` | Idempotently marks all unread Notifications for the authenticated Membership read and returns the updated count. |

RLS on `notifications` uses `app_can_read_notification` (security-definer, pinned `search_path`, active Membership bound to `app_current_user_id()`). Runtime table grants are `SELECT` only for `notifications`; mutations occur only through the narrow security-definer functions granted to `omicx_app`, with `PUBLIC` revoked. Notification read mutations emit `notifications_updated` / `notifications_read_all` stream events so other tabs/devices refresh; they do not write audit-event rows (no security-relevant metadata beyond the existing notification state is collected).

## 3. Durable per-Membership event stream (ADR-0010)

### Tables and ordering

- `member_event_counters` holds one row per Membership (`last_sequence`, Organization composite FK).
- `member_realtime_events` holds `event_id`, Organization, recipient Membership, positive monotonic `sequence`, `event_type`, `entity_type`, `entity_id`, nullable `entity_version`, identifier-only JSONB `payload`, `dedupe_key`, `created_at`, and nullable `notified_at`.
- Constraints enforce unique `event_id`, unique `(recipient_membership_id, sequence)`, unique `(organization_id, recipient_membership_id, dedupe_key)`, valid identifier-like event/entity types, and positive sequences. Indexes cover replay `(recipient_membership_id, sequence)`, pending wake-ups `(created_at, sequence) WHERE notified_at IS NULL`, and retention.
- `app_emit_member_event` locks/increments the Membership counter transactionally. Multi-recipient emissions obtain counters in deterministic Membership order to avoid deadlocks. Events are written only inside the business transaction, so concurrent commits for one Membership cannot expose out-of-order sequence numbers.

Triggers in `0014` emit events atomically for Conversation creation, Message creation/status changes, Conversation assignment/queue/transfer/status updates, Notification creation/read changes, and Channel health/lifecycle changes. Payloads carry identifiers such as `conversation_id`, `message_id`, `notification_id`, `team_id`, or `channel_connection_id`; never a Message body or credential.

### Wake-up and recovery

- After a durable event commits, API/Worker code publishes a Redis Pub/Sub wake-up to `omicx:realtime:member:{membership_id}` (or `omicx:realtime:visitor:{conversation_id}` for Website Chat) containing only IDs/sequences.
- The Worker periodically scans `realtime_pending_wakeups` and re-publishes missing wake-ups, then marks `notified_at`; the pending set is observable through `GET /api/v1/realtime/health` (`pending_wakeups`, oldest pending age) only for an authenticated actor.
- The staff WebSocket subscribes to its Redis wake channel before replay begins. Duplicate wake-ups are harmless because delivery always reads durable rows from PostgreSQL by sequence. A failed Redis publish never undoes the committed business transaction.
- Redis outage behavior: wake-up publishes degrade to best effort; connected sockets still advance via bounded periodic PostgreSQL reconciliation (`REALTIME_RECONCILE_INTERVAL_SECONDS`, default 15s) and on every client sync/ack/online/foreground event. Cursor replay recovers missed events up to the 7-day retention window. Socket connections are independent of Redis Pub/Sub.

### REST replay and cursor contract

`GET /api/v1/realtime/events` accepts an `after_sequence` cursor and a bounded `limit` (1-200, default 100), returning durable events for the authenticated Membership in sequence order with `high_watermark`, `has_more`, and `resync_required`. Pagination is bounded by server limits. Cursors are untrusted synchronization hints, never authorization credentials.

The WebSocket protocol (all JSON frames):

- Client → server: `{ "type": "subscribe", "cursor"?: number, "scopes"?: [...] }`, `{ "type": "sync", "cursor": number }`, `{ "type": "ack", "cursor": number }`.
- Server → client: `{ "type": "sync", "events": [...], "high_watermark": number, "has_more": boolean, "resync_required": boolean }` and `{ "type": "error", "code": "...", "message": "..." }`.

`scopes` are bounded (maximum 100 IDs per list), shape-validated (`deny_unknown_fields`), and each supplied Client Business, Team, or Conversation ID is checked against current actor visibility (`app_can_read_*`) in a user-context transaction. Unauthorized/cross-tenant/unknown IDs are rejected with an `invalid_scope_hints` error and close `1008`. Valid scope hints never filter or widen authorization. Every event and every referenced link is resolved through current authorized REST APIs on the client; receiving an event is not an authorization grant.

If a cursor predates retained history (older than seven days or absent when retention head has moved), the server responds with `resync_required` and does not silently advance past expired events. The client must fetch a complete authorized snapshot, establish a snapshot-consistent high watermark, then resume replay from that watermark. Live pushes are suppressed while resync is required.

### Staff WebSocket transport controls

- Endpoint: `GET /api/v1/realtime/ws` using the existing HttpOnly staff session cookie; no long-lived credential is placed in a URL.
- The handshake authenticates the session, loads the active actor, requires `ViewWorkspace`, and validates the request `Origin` against the configured trusted origins (exact match; missing/mismatched Origin rejected).
- `realtime_staff_authorization_key(membership_id)` fingerprints Organization, role, active Teams, active Supervisor assignments, and manager Client-Business visibility. It is re-checked on subscribe/sync/ack, before live pushes, and during periodic reconciliation.
- Close semantics: session/membership revocation or invalid session closes `4401`; role/Team/Supervisor/Client-Business access changes close `4403`. The client refreshes auth/state and reconnects only when the session and Membership remain valid.
- Bounded controls: handshake timeout 10s; configurable heartbeat (`REALTIME_HEARTBEAT_SECONDS`, default 25s, min 5s), idle timeout (`REALTIME_IDLE_TIMEOUT_SECONDS`, default 90s, min 15s), reconcile interval (`REALTIME_RECONCILE_INTERVAL_SECONDS`, default 15s, min 1s), global connection cap (`REALTIME_MAX_CONNECTIONS`, default 1024), and per-Membership cap (`REALTIME_MAX_CONNECTIONS_PER_MEMBERSHIP`, default 5). Frame/message/transport write buffer sizes are bounded; unknown JSON fields/frames, oversized messages, out-of-order acks, and invalid acks produce protocol errors/close `1008`. Backpressure/timeouts terminate stalled sockets without blocking other connections. Exceeding connection limits returns `429`.

## 4. Dashboard experience

- `RealtimeProvider` owns the authenticated staff session's realtime connection, cursor, notification list/unread count, read mutations, and invalidation listeners. `NotificationCenter` renders the header bell with unread badge (`99+` cap with full `aria-label` count), a dialog panel with loading/empty/error states, refresh, mark-one, mark-all-read, timestamps, and safe navigation links derived from identifier metadata and current permissions (`ViewChannels` / `ViewMemberships` / Inbox links). Actions block duplicate submits while pending and show inline errors.
- Navigation from a Notification uses server-returned identifiers only: Conversation targets navigate to `/inbox/{conversationId}`; channel/membership targets require the corresponding current permission. The destination page fetches canonical authorized data.
- `ChannelsInbox` and conversation detail subscribe to `useRealtimeInvalidation` and refetch canonical authorized data without a full page reload. Conversation detail also keeps a bounded 30s fallback poll. Existing conversations remain visible while refreshing (no blanking).
- Reconnect uses bounded exponential backoff with jitter (base 1s, cap 15s), plus `online` and foreground `visibilitychange` recovery. Resync validates `high_watermark`, contiguous sequence gaps, duplicates/out-of-order events, and `has_more`; it refreshes canonical Notifications and invalidates pages before persisting a cursor or acknowledging. A failed reconciliation never advances the cursor.
- Accessibility/responsiveness: labeled bell/panel/controls, focus movement and Escape/outside-click dismissal, status/live regions, pending/disabled states, semantic headings/lists, visible focus styles, and token-based contrast. CSS supports 1440/1280/768/390px layouts with the panel constrained to viewport width/height and a bottom-sheet adaptation on narrow screens. No sound/push/email/SMS/preferences are implemented.

### Multi-tab behavior (ADR-0010 §14)

- When both Web Locks and BroadcastChannel are available, tabs compete for `omicx-staff-realtime-leader:{membershipId}` using `navigator.locks.request(..., { ifAvailable: true })`.
- The leader holds the only staff WebSocket, processes durable events, refreshes canonical Notifications, persists the shared cursor in IndexedDB (database `omicx-realtime`, store `cursors`, key `membership:{membershipId}:shared`), acknowledges to the server, and broadcasts identifier-only invalidations plus status to followers via BroadcastChannel. Followers update notification/page state from BroadcastChannel and their own authorized REST refresh (never trusting broadcast payloads as data/authorization) and send a hello so the leader reports current status.
- On leader unload/crash/lock release, a waiting follower acquires the lock, refreshes canonical Notifications with a snapshot invalidation, loads the shared persisted cursor, opens one socket with that cursor, and resumes. Events committed during handover are replayed from the durable stream; snapshot-before-cursor order prevents skipping events.
- Conservative fallback: if either Web Locks or BroadcastChannel is unavailable, each tab opens its own connection and uses a tab-isolated cursor key (`membership:{membershipId}:tab:{sessionStorage tab id}`). A tab never writes or advances another tab's cursor in fallback mode. `localStorage` is used only when IndexedDB is unavailable (with fallback storage for the tab id if `crypto.randomUUID` is unavailable).

## 5. Website Chat realtime

- `widget` keeps the existing first-party storage and validated host `postMessage` bridge. It requests a short-lived single-use ticket through `POST /api/v1/public/website-chat/{public_id}/realtime-ticket` with the existing `X-OMICX-Visitor-Token` and `X-OMICX-Host-Origin` headers. The ticket is opaque 256-bit material; only its SHA-256 hash (43-char base64url) is stored in `visitor_realtime_tickets`, with 60-second expiry, `host_origin`, Visitor/channel/Organization/Client-Business FKs, and `consumed_at`.
- The widget opens `ws(s)://.../api/v1/public/website-chat/realtime?ticket=...` (derived from the API base; no long-lived Visitor token in the URL). The server validates request `Origin` equal to the ticket's stored `host_origin`, consumes the ticket atomically before upgrade (single use; replay/expired/invalid rejected `401`/`403`), and scopes the connection to the Visitor's channel and one authorized active Conversation. Resolved conversation closes `4409 conversation_resolved`; expired/revoked Visitor session closes `4401`. No ticket cross-channel/cross-Organization reuse is possible.
- Visitor frames contain only `{"conversation_id": UUID, "message_id": UUID}`. No bodies, PII, tokens, or credentials are sent over the socket. The widget sends `{ "type": "subscribe", "after_message_id"?: UUID }` using the canonical last fetched message ID, then on every frame fetches canonical messages through the public Website Chat API (`?after_message_id=...`), merges/dedupes/sorts, renders, and only advances the canonical cursor from canonical API responses. Optimistic send responses do not advance the cursor. Duplicate/out-of-order events and reconnects recover via the canonical cursor.
- If the ticket endpoint/WebSocket is unavailable, the widget falls back to bounded 4-second canonical polling with exponential ticket/WS reconnect and shows translated English/Arabic connection status. Token expiry/resolved rules are preserved (explicit new chat only; no silent session creation); resolved conversations stop reconnect attempts. English/Arabic LTR/RTL remain supported; no typing indicators/read receipts/attachments were added.
- Public ticket issuance and WebSocket handshake are rate limited (`WebsiteChatRealtimeTicket` / `WebsiteChatRealtime`), origin-checked, and input-shape-validated before database work. Wake-up publishes are best effort and never gate canonical persistence.
- Relevant SQL helpers: `website_chat_issue_realtime_ticket` (allows issuing a ticket for a valid visitor session even before an active Conversation exists; emits events once active), `website_chat_consume_realtime_ticket`, `website_chat_visitor_realtime_state`, `app_conversation_website_visitor`, and `app_conversation_visitor_latest_message_id`; all are security-definer with pinned `search_path`, narrow grants, and `PUBLIC` revoked.

## 6. Bounded retention

Retention functions use database `NOW()` and accept a clamp of 1-5000 rows per call (default 1000), selecting ordered expired rows with `FOR UPDATE SKIP LOCKED` and deleting by primary key for bounded, concurrent-safe batches:

| Function | Deletes only | Window / condition |
| --- | --- | --- |
| `retention_purge_notifications` | Rows in `notifications` | `created_at < NOW() - INTERVAL '90 days'` |
| `retention_purge_member_realtime_events` | Rows in `member_realtime_events` | `created_at < NOW() - INTERVAL '7 days'` |
| `retention_purge_expired_visitor_tickets` | Rows in `visitor_realtime_tickets` | `expires_at <= NOW()` |

The existing Worker loop invokes one bounded maintenance pass (`run_realtime_maintenance`, batch limit 1000) after pending-wake publishing on its first tick and every tenth tick, logging only when counts are non-zero. Retention never touches Conversations, Messages, audit events, Routing Exceptions/unresolved outbound attempts, pending outbox email rows, or any legal-hold data; no invented session lifetime is applied. Each function is idempotent (re-running deletes zero rows when nothing is expired), indexed, narrow-granted only to `omicx_app`, and revoked from `PUBLIC`; deletions are observable in Worker logs and the bounded purge functions can be invoked independently for operational verification.

## 7. Configuration and operational notes

New optional runtime settings (with development defaults and validation in `omicx-runtime`):

- `REALTIME_HEARTBEAT_SECONDS` (default 25, minimum 5)
- `REALTIME_IDLE_TIMEOUT_SECONDS` (default 90, minimum 15)
- `REALTIME_RECONCILE_INTERVAL_SECONDS` (default 15, minimum 1)
- `REALTIME_MAX_CONNECTIONS` (default 1024)
- `REALTIME_MAX_CONNECTIONS_PER_MEMBERSHIP` (default 5)

`GET /api/v1/realtime/health` (authenticated active staff) reports safe realtime telemetry: `durable_store: "ok"`, `wake_transport` (`ok`/`degraded` from Redis health), global `pending_wakeups` count and `oldest_pending_seconds` from `realtime_telemetry()`, and process-local `active_connections` / `total_connections_opened` counters, without exposing payloads, membership IDs, or credentials. `/health/ready` continues to report Redis as `degraded` rather than failing the API when PostgreSQL is healthy.

Local testing instructions and the deterministic WS/Redis-outage/retention verification procedure are in [`../development/step-05-realtime-local-testing.md`](../development/step-05-realtime-local-testing.md). Scope coverage and residual gaps are tracked in [`step-05-gap-matrix.md`](step-05-gap-matrix.md); the security audit and threat model are in [`../security/step-05-audit-and-threat-model.md`](../security/step-05-audit-and-threat-model.md).
