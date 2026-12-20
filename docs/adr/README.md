# Architecture Decision Records

This directory records the architecture and product decisions for OMICX V1.0. Files use a four-digit prefix and a short slug. Decisions are append-only; a later ADR may amend or supersede an earlier one, and the earlier record should say so.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-one-organization-membership-per-account.md) | One Organization Membership per User Account | Accepted |
| [0002](0002-direct-meta-cloud-api-manual-credentials.md) | Direct Meta Cloud API with manual credentials | Accepted |
| [0003](0003-conversations-are-terminal-once-resolved.md) | Conversations are channel-scoped and never reopen | Accepted |
| [0004](0004-whatsapp-delivery-unknown-and-serial-outbound.md) | WhatsApp Delivery Unknown and per-Conversation FIFO outbound | Accepted |
| [0005](0005-routing-exceptions-are-terminal.md) | Routing Exceptions are terminal diagnostics, not deferred messages | Accepted |
| [0006](0006-egypt-single-region-saas-no-impersonation.md) | Single-region Egyptian SaaS with no in-product platform administration | Accepted; amended by 0009 |
| [0007](0007-role-scoped-visibility-and-permissioned-timeline.md) | Role-scoped visibility with a permission-filtered Customer Timeline | Accepted |
| [0008](0008-v1-technology-stack-and-application-architecture.md) | V1.0 technology stack and application architecture | Proposed |
| [0009](0009-egyptian-infrastructure-fallback-and-provider-independence.md) | Egyptian infrastructure fallback and provider independence | Proposed |
| [0010](0010-realtime-event-stream-and-websocket-recovery.md) | Realtime event stream and WebSocket recovery | Proposed |
| [0011](0011-maintenance-scheduler-and-retention-workers.md) | Maintenance scheduler and retention workers | Proposed |
| [0012](0012-user-account-email-change.md) | User account email change | Proposed |
| [0013](0013-website-chat-visitor-persistence-and-first-party-storage.md) | Website Chat visitor persistence and first-party storage | Proposed |

## Conventions

- One decision per record.
- Include **Considered Options** and **Consequences** when the decision has meaningful alternatives.
- Link related ADRs at the bottom.
- If a later decision changes an earlier one, add an amendment note to the earlier record instead of silently rewriting history.
- Keep product rules in the PRD and domain language in the glossary; ADRs record why the architecture or policy is what it is.
