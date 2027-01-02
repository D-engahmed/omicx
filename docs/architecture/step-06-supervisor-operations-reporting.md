# Step 06 Supervisor Operations and Operational Reporting

Status: implemented on branch `feat/step-06-supervisor-operations-reporting` from verified `main` at `a9ed4b79608646bcb0b95f2569e693ef2a7e7ef4` (PR #6 merged). This document describes the code and controls present in the repository. External gates (live Meta, BPO/pilot validation, legal approval, production readiness) are not claimed.

## 1. Scope and invariants

- PostgreSQL remains authoritative for Conversations, Messages, assignment state, reporting metrics, and authorization scope.
- The implementation reuses the existing Rust/Axum API, SQLx/PostgreSQL 17, Redis, Worker, OpenAPI contract, generated TypeScript client, and React/TypeScript dashboard. No new service, scheduler, cache, or infrastructure dependency was added.
- Forward-only migration `0015_step06_supervisor_operations_reporting.sql` adds `conversations.unassigned_since`, reporting indexes, the queue-clock trigger, internal authorization/scope helpers, and four execute-granted reporting functions. Migrations `0001`-`0014` are unchanged.
- Owners and Administrators report on all Client Businesses in their active Organization Membership; Supervisors report only on Client Businesses with an active Supervisor assignment; Support Agents have no reporting view. Role, Client Business scope, Organization isolation, and RLS are enforced on the server.
- Durations are continuous wall-clock time. Storage is UTC; local reporting dates and displayed Conversation timestamps use each Client Business's IANA timezone (default `Africa/Cairo`).
- Test Conversations (`is_activation_test = TRUE`) are excluded from every reporting metric and workload count.
- Standard operational summary only: no custom report builder, scheduled delivery, CSV/PDF export, Audit Log UI, or full maintenance scheduler was added.

## 2. Data and database design (migration `0015`)

### Assignment-return clock

`conversations.unassigned_since TIMESTAMPTZ` tracks when an unassigned, non-resolved Conversation most recently entered the queue.

- Backfill: existing non-resolved unassigned Conversations receive `created_at` because no historical queue-return timestamp exists; this is the only safe lower-bound clock for the pre-migration backlog.
- Consistency constraint `conversations_unassigned_since_consistent` enforces `(unassigned_since IS NOT NULL) = (status <> 'resolved' AND assigned_membership_id IS NULL)`.
- Before insert/update trigger `app_track_conversation_unassigned_since()` is a pinned-`search_path` security-definer trigger function, not executable by `omicx_app` or `PUBLIC`. Direct runtime table mutation is unavailable (`conversations` and `messages` have `SELECT`-only grants for `omicx_app`); lifecycle mutations run through existing Step 04 security-definer functions.
- Insert: a non-resolved unassigned Conversation defaults `unassigned_since` to `created_at` and then database `NOW()`; tests running as the migration role may supply an explicit fixture clock. Assigned or resolved inserts force `NULL`.
- Update: assigned or resolved rows force `NULL`. A newly unassigned Conversation, a Conversation returned to the queue, a Pending Conversation reopened to Open by a qualifying inbound, a resolved Conversation reopened, or a Conversation moved to another Team (including when it was already unassigned) receives a fresh database `NOW()` queue clock. Other in-place updates preserve the existing or explicitly supplied clock.
- The reset rules prevent stale assignment history or a Team transfer from hiding or fabricating the 15-minute unassigned delay; regression tests cover return-to-queue, Team transfer, transfer while already unassigned, and Pending-to-Open reopening.

### Reporting indexes

Partial indexes cover the exact reporting predicates without changing write semantics:

- `conversations_reporting_live_idx` on Organization/Client Business/Team/assignee/`unassigned_since` for non-test Open Conversations.
- `conversations_reporting_workload_idx` for non-test Open/Pending individually assigned Conversations.
- `messages_reporting_inbound_idx` for customer/visitor inbound Messages, newest first.
- `messages_reporting_outbound_idx` for outbound Agent Messages, oldest first.

### Authorization helper and SQL functions

All reporting functions are `SECURITY DEFINER`, owned by the migration role, with `SET search_path = pg_catalog, public`. `PUBLIC` execute is revoked. Internal helpers (`app_operations_authorized_businesses`, `app_operations_open_conversation_metrics`) and the trigger function are not granted to `omicx_app`; only the four public reporting functions are granted to `omicx_app`.

- `app_operations_authorized_businesses()` resolves the active occupying Membership for `app_current_user_id()` (the database has a unique active/suspended occupying slot per User Account), allows an active Owner/Administrator all Organization Client Businesses, allows an active Supervisor only Client Businesses with an active, unremoved Supervisor assignment, and returns no rows for a Support Agent, inactive Membership, removed assignment, or other Organization.
- `app_operations_open_conversation_metrics(p_as_of)` evaluates every non-test Open Conversation in active authorized Client Businesses and active Teams, with authoritative database timestamps, channel type, assignment, latest qualifying inbound Message, and delayed flags. The same function feeds live queues, live Conversation lists, and summary delayed counts.
- `operations_live_queues(p_as_of)` returns one row per active Team under active authorized Client Businesses with Open, Pending, Unassigned Open, and Delayed Open counts. Teams with no Conversations still appear with zero counts.
- `operations_live_conversations(p_limit, p_as_of)` returns Conversations where `is_unassigned OR is_delayed`, ordered by delayed severity and age, with the combined matching total. The limit is clamped to `1..=500` (default 500). A Conversation appears in both the unassigned and delayed result lists when both conditions are true.
- `operations_live_workload()` returns current Open plus Pending individually assigned workload for each active authorized Client Business keyed by eligible active Team handler Membership (Owner/Administrator/Support Agent) or any Membership with individually assigned Open/Pending Conversations. Suspended/inactive Businesses are excluded from current live workload.
- `operations_summary(p_from, p_to, p_as_of)` returns all authorized Client Businesses, including archived Client Businesses for historical reporting, with local period UTC bounds, FRT cohort counts/average, current delayed count, and the Client Business lifecycle state. Archived businesses therefore report historical cohorts and empty current workload. The function also rejects `p_to - p_from >= 366` in SQL as defense in depth beyond handler validation.

## 3. Metric semantics

### Period bounds

`from` and `to` are required inclusive calendar dates (`YYYY-MM-DD`) between `2000-01-01` and `2100-12-31`, with `from <= to` and at most 366 inclusive days. For each Client Business, `period_start` is `from` at local midnight in its IANA timezone converted to UTC and `period_end` is the day after `to` at local midnight converted to UTC. Cohort matching uses the half-open UTC interval `[period_start, period_end)`, so DST transitions follow the IANA timezone rules.

### Qualifying inbound and First Response Time

- A qualifying inbound Message is a persisted `messages` row with `direction = 'inbound'` and `author_type IN ('customer', 'visitor')` on a non-test Conversation. Reactions, delivery/read receipts, calls, status callbacks, and system/non-message items do not qualify.
- The FRT cohort for a Client Business is every non-test Conversation whose earliest qualifying inbound Message timestamp (`MIN(messages.created_at)`) falls inside that Client Business's selected local period bounds. Conversations are counted once; duplicate Messages or duplicate callbacks cannot add a second cohort row.
- FRT uses continuous wall-clock time from the Conversation's first qualifying inbound Message to its earliest successful outbound Agent text reply created at or after that inbound. The successful reply must have `direction = 'outbound'`, `author_type = 'agent'`:
  - WhatsApp: `delivery_status IN ('sent', 'delivered', 'read')`; provider acceptance alone (`queued`/failed/`delivery_unknown`) does not count. The reply timestamp is the earliest non-null success timestamp among `sent_at`, `delivered_at`, and `read_at`, falling back to `updated_at` and then `created_at`.
  - Website Chat: `delivery_status = 'delivered'`; timestamp is `delivered_at`, falling back to `updated_at` and then `created_at`.
- The summary exposes the cohort Conversation count, answered count, unanswered count (`count - answered`), and average FRT over answered Conversations only. Average is `NULL` when there are no answered Conversations. Unanswered cohort Conversations remain counted in the period; a later successful reply can answer a previously unanswered current Conversation on the next request.

### Delayed Conversation

An Open, non-test Conversation in an active authorized Client Business and active Team is delayed when either condition is strict (`>`):

1. It has no assigned Membership and `p_as_of - unassigned_since > 15 minutes` (fallback `created_at` if a null clock is ever observed), or
2. It has a latest qualifying inbound Message, has no successful outbound Agent reply after that inbound Message (same channel success rules as FRT), and `p_as_of - latest_inbound_at > 60 minutes`.

The latest qualifying inbound is selected by `(created_at DESC, id DESC)`, and a successful Agent reply counts as answering it only when `(created_at, id)` is later than that inbound, so ties are deterministic. Pending and Resolved Conversations are not delayed; Test Conversations are excluded. A Conversation may be flagged as both unassigned-delayed and unanswered-delayed. Evaluation uses database time and strict thresholds; exactly 15 or 60 minutes is not delayed.

### Agent workload

Agent workload is the count of non-test Open plus Pending Conversations individually assigned to a handler Membership, split into Open, Pending, and total. Resolved and unassigned Conversations do not count. Live workload uses active authorized Client Businesses and active Teams; Summary nests current workload per authorized Client Business (empty for archived businesses).

## 4. API and authorization

| Method / path | Response |
| --- | --- |
| `GET /api/v1/operations/live` | Current `generated_at`, active Team `queues`, capped `unassigned_conversations` and `delayed_conversations` (up to 500 matching rows combined), `agent_workload`, and `truncated`. |
| `GET /api/v1/operations/summary?from=YYYY-MM-DD&to=YYYY-MM-DD` | Selected `period`, `generated_at`, and per-Client-Business summary rows with local UTC bounds, FRT cohort metrics, current delayed count, lifecycle state, and nested current workload. |

Handlers (`backend/apps/api/src/operations/handlers.rs`) run inside `begin_user_transaction` using the runtime `omicx_app` role with transaction-local user context and call `load_actor_context`, then require `Permission::ViewOperations` (granted to Owner, Administrator, and Supervisor only). Unauthenticated requests receive `401`; Support Agents and inactive Memberships receive `403`. The API never accepts a Client Business, Team, Organization, Membership, or role parameter for scope selection; scope is derived server-side from the authenticated Membership and active Supervisor assignments.

The handler validates dates strictly (format, leap years, range, ordering, maximum 366 inclusive days) and binds dates as parameters. Invalid selections return `400` with safe validation messages. Database errors map to a generic `500` without SQL or tenant details. The API's existing security-header layer sets `Cache-Control: no-store`. Responses contain identifiers, Client Business/Team names and timezones, staff assignee email, timestamps, and aggregate counts; they do not query or return Message bodies, Customer/Visitor identifiers, tokens, or credentials.

`generated_at` comes from database time rendered as UTC. The live handler computes `truncated` when the returned matching rows are fewer than the function's total matching count or either result list is shorter than its corresponding queue total. Queue totals and workload are not capped. Summary includes archived authorized businesses while live excludes inactive businesses/Teams.

OpenAPI paths/schemas were added to `backend/apps/api/src/lib.rs` and `backend/apps/api/src/operations/mod.rs`; `contracts/openapi/openapi.json` and `frontend/packages/api-client/src/generated/api.ts` were regenerated, and the client package exports the Step 06 response/period types.

## 5. Dashboard experience

- `/operations` is permission-gated in navigation and route context using `view_operations`; Support Agents who navigate directly see a restricted state and the page makes no reporting requests. The server remains authoritative if permissions are changed or stale.
- Live operations shows generating timestamp, Team queues, separate Unassigned Open and Delayed Open lists (with overlap explained and flagged), current Agent workload, bounded-subset warning when `truncated`, empty states, error/retry states, and permission-gated Inbox links. Conversation timestamps render in the Conversation's Client Business timezone; footer/context text identifies the timezone.
- Live refresh runs every 30 seconds only while the document is visible, plus manual refresh, window focus, `online`, visibility restoration, and `useRealtimeInvalidation` events. Requests are coalesced (`inFlight` plus one queued refresh) so overlapping events do not fan out; existing data remains visible during refresh and failures preserve prior data with a retryable alert.
- The summary form defaults to the viewer's local calendar last seven days (today minus six through today), validates non-empty/ordered/maximum 366-day ranges before sending, shows server validation messages, disables duplicate submit while refreshing, and keeps the last successful summary visible when a new period fails. Retry resends the last requested period. Request sequence IDs prevent stale responses from overwriting newer selections.
- Metric definition cards state FRT, Delayed, Agent Workload, timezone, and scope semantics, and explicitly note that custom report building, scheduled delivery, and CSV/PDF export are absent.
- Styles in `styles/operations.css` use existing design tokens, responsive tables with horizontal scroll containers, semantic headings/tables/lists/description lists, `aria-live` status updates, visible focus/disabled states, and narrow-width adaptations down to 390px. No screenshots or automated visual evidence are claimed unless recorded in `docs/development/testing.md`.

## 6. Verification and scope boundaries

- Backend integration/unit coverage is in `backend/apps/api/src/operations/handlers.rs` (date parsing/range unit tests) and `backend/apps/api/tests/step06.rs` (four serialized integration tests covering roles/scope/cross-Organization/RLS/direct-function denials, timezone bounds/DST, FRT channel success and exclusions, delayed/workload/reset rules, archived summaries, 500-row truncation, and SQL range defense).
- Dashboard coverage is in `frontend/apps/dashboard/src/operations.test.tsx` (live/queues/overlap/workload/summary, permission-restricted state without requests, period validation/failure preservation/retry, live error recovery/truncation/empty states). OpenAPI contract assertions include the Step 06 paths.
- Local checks and exact results are recorded in [`../development/testing.md`](../development/testing.md). Requirement coverage and residual gaps are in [`step-06-gap-matrix.md`](step-06-gap-matrix.md); security analysis is in [`../security/step-06-audit-and-threat-model.md`](../security/step-06-audit-and-threat-model.md).
- Out of scope and intentionally absent: Audit Log UI/API, Routing Exception replay, custom report builder, scheduled reports, CSV/PDF export, SLA targets/timers, presence/availability, full ADR-0011 scheduler, live Meta verification, legal approval, and production deployment readiness.
