# Realtime event stream and WebSocket recovery

**Status:** Proposed — V1.0 architecture decision  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

## 1. Core principle

WebSocket and Redis Pub/Sub are best-effort realtime delivery mechanisms.

PostgreSQL is the authoritative source of realtime event history and operational data.

Every UI-relevant business event must be recoverable after:

- Network disconnection.
- Browser refresh.
- WebSocket server restart.
- Redis Pub/Sub interruption.
- Missed or duplicated WebSocket delivery.
- Temporary worker failure.

Realtime event loss must not cause permanent loss of business state or incorrect application state.

## 2. Durable per-membership event stream

V1.0 uses a persisted recipient-specific event stream.

Each active Organization Membership has an independently ordered stream.

A `member_realtime_events` record contains:

- `event_id`
- `organization_id`
- `recipient_membership_id`
- `sequence`
- `event_type`
- `entity_type`
- `entity_id`
- `entity_version`
- `created_at`
- Optional minimal routing metadata

Enforce:

- Unique `event_id` per logical event.
- Unique `(recipient_membership_id, sequence)`.
- Organization consistency.
- Server-side recipient eligibility.
- Stable event ordering.

Events must contain identifiers and synchronization metadata, not message bodies, credentials, attachment contents or unnecessary Customer information.

## 3. Transactional event creation

The authoritative business transaction must persist the relevant realtime event records atomically with the underlying business change.

Examples:

- New Conversation creation.
- Customer Message persistence.
- Agent assignment or handoff.
- Team transfer.
- Conversation status change.
- Notification creation.
- Channel Connection state change.
- Authorization or membership-scope change requiring client refresh.

Resolve recipients using the established server-side authorization model.

A per-membership sequence counter must be incremented transactionally and locked until commit. Concurrent operations for the same recipient must not commit event sequence numbers out of order.

When multiple recipient counters are locked in one transaction, acquire them in deterministic order to avoid deadlocks.

A failed business transaction must not produce a committed realtime event.

## 4. Event publication

After the business transaction commits:

1. Publish a Redis Pub/Sub wake-up signal identifying the affected recipient stream and latest available sequence.
2. The WebSocket gateway fetches durable events from PostgreSQL.
3. The gateway delivers those events over authenticated WebSocket connections.
4. Duplicate publication is permitted and must be handled idempotently.

Redis Pub/Sub does not store authoritative event payloads.

A Redis publish failure must not roll back a committed Conversation, Message, assignment, notification or audit operation.

A publisher/recovery worker must be able to publish outstanding wake-up signals again. Persist a `notified_at` marker and scan for unpublished events.

## 5. Cursor model

Each client maintains its latest successfully processed sequence for its authenticated Organization Membership.

The cursor:

- Is specific to one membership stream.
- Is scoped to the authenticated membership.
- Is stored locally in browser IndexedDB.
- Is treated as an untrusted synchronization hint.
- Is not an authorization credential.
- Must be validated against the server's current stream head and retention range.

The cursor must represent the highest contiguous sequence successfully processed.

The client must never advance its cursor past an unprocessed event.

Multiple browser sessions may maintain independent cursors; see §14 for multi-tab coordination.

## 6. Connection and reconnection protocol

On initial connection or reconnection:

1. Authenticate the user using the existing server-managed session.
2. Validate current membership and authorization state.
3. Establish the WebSocket subscription.
4. Request synchronization from the last acknowledged cursor.
5. Retrieve durable events after that cursor.
6. Send events in sequence, using bounded batches.
7. Client applies events idempotently.
8. Client acknowledges the highest contiguous processed sequence.
9. Continue live delivery.

The gateway subscribes before replay begins. Realtime events received during replay must be buffered or deduplicated by sequence to prevent a synchronization gap.

A synchronization request must support pagination and a `has_more` indicator.

The server must enforce response-size and page-size limits.

## 7. Client processing behavior

For each received event:

- Ignore an already processed event.
- Apply events only in the correct sequence.
- Detect missing sequence numbers.
- Trigger synchronization when a gap is identified.
- Fetch canonical entity data through authorized REST endpoints.
- Use entity versions to prevent stale updates.
- Do not trust WebSocket payloads as independent authorization grants.

A Message-created event normally triggers retrieval of the actual Message through the Conversation message API.

An assignment, status or Team-queue event invalidates the relevant server-state query and triggers authorized refresh.

The event stream is a synchronization mechanism, not a replacement for authoritative REST resources.

## 8. Periodic synchronization

A live WebSocket connection is insufficient proof that no events have been missed.

Every connected client must periodically compare its acknowledged cursor with the server's durable stream high-watermark.

Default target interval: 30 seconds.

Trigger an additional synchronization when:

- The connection is restored.
- The browser returns to the foreground.
- Browser network connectivity is restored.
- A sequence gap is detected.
- The server sends a synchronization-required signal.

Redis Pub/Sub delivery gaps are recovered through the same process.

## 9. Event retention and expired cursors

Retain durable realtime event records for seven calendar days.

This period applies only to the realtime synchronization stream.

It does not replace:

- Notification Inbox retention of 90 days.
- Conversation and Message retention policies.
- Audit Log retention.
- Routing Exception retention.

When a client requests a cursor older than the retained event range, return `resync_required`.

Do not silently skip expired events and advance the old cursor.

The client must:

1. Clear potentially stale local application state.
2. Retrieve a complete authorized snapshot from the appropriate REST APIs.
3. Receive a snapshot-consistent new event cursor.
4. Resume normal replay after that cursor.

The snapshot and cursor must be consistent so that events committed during resynchronization cannot be lost. Capture the high-watermark before the snapshot, or use a repeatable-read transaction, and replay from that watermark.

## 10. Authorization during synchronization

Every synchronization request must use the current membership status, role, Team Memberships and Client Business assignments.

Revalidate permissions before delivering protected event data and before retrieving referenced resources.

If access is revoked:

- Terminate or restrict affected WebSocket subscriptions.
- Revoke sessions where required.
- Remove unauthorized cached entity data from the client.
- Do not replay prior events to restore access.

Existing Organization, Client and Team authorization rules remain authoritative.

## 11. Notification and Audit Log separation

The realtime event stream is separate from the persisted Notification Inbox and tenant Audit Log.

A Notification-created event points to a persisted Notification record.

The Notification Inbox remains authoritative for read state and unread counts.

The Audit Log remains authoritative for business audit history.

Neither Redis nor WebSocket delivery acknowledgements replace these records.

## 12. Event scope

The stream contains only durable UI-relevant events.

Included:

- Conversation creation.
- Customer Message creation.
- Assignment and handoff.
- Team transfer.
- Conversation status changes.
- Notification creation and relevant read-state updates.
- Channel Connection health and lifecycle changes, where authorized.
- Membership/authorization changes that require client synchronization.

Excluded:

- Typing indicators.
- Agent presence.
- Transient cursor movement.
- Ephemeral UI animations.
- Repeated heartbeat events.
- Unpersisted composition state.

## 13. Subscription scope and fan-out bounds

A per-membership stream must not mean every event is delivered to every member with broad access.

Event creation uses the established notification and authorization rules. Create event rows only for members who are entitled to the event; do not create rows for members who cannot access the entity.

A Team-queue event fans out only to eligible Team members and the Client Business's Supervisors, per the Notification rules.

On connect, the client declares its active view scopes, such as:

- `client_business_ids`
- `team_ids`
- `conversation_ids`

The client uses these scopes to decide which received events trigger an authorized REST refresh. Events outside the current view still advance the cursor and are ignored; they are not removed from the sequence, because removing them would create gaps.

The gateway must not filter sequence numbers per connection. It may refuse to deliver a stream the connection is no longer authorized to receive, but that is a revocation, not a silent gap.

Owners and Administrators receive events for the notification rules that apply to them, plus events for the scopes they are actively viewing. They do not receive every Conversation event across every Client Business.

## 14. Multi-tab coordination

Multiple tabs for the same membership must not advance a shared cursor past events another tab has not processed.

Preferred design:

- Use the Web Locks API to elect one leader tab per membership.
- The leader owns the WebSocket connection, cursor, and IndexedDB persistence.
- The leader broadcasts events and cursor acknowledgements to follower tabs over `BroadcastChannel`.
- If the leader closes, another tab acquires the lock and resumes from the persisted cursor.
- Followers apply events idempotently and request a resync if they detect a gap.

Fallback when Web Locks is unavailable:

- Each tab opens its own WebSocket and keeps its cursor in `sessionStorage`.
- IndexedDB stores only a conservative high-watermark that no active tab has moved past.
- A cold start resumes from that high-watermark; if it is stale beyond the retention window, the client requests a full resync.

## 15. Visitor delivery and recovery

The Website Chat widget uses the same recovery principle without a per-membership event table.

- The widget authenticates with its Visitor Token and subscribes to one Conversation.
- Live WebSocket events carry `conversation_id` and `message_id`, not authoritative message bodies.
- The widget fetches messages through the authorized widget message API using an `after` message cursor.
- On reconnect, refresh, or missed event, the widget calls the same API with its last known `message_id` and continues from the returned page.
- If the Conversation was resolved and a new inbound message created a new Conversation, the event carries the new `conversation_id`; the widget switches to it.
- If the Visitor Token is expired or unavailable, the widget creates a new Visitor; old Conversations remain intact but are not accessible without the old token.
- The widget must not rely on Redis Pub/Sub history; PostgreSQL message persistence is the recovery source.

Visitor delivery is text-only and does not require a durable per-Visitor event stream in V1.0.

## 16. Failure and recovery requirements

Validate through automated tests that:

- A WebSocket disconnect does not lose persisted events.
- A Redis Pub/Sub gap is recovered by cursor synchronization.
- Repeated events do not duplicate UI effects.
- Out-of-order events do not regress visible state.
- A browser refresh resumes from its last valid cursor.
- An expired cursor triggers complete authorized resynchronization.
- A membership suspension revokes active realtime access.
- Team and assignment changes immediately update effective visibility.
- Multi-session synchronization works independently.
- Multi-tab leader failover resumes without losing events.
- A scope change does not leak events outside the new scope.
- A Visitor reconnect fetches missed messages without duplicates.
- Realtime recovery does not duplicate Notifications or Messages.

## 17. Schema sketch

```
member_event_counters (
  membership_id uuid primary key,
  organization_id uuid not null,
  last_sequence bigint not null default 0
)

member_realtime_events (
  event_id uuid primary key,
  organization_id uuid not null,
  recipient_membership_id uuid not null,
  sequence bigint not null,
  event_type text not null,
  entity_type text not null,
  entity_id uuid not null,
  entity_version bigint,
  payload jsonb not null default '{}',
  created_at timestamptz not null default now(),
  notified_at timestamptz,
  unique (recipient_membership_id, sequence)
)
```

Required indexes:

- `(recipient_membership_id, sequence)` for replay.
- `(notified_at)` partial index where `notified_at is null` for wake-up recovery.
- `(created_at)` for retention cleanup.

Apply organization-scoped RLS. Partition by day if volume warrants. The payload contains identifiers and synchronization metadata only.

## Considered Options

- **Redis Streams or another durable queue as the event source.** Rejected: PostgreSQL must remain authoritative, and Redis loss must not lose events.
- **Polling only.** Rejected: it weakens the realtime experience and makes the latency target harder to meet.
- **Per-Conversation streams.** More granular, but more complex to authorize and replay; the membership stream matches the authentication boundary.
- **Per-User event log.** Similar to per-membership, but membership is the authorization boundary in V1.0.
- **Per-membership stream with cursor replay.** Chosen.

## Consequences

- Every UI-relevant business event adds one row per recipient membership; fan-out must stay bounded by the notification rules and subscription scopes.
- Realtime events are retained for seven days and then deleted; clients offline longer than that perform a full resync.
- Clients need cursor persistence, gap detection, and multi-tab coordination.
- Redis remains a wake-up mechanism; a Redis outage degrades latency but not correctness.

## Related ADRs

- ADR-0004 — WhatsApp Delivery Unknown and per-Conversation FIFO outbound.
- ADR-0007 — Role-scoped visibility with a permission-filtered Customer Timeline.
- ADR-0008 — V1.0 technology stack and application architecture.
- ADR-0011 — Maintenance scheduler and retention workers.
