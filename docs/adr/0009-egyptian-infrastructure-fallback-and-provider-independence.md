# Egyptian infrastructure fallback and provider independence

**Status:** Proposed — authoritative fallback policy for ADR-0008  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

**Amends ADR-0006:** the default remains single-region Egyptian SaaS. A separately authorized cross-border fallback is permitted only after the legal gate in §7; it is never automatic.

## 1. Decision

OMICX V1.0 will not require every infrastructure component to be offered as a managed service by one Egyptian cloud provider.

The platform must support a hybrid model in which available managed services are combined with self-managed equivalents hosted in the approved Egyptian production geography.

Managed services are preferred where they satisfy availability, residency, security, backup and contractual requirements.

Missing managed services may be replaced by self-managed deployments.

This does not permit production data to move to an unapproved foreign location.

## 2. Service selection hierarchy

### PostgreSQL

1. Managed PostgreSQL 17 in the approved Egyptian region.
2. Self-managed PostgreSQL 17 on Egyptian-hosted infrastructure with tested high availability and point-in-time recovery.

### Redis

1. Managed Redis-compatible service in the approved region.
2. Self-managed Redis or compatible Valkey deployment.

Redis remains an ephemeral infrastructure component. PostgreSQL remains authoritative for durable operational data.

### Object storage

1. Regional S3-compatible managed object storage.
2. Self-managed MinIO or equivalent on approved Egyptian infrastructure.

The application must use an S3-compatible storage abstraction.

### Key management

1. Verified regional KMS.
2. HSM-backed key-management service in Egypt.
3. Separately operated, access-controlled Vault/OpenBao deployment with envelope encryption and documented key custody and recovery.

Master keys must never be stored in application source code, ordinary application environment files or unprotected database records.

If Vault/OpenBao is selected, define unsealing, disaster recovery, key custody, and break-glass procedures before production use.

## 3. Compute and deployment

If managed containers are unavailable, deploy the existing Rust API and Worker OCI images on Egyptian-hosted Linux virtual machines.

Docker remains the deployment artifact format.

Kubernetes remains out of scope for V1.0.

The deployment must support independent API and Worker processes, controlled network access, private database connections, regional logging and infrastructure monitoring.

## 4. PostgreSQL resilience

A self-managed database must provide:

- Primary and standby topology.
- Physically separated failure domains where available.
- Streaming replication.
- Continuous WAL archiving.
- Point-in-time recovery.
- Tested failover and restoration.
- Independent backup credentials and security boundaries.

The deployment must demonstrate RPO ≤5 minutes and RTO ≤4 hours through actual recovery tests.

A single database VM with periodic backups does not meet the V1.0 production acceptance requirements.

Reference implementation candidates, selected during provider design:

- HA orchestration: Patroni or repmgr, with a quorum/witness arrangement and split-brain protection.
- Backup and PITR: pgBackRest or WAL-G, with verification and retention.
- Connection pooling: PgBouncer in transaction mode, compatible with transaction-local `SET LOCAL` tenant context.
- Monitoring: `postgres_exporter`, replication-lag alerts, backup verification, and scheduled failover drills.

The chosen tooling and runbooks must be recorded before production approval.

## 5. Object and credential security

All production objects and backup copies must remain in the approved Egyptian region.

Attachments remain private and accessible only through server-authorized short-lived signed downloads.

Credentials and keys use envelope encryption.

Key-management access must be independent from ordinary API and Worker permissions.

Self-managed services must provide equivalent or stronger access control, encryption, observability and recovery evidence than the managed-service alternatives.

## 6. Provider procurement

Before selecting a provider, verify:

- Physical data location.
- Available regions and availability zones.
- PostgreSQL engine/version and HA options.
- Redis compatibility and supported deployment topology.
- S3 API compatibility and durability.
- KMS or HSM availability.
- Backup and restore architecture.
- Operational support access locations.
- Contractual data-processing commitments.
- Recovery objectives and pricing.
- Network latency, bandwidth, and DDoS protection.
- TLS certificate and DNS management.
- Patching and vulnerability-management responsibilities.
- Incident notification and audit rights.
- Data-deletion certification and subprocessor list.
- Service levels, capacity limits, and egress costs.

A provider must not be accepted based solely on a regional marketing claim.

## 7. Cross-border alternative

If no Egyptian-hosted arrangement can meet the mandatory production requirements, a foreign cloud region may be evaluated only after:

- The destination and subprocessors are identified.
- The required PDPC cross-border licence or permit is obtained.
- Applicable legal bases, consent and safeguards are verified.
- Data-processing contracts are approved.
- The transfer is disclosed and authorized.

The approved path must be disclosed to affected tenants before onboarding and reflected in the DPA and privacy notice.

No overseas replication or backup is permitted merely as a technical workaround.

## 8. Launch gate

A deployment is not approved for production unless it demonstrates:

- The approved tenant capacity envelope.
- RPO ≤5 minutes.
- RTO ≤4 hours.
- Region-local production data and backups.
- Successful database and object-storage recovery.
- Secure key custody and recovery.
- Tested tenant isolation and staff-access controls.

Where these requirements cannot be met, restrict the environment to synthetic data and development/pilot preparation. Do not represent an unproven deployment as meeting V1.0 production requirements.

## Considered Options

- **Managed-only infrastructure, blocking launch until every service exists in Egypt.** Rejected: it makes the launch dependent on a provider market that may not offer the full set.
- **Foreign region as the default.** Rejected: it conflicts with the Egyptian residency posture and ADR-0006.
- **Self-managed fallback on Egyptian IaaS.** Chosen: it preserves residency and lets the product launch with a smaller managed-service footprint, at the cost of operational burden.
- **Kubernetes to simplify self-managed HA.** Rejected for V1.0 scope; the same outcome is achievable with VMs, Docker, and explicit HA tooling.

## Consequences

- The team must be able to operate PostgreSQL HA, backup/PITR, Redis, object storage, and key management if managed services are unavailable.
- Provider selection becomes a gated engineering task, not a procurement afterthought.
- Recovery tests and runbooks are mandatory, not optional documentation.
- A cross-border fallback remains legally possible but requires explicit approval and tenant disclosure.

## Related ADRs

- ADR-0006 — Single-region Egyptian SaaS with no in-product platform administration (amended).
- ADR-0008 — V1.0 technology stack and application architecture.
