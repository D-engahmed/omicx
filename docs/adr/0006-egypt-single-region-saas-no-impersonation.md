# Single-region Egyptian SaaS with no in-product platform administration

V1.0 is OMICX-operated multi-tenant SaaS with production data, replicas, logs, backups, media, and keys in one approved Egyptian region. There is no self-hosting, dedicated deployment, customer-selected region, cross-region replication, platform-admin console, or tenant impersonation; infrastructure or Customer-content access requires written BPO authorization through audited, least-privilege break-glass. This prioritizes Egyptian residency assurance and tenant trust over deployment flexibility and staff convenience during the pilot.

**Considered Options:** Self-hosted or dedicated deployments, multi-region disaster recovery, or a support console with impersonation. They expand operational, legal, and security scope before pilot evidence justifies them.

**Consequences**

- Region-wide disaster risk is explicitly accepted; only in-region RPO ≤5 minutes and RTO ≤4 hours are targeted.
- Staff cannot log in as a tenant member to diagnose or resolve issues; incident handling must rely on logs, metrics, and authorized break-glass procedures.
- Hosting vendor and region selection must satisfy the residency constraint before real production data is stored.

**Amended by ADR-0009:** the default remains single-region Egyptian SaaS. A separately authorized cross-border fallback is permitted only after the legal gate in ADR-0009; it is never automatic.
