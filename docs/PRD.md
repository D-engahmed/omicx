---
title: "OMICX V1 Product Requirements Document"
doc_path: "omicx/PRD.md"
owner: "Product"
status: draft
version: 0.3.0
phase: "Shaping"
last_updated: 2026-12-20
---

# OMICX — V1 Product Requirements Document

**Summary:** OMICX V1.0 is an OMICX-operated, multi-tenant SaaS platform for small-to-mid-sized BPOs in Egypt. It combines a native Website Chat widget and client-owned WhatsApp Business Platform messaging into one client-isolated workspace with team queues, manual assignment and transfers, supervisor visibility, operational reporting, audit logging, and explicit delivery-reliability controls. AI, workflow automation, billing, and a client-facing portal are outside V1.0.

## 1. Problem and target market

**Primary ideal customer profile**

- Egyptian BPO organizations with 10–30 frontline Support Agents serving 3–8 active Client Businesses.
- Supported V1.0 operating bounds per Organization: 5–50 Support Agents, 2–15 Client Businesses, 1–8 Supervisors, 1–5 Administrators.
- Inbound, human-operated digital customer support: inquiries, orders and delivery, returns, refunds, account help, and general support.
- Buyers: BPO owners, operations managers, and support directors. Daily users: Owners, Administrators, Supervisors, and Support Agents.

**Problem**

Target BPOs typically operate across WhatsApp Business tooling, Meta Business Suite, website chat plugins such as tawk.to or Chatwoot, provider inboxes, spreadsheets, and native reports. Agents switch tools, ownership is coordinated manually, unassigned or delayed work goes unnoticed, supervisors lack one view of queues and workload, and reporting is consolidated by hand. Shared access across Client Businesses creates avoidable exposure risk.

**Wedge:** one client-isolated workspace with visible queues, ownership, and workload across Client Businesses, starting with Website Chat and WhatsApp.

**Evidence gap:** the ICP, buying triggers, and workflows above are initial hypotheses. No verified customer-discovery evidence exists yet. Document 3–5 interviews with Egyptian BPO operators before build freeze and validate agent counts, Client Business counts, current tools, assignment practice, reporting needs, and baseline response/backlog performance.

## 2. Why this matters now

Automation and AI can reduce support cost, but they amplify weak operations: misrouted conversations, duplicate messages, and cross-client leaks become faster and harder to trace. The operational foundation—organization and Client Business isolation, reliable messaging, and clear ownership—must be trustworthy first. AI and workflow automation are future layers, not V1.0 dependencies.

## 3. Roles and access model

Each person has one Organization Membership with exactly one role: **Owner**, **Administrator**, **Supervisor**, or **Support Agent**. Custom roles and simultaneous Organization roles are not supported.

| Role | Authority |
|---|---|
| Owner | Organization-wide management, including Client Businesses, Teams, Channel Connections, members, and Owner promotion or demotion. Only an Owner manages Administrators and other Owners. Owner status is granted by promoting an existing active member, never by direct invitation. Multiple Owners are allowed; the last active Owner cannot be demoted, suspended, or removed. May optionally join Teams as a conversation handler. |
| Administrator | Organization-wide operational management: Client Businesses, Teams, Channel Connections, and invitations/management for Supervisors and Support Agents. Cannot invite, modify, or remove Administrators or Owners. May optionally join Teams as a conversation handler. |
| Supervisor | Access limited to explicitly assigned Client Businesses and every Team within them. Can monitor queues, workload, and reporting; assign, hand off, transfer, return to queue, set Pending, and resolve Conversations. Cannot send Customer-facing messages, claim Conversations, or join Teams. |
| Support Agent | Handles Customer and Visitor conversations only through active Team Memberships. May belong to multiple Teams and Client Businesses. Sees Team unassigned queues, own assignments, and own resolved history—not teammates' conversations. |

- **One membership slot:** a User Account may hold at most one occupying Organization Membership (`active` or `suspended`) across OMICX. `removed` releases the slot. Invitations to occupied emails are rejected; there is no multi-Organization switching and no self-leave. Removal by an authorized Owner/Administrator frees the account.
- **Membership states:** `active`, `suspended`, and `removed`. Suspension revokes sessions and blocks login and new assignments; once active Conversations are reconciled, Team and Client Business scopes are preserved in suspended state and restored on reactivation. Removal is terminal for that membership, frees the slot, and preserves historical attribution.
- **Owners/Administrators as handlers:** they can exercise conversation-management actions across all Client Businesses without Team Membership. Claiming or sending Customer-facing messages requires active Team Membership in that Team.
- **Access-stripping changes:** removing a member, suspending them, removing a Team Membership, or changing a role cannot complete while affected Open/Pending Conversations remain individually assigned. An Owner/Administrator/Supervisor must explicitly hand off, transfer, or return each one; the reconciliation and access change commit atomically. No automatic reassignment occurs.
- **Emergency Security Suspension:** an Owner-only, re-authenticated, audited in-product action with mandatory reason/incident reference. It immediately suspends the member, revokes sessions, returns all their Open/Pending Conversations to their Teams' queues, and notifies Owners/Administrators. It is reversible; returned work never returns automatically. Administrators and OMICX staff have no in-product emergency control.

## 4. Success metrics and pilot

**Pre-build gate:** 3–5 documented discovery interviews with Egyptian BPO operators before build freeze.

**Pilot design:** 6 weeks with 2–3 Egyptian BPO design partners, each running 1–3 Client Businesses and 5–15 Support Agents; at least one BPO must run 10–15 Support Agents across 2 or more Client Businesses. Both Channels must be exercised. Pilot participation, pricing, and signed commitments are not yet settled.

| Dimension | V1.0 success bar |
|---|---|
| Tenant safety | Zero cross-Organization or cross-Client Business data exposures in authorization tests and pilot; all unauthorized requests denied. |
| Inbound reliability | ≥99.5% of inbound provider events are persisted and routed successfully; inbox visibility is within 5 seconds at p95 from webhook persistence; duplicate provider events produce one effect and no duplicate Customer-visible messages or Conversations. |
| Outbound reliability | Eligible outbound replies reach provider acceptance within 60 seconds p95; zero accepted replies silently lost; every terminal failure is visible; 100% of ambiguous WhatsApp sends appear as Delivery Unknown and are never automatically re-sent. |
| Channel activation | ≥90% of pilot Administrators/Owners activate their first Channel without OMICX assistance. |
| Agent adoption | ≥80% of pilot Conversations are handled end to end in OMICX, with no workaround required. |
| Operational improvement | Per BPO: at least 10% lower median First Response Time, or at least a 20 percentage-point increase in timely visibility of delayed backlog (seen within 5 minutes), without material deterioration in the other measure. Baseline comes from documented prior-tool/manual reporting. |

Any critical isolation, data-loss, security, or privacy failure fails the pilot regardless of adoption or speed metrics. The pilot ends with a formal exit report documenting each partner's prior-tool baseline, results against every gate, incidents, scope friction, and the launch decision.

**Non-functional targets (provisional engineering SLOs; not contractual until measured)**

| Area | Target |
|---|---|
| Core availability | 99.5% monthly for the core inbox and messaging path, excluding pre-announced planned maintenance. |
| Latency | Inbound webhook persisted → visible in inbox: p95 ≤5 seconds. Eligible outbound persisted → provider acceptance: p95 ≤60 seconds. |
| Capacity envelope per Organization | 50 concurrent Support Agents, 15 Client Businesses, 1,000 non-resolved Conversations, 10,000 messages/day, and tolerance for 20 messages/second bursts. |
| Initial platform test envelope | 5 Organizations / 250 Support Agents. |
| Recovery | In-region RPO ≤5 minutes and RTO ≤4 hours. Region-wide disaster risk is explicitly accepted; there is no overseas disaster-recovery region in V1.0. |

## 5. V1.0 launch scope

### 5.1 Accounts, Organizations, and invitations

- Public email + password registration with mandatory email verification, password recovery, and secure, revocable server-managed sessions. Registration email-verification links expire after 24 hours; password-reset links expire after 30 minutes. No SSO/SAML, social login, magic links, passkeys, or MFA in V1.0. Transactional email is English-only and sent through one provider.
- **Email change:** an authenticated user may change their account email after re-authenticating with their current password and verifying the new address. The old email remains canonical until verification; a 30-minute single-use token is sent to the new address; all sessions are revoked on completion; pending invitations remain bound to their original invited email and are not migrated. Email change never creates, releases, or alters an Organization Membership.
- A verified user without an occupying membership can either create a named BPO Organization—becoming its sole initial active Owner atomically—or accept a valid invitation. A user with an active or suspended membership cannot create another Organization or accept another invitation.
- Invitations are seven-day, single-use, hashed tokens. At most one pending invitation may exist per email per Organization; resending invalidates the prior token, and revocation blocks acceptance. Supervisor invitations require at least one Client Business assignment; Support Agent invitations require at least one Team membership; Administrator invitations require no additional scope. Invitation scope is immutable after sending.
- A valid invitation link verifies the invitee's mailbox. New invitees set a password during acceptance. Existing User Accounts must authenticate with the matching invited email; an invitation link never bypasses authentication. Membership, scope assignments, and acceptance commit atomically.
- Creating an Organization lands the Owner on an administration dashboard with an onboarding checklist: create a Client Business, create a Team, invite staff, connect a Channel, and complete Channel activation verification. No billing or card step.
- Multiple Owners are allowed. An Owner can promote another existing active member to Owner or demote an Owner, including stepping down, subject to at least one active Owner remaining. Owners/Administrators manage ordinary access changes only through the reconciliation rules in Section 3.

### 5.2 Client Businesses and Teams

- A Client Business is owned by exactly one BPO Organization. Its Channels, Customers, Visitors, Conversations, attachments, and operational data are isolated from all other Client Businesses. Owners/Administrators create, edit, archive, and restore Client Businesses. Hard deletion is not available. Each Client Business has an IANA timezone, defaulting to `Africa/Cairo`, used for reporting display.
- **Client Business archival** is soft and reversible. Archival requires every Conversation to be Resolved, every Channel Connection to be disconnected, and all outbound delivery work to be reconciled. An archived Client Business is read-only: no new Conversations, members, Teams, Channel Connections, or configuration changes. Owners, Administrators, and Supervisors assigned at archival keep scoped read-only history access; Support Agents lose access. Restoration re-enables administration, but every Channel must be reconnected and re-tested before becoming Active.
- A **Team** belongs to exactly one Client Business. One Client Business may have multiple Teams. One Support Agent may belong to multiple Teams across multiple Client Businesses. Every Channel Connection has exactly one default receiving Team within its Client Business. An empty Team remains valid; its Unassigned Queue stays visible to authorized Supervisors and Administrators.
- **Team archival** is Owner/Administrator-only, soft, and reversible. It requires zero Open/Pending Conversations, no non-disconnected Channel Connection using the Team as default, no outbound delivery work awaiting intervention, and an active parent Client Business. Archived Teams are read-only; active Team Memberships are deactivated for reason `team_archived`; resolved history is read-only for Owners/Administrators and assigned Supervisors, and inaccessible to Support Agents. Restore reactivates only memberships archived for that reason that remain eligible. Conversations stay Resolved, and prior individual assignments are not restored. Hard deletion is not available.
- A Conversation cannot exist without a Team. Routing failures do not create teamless Conversations; they create Routing Exceptions.

### 5.3 Channels and activation

V1.0 ships exactly two first-party Channels. Instagram, Messenger, Email, SMS, voice, third-party chat plugins, and WhatsApp BSPs are excluded.

**Website Chat**

- One native OMICX embedded widget per Client Business, installed through a JavaScript loader. Up to 10 explicit HTTPS origins are allowed per connection; wildcards and duplicates are rejected. The widget does not integrate with tawk.to, Chatwoot, or other third-party chat products.
- Branding settings: display name, optional logo, primary color, and welcome message. Primary color must pass contrast validation. No pre-chat form, business hours, offline form, auto-replies, CSAT, file upload, typing indicators, or read receipts. Visitors can send text immediately; Conversations queue even when no Support Agent is online; the widget never claims an Agent is online.
- Anonymous Visitor continuity uses a hashed, high-entropy Visitor Token scoped to one Organization, Client Business, Website Chat Channel Connection, and host-page origin. The Website Chat loader stores the token in the host page's origin-scoped first-party storage and passes it to the iframe through a validated `postMessage` bridge; the iframe does not depend on third-party iframe storage. A token valid on one allowed origin does not authorize history on another origin. See ADR-0013.
- The server enforces a 30-day inactivity expiration, refreshed only by opening the widget or sending a message—not by passive loads, Agent replies, receipts, or keepalives. Browser storage is best-effort: browser eviction, privacy controls, incognito, a different origin, or a different browser creates a new Visitor; old Conversations stay intact and never merge.
- **Activation test:** at least one allowed origin, successful widget bootstrap/load on an allowed origin, and a real flagged Test Conversation started from the widget, answered by an eligible handler, and resolved. Test Conversations are flagged and excluded from operational reporting, workloads, and adoption metrics; they are never linked to a Customer.

**WhatsApp**

- Direct connection to the client-owned WhatsApp Business Account via the official Meta WhatsApp Cloud API, using manual per-Client-Business credential configuration by an Owner/Administrator. One active WhatsApp phone number per Client Business. No BSP, no Meta Embedded Signup, and OMICX does not own or provision numbers.
- **No templates, campaigns, or WhatsApp Calling.** Meta's 24-hour customer service window is enforced in UI and backend: free-form Agent text is allowed only after a Qualifying Inbound Message, expires exactly 24 hours after the latest such message using Meta's original event timestamp, and is reset only by another qualifying inbound WhatsApp message. Outbound Agent messages, status receipts, calls, reactions, and Website Chat messages never reset it. Conversation status and the WhatsApp Reply Window are independent. Meta remains final authority; provider rejection due to a closed window follows the delivery-failure workflow.
- **Activation test:** an Owner/Administrator enters an authorized test-recipient WhatsApp number; OMICX issues a hashed, single-use, 10-minute activation code. The recipient sends that code to the connected Client Business number. A matching signed webhook creates a **Test Identity** and a flagged text-only **Test Conversation** (no normal Customer or Visitor record). An eligible Team member claims or is assigned it and sends a free-form reply through the normal outbound pipeline. Only a matching `delivered` or `read` status webhook completes `pending_verification → active`; `sent` alone is insufficient. Unmatched inbound events during verification become Routing Exceptions. Test data is hard-purged 30 calendar days after any terminal attempt (`succeeded`, `failed`, `expired`, `cancelled`); minimized attempt metadata and audit events remain.
- **Media:** inbound JPEG/PNG images and PDF documents are viewable/downloadable by authorized Agents, stored privately, and scanned/quarantined before display per policy. Unsupported inbound content is persisted and displayed as an explicit placeholder; caption-less media still qualifies. Outbound attachments are not supported. Website Chat is text-only.

**Connection lifecycle (both Channels)**

- States: `draft → pending_verification → active`, plus `suspended` and `disconnected`. `suspended` is a reversible traffic pause (manual or on confirmed health failure): no new Conversations or outbound sends, existing Conversations remain readable, Website Chat shows an unavailable state, and inbound WhatsApp events become terminal Routing Exceptions. `disconnected` removes credentials/configuration and disables the widget; reconnecting starts at draft/pending verification with a full activation test. Automatic disconnection does not occur on health failure.
- Suspension/disconnection never deletes history or silently replays missed inbound events. Reactivation revalidates health and, for WhatsApp, the current 24-hour window. Unsent queued messages may resume only if still eligible; ambiguous attempts are never re-sent automatically.
- A different WhatsApp phone number is a new Channel Connection identity; Conversation history stays with its original connection.

### 5.4 Customer identity, Visitor handoff, and Customer Timeline

- A Customer belongs to exactly one Client Business. Customers are never shared or matched across Client Businesses. Within a Client Business, a Customer may hold multiple verified Channel Identities.
- Anonymous Website Chat users are Visitors, not Customers. **Visitor Handoff** uses WhatsApp click-to-chat with a single-use, short-lived (10-minute), hashed handoff token. A verified inbound WhatsApp message from the handoff number links the Visitor to the matching or newly created Customer in the same Client Business. It associates the Visitor's history with the Customer but never merges Website Chat and WhatsApp Conversations. No SMS gateway, OTP UI, fuzzy matching, or manual merging exists in V1.0.
- **Customer Timeline** aggregates Conversations across a Customer's Channel Identities within one Client Business, but never bypasses Conversation authorization. Owners/Administrators see the full Client-scoped Timeline; Supervisors see the full Timeline for assigned Client Businesses; Support Agents see only Conversations they independently can access—their own assignments, their Teams' unassigned queue, and their own resolved history while authorized. Unauthorized Conversations must not leak through counts, previews, pagination totals, filters, realtime channels, or attachment metadata.

### 5.5 Conversation rules, ownership, and assignment

- A **Conversation** is one continuous interaction between exactly one Customer or Visitor and one Channel Connection within one Client Business. A WhatsApp activation-test Test Conversation is the sole exception: it is owned by one Test Identity instead of a Customer or Visitor. Each Conversation always has exactly one Team, optionally one assigned conversation handler, and one status.
- At most one non-resolved Conversation exists per Customer/Visitor + Channel Connection. A **Qualifying Inbound Message**—any genuine message from the conversation counterparty (Customer or Visitor) durably received, including caption-less media and unsupported-content placeholders—creates or appends to the Open/Pending Conversation, returns Pending to Open, updates response clocks, and resets the WhatsApp Reply Window where applicable. Reactions, calls, delivery/read receipts, system notices, provider events, and staff messages never qualify.
- Once a Conversation is **Resolved**, it is terminal: no reopening. The next qualifying inbound message creates a new Conversation in the Channel Connection's current default receiving Team with no individual conversation-handler assignment. Old threads remain in the Customer Timeline. Threads are never merged, and Conversations never transfer across Client Businesses.
- Statuses: **Open** is the initial status and active-work state. **Pending** means waiting for the Customer or Visitor, set manually by the assigned conversation handler, an authorized Supervisor, Owner, or Administrator; a qualifying inbound message returns it to Open. Agent replies never auto-change status. **Resolved** is terminal and can be set by the assigned conversation handler, an authorized Supervisor, Owner, or Administrator.
- Individual assignment is optional; an assigned conversation handler must hold active Team Membership in the assigned Team. **Unassigned Queue** contains non-resolved Conversations in a Team with no assigned conversation handler (it is per Team, never per Client Business or teamless).
- **Visibility and actions:** Support Agents see their Teams' Unassigned Queues and their own assignments; they cannot see teammates' assigned Conversations. Agents (and Owner/Administrators with Team Membership) can claim unassigned Conversations in their Teams. A handler can hand off their Conversation to another eligible active handler in the same Team, transfer it to another Team in the same Client Business (clearing individual assignment), or return it to the Team queue.
- Supervisors can assign, hand off, transfer, return to queue, set Pending, and resolve Conversations in assigned Client Businesses. Owners/Administrators can perform all these management actions across all Client Businesses without Team Membership; they need Team Membership only to claim or send Customer-facing messages.
- All assignment, handoff, transfer, queue-return, status, and access-reconciliation actions are atomic and audited. No automatic routing, round-robin, load balancing, or automatic reassignment exists.

### 5.6 Messaging reliability and delivery

- Inbound provider events are authenticated, deduplicated by provider identifier, durably persisted before webhook acknowledgement, and processed transactionally; duplicates never create duplicate Messages, Conversations, transitions, or window resets. Side effects such as notifications and outbound intents publish after commit. Delivery-status callbacks for existing outbound messages may still update delivery state even if the Channel Connection is suspended, provided they authenticate and correlate; they never create inbound Messages or Conversations.
- Outbound messages are persisted before dispatch and processed through a durable outbox. Each Conversation has its own **FIFO Conversation Outbound Queue**; messages are submitted sequentially in Agent send order. For WhatsApp, one unresolved attempt is active per Conversation at a time, and the next queued message is released only after that attempt reaches a matching provider status or the Agent explicitly skips it. A definitive failure or Delivery Unknown pauses later queued messages until the blocking message is retried successfully or the Agent explicitly chooses **Skip and Continue**.
- Website Chat delivery is idempotent and auto-retried. For WhatsApp, OMICX retries only failures known to occur before provider acceptance or explicitly classified retryable rejections within bounded policy. An ambiguous outcome becomes **Delivery Unknown**: it is never auto-resent, can reconcile from status webhooks, and requires an explicit conversation-handler decision—retry as a new attempt with a duplicate warning or stop retrying. Provider acceptance (a provider message ID) does not mean the Customer received the message; `sent`, `delivered`, `read`, and `failed` statuses update delivery state when Meta provides them.
- No delivery guarantee claims exactly-once for WhatsApp. The guarantee is: no accepted message is silently lost, every terminal failure is visible, and no automatic duplicate is sent for an ambiguous attempt.

### 5.7 Notifications and realtime

- Staff receive WebSocket-driven in-app notifications backed by a persisted per-membership Notification inbox with unread count, individual mark-as-read, mark-all-read, and reconnection catch-up.
- Realtime delivery uses a durable per-membership event stream with cursor-based replay; Redis Pub/Sub is a wake-up signal only, and PostgreSQL remains authoritative. Clients recover missed events by cursor; a cursor older than the 7-day replay window triggers a full authorized resync. See ADR-0010.
- Events: a new unassigned Conversation entering a Team queue, sent to that Team's members and the Client Business's Supervisors; assignment/handoff to the member; Team transfer into a Team; new inbound message from the Customer or Visitor on the member's assigned Conversation; paused outbound queue requiring retry/Skip and Continue; Channel Connection health failure to Owners/Administrators. Notifications carry no message content and grant no access.
- No browser push, operational email/SMS, sounds, notification preferences, digests, typing indicators, Agent presence/availability status, or read receipts in V1.0. Account, invitation, and security emails remain the only staff emails.

### 5.8 Supervisor operations and operational summary

- **Live supervisor view:** queues, unassigned and delayed Conversations, and current Agent workload. Owners/Administrators see all Client Businesses; Supervisors see assigned Client Businesses; Support Agents have no reporting view.
- **Standard operational summary** for the viewer's authorized Client Business scope over a selected period; no custom report builder, scheduled delivery, or CSV/PDF export. Core indicators:
  - **First Response Time:** time from a Conversation's first Qualifying Inbound Message to its first successful outbound Agent text reply. WhatsApp counts only replies with `sent`, `delivered`, or `read` status; provider acceptance alone does not count. Test Conversations and non-message/system items are excluded.
  - **Delayed Conversation:** an Open Conversation unassigned for more than 15 minutes, or an Open Conversation whose latest qualifying inbound message has been unanswered for more than 60 minutes. Only qualifying inbound messages start the unanswered clock; Website Chat and WhatsApp follow the same thresholds.
  - **Agent Workload:** count of Open plus Pending Conversations individually assigned to a conversation handler; test Conversations excluded. Resolved Conversations do not count.
- All durations are continuous wall-clock time; no business-hours calendar or holiday handling. Display uses the Client Business's IANA timezone (default `Africa/Cairo`); storage is UTC. Aggregates never expose Conversations outside the viewer's authorization.

### 5.9 Audit Log, Routing Exceptions, and emergency controls

- **Audit Log:** read-only, append-only UI in Organization administration with filters for date, category, actor, Client Business, and event type, plus pagination. Owners/Administrators see all Organization events; Supervisors see only Client-scoped events for assigned Client Businesses; Support Agents have no access. Covers registration/email verification, email change, login success/failure, invitations, role/ownership changes, Client Business/Team/Channel Connection configuration, Conversation assignment/handoff/transfer/status, outbound retry/Skip and Continue decisions, and emergency suspension. It excludes message bodies, credentials, codes, tokens, and hashes. No export or audit API.
- **Routing Exception:** a durable terminal record when an authenticated inbound event fails a gate—Channel suspended/disconnected, Client Business archived, invalid/ambiguous routing, archived/missing default Team, unrecognized recipient, or tenant resolution failure. No normal Customer, Visitor, Conversation, or Message is created. Exceptions are visible only to Owners/Administrators with sanitized diagnostics and corrective guidance. They never auto-replay, and no product Retry/Replay control exists; repairing configuration or reactivating a Channel affects only future eligible events. Full payloads purge after 30 days, retaining non-identifying metadata; statutory records follow legal hold rules. Events unattributable to one tenant remain restricted platform-level diagnostics.
- **Emergency Security Suspension** is defined in Section 3. OMICX staff have no in-product tenant membership controls.

### 5.10 Localization, browsers, and accessibility

- Staff dashboard and transactional emails are English-only. Website Chat is bilingual English/Arabic with a visitor language choice and correct RTL/LTR layout. Customer and Visitor message content in any Unicode script, including Arabic and mixed-direction text, must store and render correctly everywhere. No auto-translation or Arabic staff UI in V1.0.
- Staff dashboard: desktop-oriented responsive web app on the latest two stable major versions of Chrome, Edge, Firefox, and Safari. No native apps and no phone-optimized Agent workflow requirement. Website Chat supports those desktop browsers plus the latest two iOS Safari major releases and the latest two Android Chrome versions on supported Android releases. Third-party in-app browsers/WebViews are not guaranteed.
- WCAG 2.2 Level AA is the engineering target for core staff and widget workflows: semantic structure, full keyboard operation, visible focus, labelled controls, WCAG 2.2 AA target sizes, contrast, reflow/text-resize behavior, and accessible dynamic announcements. Evidence includes automated checks, keyboard tests, and manual NVDA, VoiceOver, and TalkBack smoke tests. This is not a claim of independently certified compliance; no external certification is required. Client-branded colors must pass contrast validation. Arabic/mixed-direction content must preserve correct language attributes, focus/reading order, and announcements.

### 5.11 Security, privacy, deployment, and retention

- **Deployment:** OMICX-operated multi-tenant SaaS only. No self-hosting, on-premises, dedicated single-tenant, or customer-selected hosting regions. Production data, replicas, logs, backups, object storage, media, and encryption keys remain in one approved Egyptian region, fixed and disclosed before onboarding. No automatic cross-region replication. Hosting provider/region selection and cross-border review must be approved by Egyptian counsel before production data is stored. A separately authorized cross-border fallback is permitted only under ADR-0009; it is never automatic.
- **Internal access:** no platform-admin console, tenant impersonation, or routine OMICX staff browsing of tenant data. Infrastructure/DB access is least-privilege break-glass only, time-limited, logged, and requires written BPO authorization for any Customer or Visitor content access. No production data or secrets in development, testing, demos, or training; use synthetic data. Legal/security incidents outside the product follow a separate documented procedure, never a general impersonation capability.
- **Data protection and retention:** no in-app hard deletion of Conversations, Messages, Customers, attachments, or Audit Log entries. Operational data, including soft-archived Client Businesses, remains for the documented purpose/contract life; Audit Log for the Organization's life; Routing Exception payloads 30 days; Notifications 90 days; Realtime event stream records 7 days; WhatsApp activation-test content 30 days after terminal attempt outcome. A separate statutory-log tier applies where required (counsel to confirm scope and duration; at least 180 days where Law 175/2018 applies). Organization closure/erasure is an operator-only, audited process with export and purge within 30 days except legally required records; legal holds suspend deletion. Data-subject rights are handled through a documented operator process.
- **Legal prerequisite:** Egyptian Personal Data Protection Law (Law 151/2020) compliance groundwork—lawful basis, privacy notices/consent where required, processor terms, data-subject request handling, retention enforcement, backup purging/tombstones, and incident response—must be documented and approved by Egyptian counsel before production use with real personal data. Meta/WhatsApp and infrastructure providers' processing roles and cross-border implications must be disclosed. This PRD is not legal advice.
- **Security controls:** enforce Organization and Client Business authorization server-side on every request and realtime subscription; PostgreSQL row-level security is defense in depth; encrypted secrets and Channel Connection credentials, never logged or shown in Audit Log; rate limits on authentication, invitation, Visitor handoff, and activation flows; hashed tokens; session revocation after access changes and account email changes; data isolation in caches, object storage, logs, and backups.
- **Platform architecture:** Rust modular monolith—Axum/Tokio API and workers, React/TypeScript dashboard and widget, PostgreSQL 17 as source of truth, Redis for ephemeral caching/coordination and realtime wake-up (never source of truth; presence is not a V1.0 dependency), S3-compatible storage, Docker. Channel providers sit behind isolated adapter modules. Background work uses a durable outbox, idempotent handlers, and retries. Realtime delivery uses durable per-membership event streams with cursor replay (ADR-0010); maintenance and retention jobs run in the worker process (ADR-0011). Structured logs, metrics, and traces (OpenTelemetry) cover core flows without exposing Customer content. See §5.12 for the frontend stack and ADR-0008 for the architecture decision.

### 5.12 Frontend technology

OMICX V1.0 uses React and TypeScript for both frontend applications.

**Staff Dashboard**
- React 19.3
- TypeScript 7.1.x
- Vite 8.4.x
- TanStack Query
- Tailwind CSS
- Radix UI primitives

**Website Chat Widget**
- React 19.3
- TypeScript 7.1.x
- Vite
- Independently built and deployed.
- Embedded through an isolated cross-origin iframe.
- Supports English and Arabic, including RTL/LTR layouts.

**Routing and localization:** React Router; i18next / react-i18next.

**Backend integration**
- REST/JSON API.
- WebSocket for real-time communication.
- TypeScript API client generated from the Rust backend's OpenAPI contract.

Leptos and Rust/WASM are not selected for V1.0 frontend development.

This section supersedes any earlier PRD reference selecting Leptos for the dashboard or Website Chat widget.

**Authoritative architecture reference:** ADR-0008, V1.0 Technology Stack and Application Architecture.

## 6. Deferred and explicit non-goals

**V1.0 excludes** (no hidden dependencies, schema, UI, audit scope, or notification work for these):

- **Channels:** Instagram, Facebook Messenger, Email, SMS, voice, WhatsApp Business App backend, WhatsApp BSP integrations, Meta Embedded Signup, third-party chat plugins.
- **Messaging and widget:** WhatsApp templates, campaigns, proactive/business-initiated WhatsApp outreach, calls, CSAT, chatbots, auto-replies, business hours/offline flows, pre-chat forms, file uploads in Website Chat, outbound attachments on either Channel, typing indicators, read receipts, Agent presence/availability, bulk inbox actions.
- **Workspace:** internal notes and @mentions, inbox search and extra filters, tags, priority, SLA targets/timers, canned replies, CSV/PDF export, manual Customer profile editing, manual Customer merge, custom roles, Supervisor-as-Agent dual role, multi-Organization membership or switcher, self-leave, account/Organization self-deletion, SSO/SAML, social login, magic links, passkeys, MFA.
- **Automation and platform:** public API, outbound webhooks, n8n/workflow automation, AI-assisted support, custom report builder, scheduled reports, advanced analytics, client-facing portal, billing/Paymob, native mobile apps, platform-admin console or impersonation, CRM, email marketing, help-center builder, automated routing/round-robin/load balancing.
- **Deployment/data:** self-hosted/on-prem/dedicated deployments, customer-selected regions, multi-region replication or overseas DR (except the separately authorized cross-border fallback in ADR-0009), conversation/message editing or deletion, in-app hard deletion.

**Future (not V1.0):** workflow automation, AI support, client portal, advanced analytics, Paymob billing, and the deferred candidates above. Any future addition requires an explicit scope decision and must not become a dependency of the core support path.

## 7. Delivery sequence and unresolved external dependencies

**Sequence**

1. **Discovery and shaping:** complete and document 3–5 Egyptian BPO discovery interviews; validate the problem, ICP, channel mix, workflows, reporting needs, and baseline measures; recruit 2–3 pilot BPOs.
2. **Riskiest-slice prototype:** timeboxed prototype to build and test Meta webhook → tenant/Client Business resolution → inbox → WhatsApp reply and status, plus duplicate, retry, disconnect, and cross-Client-Business denial cases. This validates UX and architecture before broad build.
3. **Estimate and build:** no release date, pilot start date, team composition, or velocity is committed. Re-estimate the frozen scope with named team capacity after discovery and prototype; freeze scope formally before full build.
4. **Pilot and launch gates:** run the 6-week pilot from Section 4; pass all safety, reliability, activation, adoption, and operational-improvement gates before general availability.
5. **Next-version planning:** prioritize deferred features from pilot evidence; keep automation/AI/billing later.

**Unresolved external dependencies (open decisions, not hidden assumptions)**

| Dependency | Needed before |
|---|---|
| Approved Egyptian hosting region/provider and backup/log/object-storage/key-management design; Egyptian counsel sign-off on residency and cross-border posture | Production data or staging with real data |
| Session idle/absolute lifetimes and concurrent-session policy | Authentication implementation |
| IaC and HA tooling for the self-managed fallback (Patroni/repmgr, pgBackRest/WAL-G, Redis Sentinel, MinIO, Vault/OpenBao) | Provider selection and production deployment |
| Key-management selection (regional KMS/HSM or Vault/OpenBao) | Production deployment |
| Transactional email provider and deliverability setup (sender domain, verification, invites, password reset) | Authentication/invitation implementation |
| Malware-scanning engine and concrete attachment size/type limits for inbound WhatsApp media | WhatsApp media implementation |
| Meta app configuration, webhook setup, credential/rotation runbook, and Client Business administrator setup guidance | WhatsApp adapter build and activation |
| Legal documents: privacy notices/consent basis, DSR operator procedure, processor terms, statutory-log scope, legal holds, backup tombstone procedure | Any production personal data |
| 3–5 documented discovery interviews, pilot BPO commitments, and prior-tool baseline data | Build freeze and pilot |
| Named engineering/product/design/QA capacity and delivery dates | After prototype; before any release commitment |
| Commercial pricing, pilot contracts, and support model (billing product remains out of scope) | Paid pilot or commercial launch |

## 8. Open questions for re-validation

No further product-rule questions block design. Re-validate the following during discovery/pilot: whether Website Chat + WhatsApp alone cover the pilot's daily volume; whether manual claiming and handoff without automatic routing creates unacceptable delays at the upper operating bound (50 Agents / 15 Client Businesses); whether a 6-week pilot yields enough baseline data for the 10% FRT / 20-point backlog-visibility targets; whether the 99.5% availability and in-region RPO/RTO targets are sufficient for pilot BPOs; and which deferred feature causes the most operational friction.
