# V1.0 technology stack and application architecture

**Status:** Proposed — architecture decision  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

## 1. Architectural decision

OMICX V1.0 will use:

- Rust for the backend and asynchronous workers.
- React and TypeScript for the dashboard and embedded Website Chat.
- Axum and Tokio for the Rust HTTP/WebSocket application.
- PostgreSQL 17 as the authoritative data store.
- SQLx for PostgreSQL access and migrations.
- Redis 8.2, or a compatible managed release, for ephemeral caching and realtime wake-up fan-out.
- S3-compatible object storage for private media and attachments.
- Docker/OCI containers for deployment.
- PostgreSQL transactional outbox for durable asynchronous processing.
- PostgreSQL-backed per-membership realtime event streams for durable WebSocket recovery (ADR-0010).
- A worker-hosted maintenance scheduler for time-based retention and expiry work (ADR-0011).

The architecture is a multi-tenant modular monolith with independently deployable API and worker processes.

## 2. Backend stack

| Component | Decision |
|---|---|
| Language | Rust stable 1.100.1 baseline |
| Edition | Rust 2024 |
| HTTP framework | Axum 0.8.x |
| Async runtime | Tokio |
| HTTP middleware | Tower and tower-http |
| Database access | SQLx 0.9.x |
| Serialization | Serde |
| HTTP client | Reqwest |
| Logging | tracing |
| Telemetry | OpenTelemetry |
| API documentation | OpenAPI generated from Rust contracts |

Do not introduce a second backend language or a microservice framework for V1.0.

### Backend organization

Use domain-oriented modules:

- identity
- organizations
- memberships
- invitations
- client_businesses
- teams
- channels
- customers
- visitors
- conversations
- messages
- delivery
- notifications
- reporting
- audit
- privacy

Keep domain logic independent of HTTP handlers and provider-specific implementations.

Use application services for business operations and adapters for external infrastructure.

## 3. Frontend stack

| Component | Decision |
|---|---|
| Framework | React 19.3 |
| Language | TypeScript 7.1.x |
| Build | Vite 8.4.x |
| Server state | TanStack Query 5.x |
| Routing | React Router |
| Styling | Tailwind CSS 4.x |
| Accessible primitives | Radix UI |
| Localization | i18next / react-i18next |

Enable strict TypeScript checking.

The staff dashboard is an English-only responsive desktop-oriented SPA.

The Website Chat widget is a separately built React application delivered through an isolated cross-origin iframe.

The widget must support English and Arabic, RTL/LTR layouts, strict parent-origin validation, and first-party host-origin Visitor storage through the loader bridge (ADR-0013).

Do not use Rust/WASM for the primary UI in V1.0.

## 4. Application protocol

Use REST/JSON for standard operations and commands.

Use WebSocket for:

- Staff inbox updates.
- Persisted staff notifications.
- Website Chat message delivery.
- Relevant real-time conversation updates.

Durable realtime recovery uses per-membership event streams with cursor-based replay; Redis Pub/Sub is a wake-up signal only (ADR-0010). Website Chat Visitors recover missed messages by message cursor after reconnect (ADR-0010).

Expose versioned API routes.

Generate and version the OpenAPI specification. Generate the TypeScript API client from this contract.

No GraphQL or gRPC requirement exists in V1.0.

## 5. Persistence architecture

PostgreSQL 17 is the authoritative platform database.

Use:

- One shared cluster.
- Shared tenant-aware schema.
- Organization-scoped records.
- Client Business-scoped operational records.
- Explicit foreign-key and uniqueness constraints.
- Transactional business operations.
- SQL-first query definitions.
- Reviewed SQL migrations.

Use PostgreSQL Row-Level Security as defense in depth.

Tenant context must be established transaction-locally and cleared automatically at transaction completion. The normal application database role must not bypass RLS.

Do not introduce an ORM that hides critical transaction boundaries or business constraints.

### Tenant isolation

Every tenant-scoped query must enforce the authenticated Organization scope.

Client-scoped operations additionally enforce the relevant Client Business scope.

The database schema and authorization layer must prevent:

- Cross-Organization data retrieval.
- Cross-Client Customer history access.
- Unauthorized Conversation Timeline access.
- Cross-Client Conversation transfers.
- Unauthorized Attachment access.

Additional persistence guardrails:

- Operational tables use composite tenant foreign keys, such as `(organization_id, client_business_id)`, to prevent cross-tenant references.
- Pre-authentication lookups — session token, invitation token, Visitor token, WhatsApp `phone_number_id` resolution, handoff token, and activation code — use narrow `SECURITY DEFINER` functions or a separate auth/lookup role with pinned `search_path` and limited grants. They must not bypass RLS broadly.
- Workers claim outbox jobs across tenants, then establish tenant context per job. The worker role does not hold `BYPASSRLS`.
- Migrations run under a separate migration role; runtime uses a least-privilege application role with `NOBYPASSRLS`.

## 6. Durable asynchronous processing

PostgreSQL is the authoritative job and outbox store.

Implement transactional outbox records for:

- Outbound messages.
- Notifications.
- Delivery-state processing.
- Routing and domain events.
- Retention/deletion operations where applicable.

Workers claim jobs transactionally, using row-level locking and explicit leases.

The worker runtime must support:

- Idempotent execution.
- Retry policies.
- Dead-letter or terminal-failure states.
- Delivery-attempt history.
- Correlation IDs.
- Queue reconciliation.

Additional worker requirements:

- Outbound FIFO is enforced per Conversation. Workers claim a Conversation's queue head, not independent messages, so a single Conversation is never processed in parallel.
- Workers renew leases with heartbeats; an expired-lease reaper returns abandoned work to the queue.
- Time-based maintenance and retention work uses the PostgreSQL-backed scheduler in ADR-0011.
- Command handlers use client idempotency keys and unique constraints so retries do not duplicate sends or state transitions.

Redis must never become the authoritative store for durable Customer messages, outbound attempts, notification inbox entries, or Audit Log events.

## 7. Redis

Use Redis 8.2, or a compatible supported managed release, for ephemeral infrastructure only.

Permitted uses:

- Short-lived cache.
- Rate limiting.
- Cross-instance WebSocket wake-up fan-out.
- Ephemeral distributed coordination.

Redis data loss must not cause loss of durable operational records.

PostgreSQL remains the authoritative recovery source.

Failure behavior must be explicit:

- Authentication and sensitive-action rate limiting fail closed when Redis is unavailable.
- Realtime fan-out degrades to cursor reconciliation and REST resynchronization; it does not lose durable events.
- Redis high availability is selected during provider design; a brief outage must not lose durable state.
- Avoid Redis modules. Use RESP Pub/Sub and simple strings so a compatible managed service or Valkey deployment can substitute.

## 8. Object storage

Use private S3-compatible object storage.

All production objects and backups must reside in the approved region.

Requirements:

- Private buckets.
- Encryption at rest and in transit.
- Server-authorized access.
- Short-lived signed downloads.
- Content-type and signature validation.
- Malware scanning and quarantine.
- Deletion and retention integration.
- No public attachment URLs.

The database contains object metadata and references, not the file contents themselves.

Attachment access requires an authorization check before a signed URL is issued. Signed URLs are short-lived and must not be reused across users.

## 9. Authentication and security

Use the approved V1.0 authentication model:

- Email and password.
- Argon2id password hashing.
- Opaque server-managed sessions.
- Secure, HttpOnly and SameSite cookies.
- CSRF protection.
- Server-side session revocation.
- Idle and absolute expiration.
- Rate limiting.
- Encrypted integration credentials.

Do not introduce JWT-based stateless authorization as the primary staff-session model.

Authorization must be checked server-side on every sensitive operation.

Additional authentication requirements:

- Session tokens are stored hashed in PostgreSQL; cookies use the `__Host-` prefix.
- Self-service email change requires reauthentication, verification of the new address, and full session revocation (ADR-0012).
- WebSocket connections are authorized at subscribe time and revalidated on access changes; revocation closes affected sockets.
- Session idle/absolute lifetimes and concurrent-session policy remain an open security decision tracked in the PRD. Proposed defaults are 30-minute idle and 12-hour absolute.

## 10. Channel adapters

Implement two V1.0 adapters:

### A. Website Chat

Native OMICX Website Chat with:

- Embedded isolated iframe.
- Client-origin validation.
- Anonymous Visitor identity with first-party host-origin storage (ADR-0013).
- WebSocket-driven real-time delivery.
- English and Arabic interface.
- Text-only Visitor messaging; no Visitor attachments.

### B. WhatsApp

Direct Meta WhatsApp Cloud API with:

- Per-Client WABA and Phone Number ID configuration.
- Encrypted System User Access Tokens.
- Central webhook ingestion.
- Provider event idempotency.
- Customer Service Window enforcement.
- Media retrieval and validation.
- Delivery-status correlation.
- Existing FIFO, retry and Delivery Unknown rules.
- Meta Graph API version pinning and explicit 429/throughput handling.
- Monotonic status application; a later `delivered` event does not regress a previously observed `read` state.

No BSP, Embedded Signup or additional messaging channel is required in V1.0.

Channel-specific logic must remain inside the relevant adapters.

## 11. Deployment architecture

Build OCI-compatible Docker images.

Deploy:

- API process.
- Worker process.
- PostgreSQL.
- Redis.
- Private object storage.
- Reverse proxy or regional load balancer.
- In-region observability services.

API and Worker processes are separate runtime roles from the same backend codebase.

Use multiple API instances where the selected provider supports the required regional availability architecture.

Do not introduce Kubernetes or a service mesh for V1.0.

Docker Compose is used for local development and integration environments, not as the sole production high-availability mechanism.

Additional deployment requirements:

- If managed PostgreSQL, Redis, S3-compatible storage, or KMS are unavailable in the approved Egyptian region, the fallback in ADR-0009 applies.
- Migrations run as a separate job with a migration role; runtime uses a least-privilege application role.
- Rolling deploys use expand/contract migrations and backward-compatible API/WebSocket behavior.
- Graceful shutdown drains WebSocket connections with a reconnectable close code, stops claiming new work, and releases or renews outbox leases.
- Infrastructure is defined as code so the RTO can be exercised, not just documented.

## 12. Observability

Use:

- Rust tracing.
- OpenTelemetry instrumentation.
- Prometheus metrics.
- Grafana dashboards.
- Structured JSON logging.

Monitor:

- API availability and latency.
- Webhook ingestion.
- Inbound persistence-to-inbox latency.
- Outbound queue latency.
- Provider delivery states.
- Database health.
- WebSocket connections.
- Worker backlog and failures.
- Backup and restore success.
- Maintenance and retention job health.
- Tenant-level workload.

Do not send production personal data, message contents or credentials to unapproved external observability platforms.

## 13. Testing and automation

Use:

- cargo test and cargo nextest.
- Testcontainers for PostgreSQL/Redis integration testing.
- wiremock-rs for provider simulation.
- Vitest and React Testing Library for frontend unit testing.
- Playwright for browser end-to-end testing.
- axe-core for accessibility automation.
- k6 for load testing.
- GitHub Actions for CI/CD.

Security, integration, concurrency, tenant-isolation and recovery tests are mandatory release requirements.

Additional release checks:

- OpenAPI/TypeScript client drift check.
- SQLx offline metadata so CI compiles without a live database.
- Realtime reconnect, missed-event, cursor-expiry, and revocation tests.
- RLS tests for pre-authentication lookup functions.
- Backup restore, Redis outage, worker crash mid-send, duplicate webhook, and out-of-order status tests.
- Load tests at both the platform envelope and the per-Organization envelope.

## 14. Explicit exclusions

The following are deferred or excluded:

- Microservices.
- Kubernetes.
- Kafka.
- RabbitMQ.
- GraphQL.
- Elasticsearch.
- External analytics warehouse.
- Redis as a durable message queue.
- Rust/WASM frontend.
- Native mobile applications.
- Paymob billing integration.
- n8n automation integration.
- Third-party browser push notifications.
- Additional communication-channel adapters.
- External CDNs or third-party font/script hosts in production frontend paths.

## 15. Deployment and compliance gate

The cloud provider is not selected by this ADR.

Production launch requires verification that the selected provider can support the required services in the approved Egyptian region.

Verify:

- Compute and networking.
- PostgreSQL 17.
- Redis.
- S3-compatible object storage.
- Backup and recovery.
- Encryption key management.
- Logging and monitoring.
- Required availability architecture.
- Provider and subprocessor access locations.
- Cross-border data-flow and legal approvals.

No production tenant data may be moved into an unapproved cross-border processing path.

A separately authorized cross-border fallback is governed by ADR-0009; it is never automatic.

Subprocessor review includes Meta/WhatsApp, the transactional email provider, observability and error tracking, and any object-storage or key-management provider.

## 16. Acceptance conditions

The stack is accepted for V1.0 only when it can demonstrate:

1. The approved five-Organization / 250-Agent platform envelope, plus the per-Organization envelope of 50 concurrent Support Agents, 15 Client Businesses, 1,000 non-resolved Conversations, 10,000 messages/day, and 20 messages/second bursts.
2. The approved 99.5% availability measurement framework, with a defined SLI and planned-maintenance treatment.
3. The inbound and outbound latency targets.
4. In-region RPO ≤5 minutes and RTO ≤4 hours, with a tested restore.
5. Cross-Organization and cross-Client authorization isolation, including realtime subscriptions and pre-authentication lookup functions.
6. Durable message processing under process crashes and webhook duplication.
7. Correct WebSocket recovery and persisted notification behavior, including cursor expiry, resynchronization, and access revocation.
8. Correct WhatsApp delivery-state and FIFO handling.
9. Secure private media storage and deletion.
10. All previously approved V1.0 security, privacy and operational lifecycle requirements.

## Considered Options

- **Leptos/Rust/WASM for the primary UI.** Rejected: the team and ecosystem are React/TypeScript, and the widget needs mature browser, i18n, and accessibility tooling.
- **Microservices.** Rejected for V1.0 scale and operational simplicity.
- **Kafka or RabbitMQ.** Rejected: the PostgreSQL outbox is sufficient at the approved envelope.
- **Redis as a durable queue.** Rejected: Redis loss must not lose durable records.
- **GraphQL or gRPC.** Rejected: REST/JSON plus OpenAPI covers the clients.
- **Kubernetes or a service mesh.** Rejected for V1.0 operational scope.
- **Managed-only infrastructure.** Rejected as a hard requirement because the Egyptian provider market may not offer every managed service; ADR-0009 defines the fallback.

## Consequences

- Two languages (Rust and TypeScript) and two build toolchains.
- SQL-first data access requires reviewed SQL and offline metadata for CI.
- The outbox and realtime event stream add write amplification and require retention jobs.
- The Egyptian provider gate may require self-managed HA components, increasing operational burden.
- Realtime authorization and cursor recovery add client and server complexity, but are required for the zero-leak and recovery bars.

## Related ADRs

- ADR-0009 — Egyptian infrastructure fallback and provider independence.
- ADR-0010 — Realtime event stream and WebSocket recovery.
- ADR-0011 — Maintenance scheduler and retention workers.
- ADR-0012 — User account email change.
- ADR-0013 — Website Chat visitor persistence and first-party storage.
