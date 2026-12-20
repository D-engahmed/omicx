# Maintenance scheduler and retention workers

**Status:** Proposed — V1.0 architecture decision  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

## 1. Decision

All V1.0 time-based work is owned by the Rust Worker application through a dedicated Maintenance and Retention subsystem.

PostgreSQL is the authoritative scheduler, clock and record store.

No separate cron infrastructure, task-scheduling SaaS, Temporal, Celery, or Redis-based expiration system is required in V1.0.

The existing worker codebase includes:

- Maintenance Scheduler.
- Retention Worker.
- Expiry Worker.
- Outbox Cleanup Worker.
- Realtime Event Cleanup Worker.
- Object-Storage Deletion Worker.

These are independently configurable worker pools, not separate microservices.

## 2. Scheduling model

Use PostgreSQL-backed recurring maintenance tasks.

Maintain a `maintenance_tasks` table containing:

- `task_key`
- `next_run_at`
- `last_run_at`
- `locked_until`
- `locked_by`
- `attempt_count`
- `last_error`
- `enabled`

Workers claim due tasks through transactional database leases.

Use PostgreSQL row locking and `FOR UPDATE SKIP LOCKED` for concurrent batch processing.

Task leases must expire automatically after worker failure.

Task execution must be idempotent.

A worker restart or duplicate scheduler invocation must not duplicate destructive operations.

Use PostgreSQL UTC timestamps as the authoritative time source.

No maintenance decision may depend solely on a worker's local operating-system clock.

Maintenance jobs run in a lower-priority pool with bounded concurrency so they do not starve outbound message processing.

## 3. Expiration and retention rules

### Notifications

Hard-delete Notifications 90 calendar days after creation.

Read state does not extend retention. Unread Notifications are deleted on the same schedule.

### Channel Activation Test data

Hard-delete Test Identity, Test Conversation and associated Test Message content 30 calendar days after the Activation Attempt reaches a terminal state.

Activation Attempt metadata remains under normal Organization retention with data minimization.

### Routing Exceptions

Erase full payload content and direct personal identifiers after 30 days.

Retain the necessary non-identifying operational metadata and applicable mandatory statutory records.

### Realtime events

Hard-delete durable per-membership realtime event records after seven calendar days.

This does not remove the underlying Conversations, Messages, Notifications or Audit Log records.

### Expired tokens

Use server-side expiry checks for:

- Invitations: seven days.
- Email verification: 24 hours.
- Password reset: 30 minutes.
- WhatsApp activation challenges: 10 minutes.
- Anonymous Website Chat Visitor tokens: 30 days of inactivity.

Expired or consumed tokens must be rejected immediately at the relevant authentication or validation endpoint.

Physical token-record cleanup is asynchronous.

Token expiration does not automatically delete its associated User Account, Visitor, Conversation or Customer history.

### Sessions

Enforce session idle and absolute expiration at authentication middleware.

The idle and absolute values and the concurrent-session policy remain an open security decision tracked in the PRD. Proposed defaults are 30-minute idle and 12-hour absolute.

Expired session-record cleanup runs asynchronously without granting any period of additional access.

## 4. Outbox lifecycle

Outbox records must distinguish pending, leased/processing, completed and terminal states.

Only completed and safely archived infrastructure publication records enter ordinary outbox retention cleanup.

Use a proposed 30-day post-completion retention period for ordinary infrastructure outbox records.

Do not delete:

- Pending work.
- Active leases.
- Sending operations.
- Failed operations still requiring action.
- Unresolved outbound Delivery Unknown operations.

Logical Messages, Delivery Attempts and their audit history follow their own retention rules independently of outbox publication records.

A manual Skip, retry or reconciliation must be recorded before related work can enter eligible cleanup.

## 5. Object-storage deletion

Deletion of object-backed content uses a two-stage process.

1. Revoke object access and persist a deletion request.
2. Execute physical deletion through a durable worker outbox operation.

Only after successful object deletion may ordinary database metadata and references be physically removed.

Failed object deletion must remain retryable and visible to operational monitoring.

Backup expiration and deletion-tombstone handling are separate mandatory operations.

## 6. Backup expiration and tombstones

Retention deletion must remain effective across backup restoration.

- Record a deletion tombstone for every object and record removed by retention or an approved erasure.
- Expire backups on the documented schedule.
- On restore, replay deletion tombstones or re-apply retention before serving restored data.
- Verify in restore drills that deleted data does not reappear.

A restored environment must not become a source of data that should have been purged.

## 7. Organization closure and data-subject requests

Operator-triggered Organization closure and data-subject requests use the same maintenance framework.

- Organization closure: export the approved data set, purge within 30 calendar days except legally required records, and record the operation in the audit trail.
- Data-subject requests: locate the subject's records, apply the approved response, and purge or correct as required.
- Legal holds suspend deletion only for the specifically covered records.

These operations are operator-only, audited, and never exposed as routine tenant controls.

## 8. Batch execution

All large cleanup jobs must:

- Execute bounded batches, initially targeting 500–1,000 records per transaction.
- Use indexed expiry columns.
- Avoid long-running transactions.
- Record progress.
- Be resumable.
- Be idempotent.
- Use controlled retry and backoff.
- Avoid interfering with production message delivery and interactive database traffic.

## 9. Suggested execution frequencies

- Scheduler task discovery: every 30 seconds.
- Token and session cleanup: every five minutes.
- Retention cleanup: every 15 minutes.
- Outbox cleanup: every 15 minutes.
- Realtime event cleanup: every 15 minutes.
- Daily retention reconciliation and reporting.

These schedules do not alter the underlying expiration timestamps.

## 10. Audit and privacy controls

Every retention or deletion operation must record:

- Task identifier.
- Execution start and end.
- Data category.
- Records selected and processed.
- Success and failure counts.
- Storage-deletion outcomes.
- Legal holds or statutory exceptions.
- Correlation ID.
- Worker identity.

Do not place deleted message bodies, credentials, activation codes, or personal data in the maintenance execution logs.

Mandatory legal retention and legal holds override ordinary cleanup deadlines for only the specifically covered records.

## 11. Monitoring

Expose:

- Last successful maintenance execution.
- Next scheduled execution.
- Execution duration.
- Pending cleanup volume.
- Oldest overdue expiration.
- Failed deletion count.
- Expired-token backlog.
- Outbox backlog.
- Object-storage deletion backlog.
- Lease expiry and worker-crash recovery.

Alert when retention jobs exceed their allowed scheduling delay or repeatedly fail.

## Considered Options

- **pg_cron.** Rejected: provider-dependent and splits scheduling from the worker that owns the deletion logic.
- **External scheduler or task SaaS.** Rejected: another moving part and another data-processing relationship.
- **Redis TTL or Redis-based expiration.** Rejected: Redis is ephemeral and must not own durable retention.
- **Worker-hosted PostgreSQL scheduler.** Chosen: one codebase, one clock source, transactional leases, and no new infrastructure.

## Consequences

- The worker process must expose and monitor a maintenance subsystem in addition to message processing.
- Maintenance jobs add database load; bounded batches and a lower-priority pool are required.
- Deletion correctness depends on tombstones and restore drills, not only on the purge job.
- Legal holds and statutory retention require per-record checks, not blanket deletion.

## Related ADRs

- ADR-0004 — WhatsApp Delivery Unknown and per-Conversation FIFO outbound.
- ADR-0005 — Routing Exceptions are terminal diagnostics.
- ADR-0008 — V1.0 technology stack and application architecture.
- ADR-0010 — Realtime event stream and WebSocket recovery.
- ADR-0012 — User account email change.
