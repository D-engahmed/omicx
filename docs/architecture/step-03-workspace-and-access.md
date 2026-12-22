# Step 03: Organization Workspace and Access Management

This document describes the Step 03 implementation on top of the Step 02 identity and Organization bootstrap milestone. It covers BPO Organizations, Client Businesses, Teams, Organization Memberships, Organization Invitations, Team Memberships, Supervisor-to-Client-Business assignments, authorization, audit integration, and the dashboard workspace UI.

Source-of-truth order used during implementation: current Step 01/02 implementation, approved ADRs (`docs/adr/`), PRD, implementation docs, then prompt. No existing ADR was rewritten. The implementation adds no architectural dependency or service outside the modular monolith and does not change the Step 01/02 pinned stack.

## Product validation gate

The PRD product validation gate remains **NOT PROVIDED / NOT VERIFIED**. Step 03 implements the access-management domain required by the PRD and prompt; it does not supply, invent, or claim completion of the business product validation gate or the V1 freeze gate.

## Domain model and invariants

The database is PostgreSQL 17 and remains the source of truth. Migrations are forward-only:

- `0004_step03_workspace_access.sql`: Step 03 tables, composite foreign keys, validation/owner triggers, RLS policies, security-definer mutations, and runtime grants.
- `0005_step03_hardening.sql`: qualified invitation update columns, serialized last-active-Owner enforcement and compensating scope reconciliation with audit records, and hardened mutation functions.
- `0006_step03_invitation_expiry.sql`: persistent invitation expiry function (`expire_organization_invitation_by_token_hash`), trigger hardening against direct inactive Team Membership/Supervisor assignment inserts, and grants.
- `0003_step02_security_remediation.sql` and `0007_step02_outbox_claim_qualify.sql`: shared Step 02 outbox/audit foundation and the outbox claim SQL fix used by invitation email delivery.

### Entities

| Entity | Table | Key invariants |
| --- | --- | --- |
| BPO Organization | `organizations` (existing) | One Organization namespace; every tenant row carries `organization_id`. Client-injected Organization ids are never trusted. |
| Client Business | `client_businesses` | Belongs to exactly one Organization (`organization_id` FK). `timezone` defaults to `Africa/Cairo` and must be a valid IANA timezone; `lifecycle_state` is `active` or `archived`; name is bounded/non-control. Indexed by Organization. |
| Team | `teams` | Belongs to exactly one Client Business and that Client Business's Organization. Composite FK `(organization_id, client_business_id)` prevents cross-Organization linking. A Team cannot be teamless/Organization-less. |
| Organization Membership | `organization_memberships` (existing, hardened) | One occupying Membership per User Account per Organization in the current model; roles `owner`, `administrator`, `supervisor`, `support_agent`; states `active`, `suspended`, `removed`. Organization Membership is distinct from Team Membership. |
| Team Membership | `team_memberships` | Links a Team and an Organization Membership in the same Organization via composite FKs. Active membership requires an active Organization Membership and active Team/Client Business. Active support agents may join multiple Teams; Owner/Administrator Team membership is optional; Supervisors cannot join Teams. Deactivation/removal sets `ended_at`/`end_reason` and retains history. |
| Supervisor assignment | `supervisor_client_business_assignments` | Separate table; only an active `supervisor` Organization Membership can hold an active assignment; multiple Client Businesses per Supervisor are allowed; composite FKs enforce same Organization; soft removal preserves history. Does not create Team Membership or customer-facing reply permission. |
| Organization Invitation | `organization_invitations` + relational scope tables `organization_invitation_client_businesses`, `organization_invitation_teams` | Exactly one pending invitation per Organization per normalized email; role is `administrator`, `supervisor`, or `support_agent` (never `owner`); 7-day expiry; single-use 256-bit opaque token stored only as SHA-256 hash; scope rows use composite FKs and are immutable after creation at the runtime boundary (SELECT only; scope changes require revocation and a new invitation). |
| Audit event | `audit_events` | Append-only history with mutation/truncate triggers and no runtime DML grant; see `step-02-security-remediation.md`. |

Composite foreign keys throughout (`(organization_id, id)` unique keys on parent tables) make cross-Organization links a database error even if an application check were missed. Tenant reads go through RLS policies; mutations go through authorized security-definer functions owned by the migration role with pinned `search_path` and no `PUBLIC` execute. Runtime `omicx_app` receives SELECT grants only on workspace tables (plus narrow execute grants) and has no direct write grant.

### Last active Owner invariant

Multiple active Owners are allowed. An Organization must always retain at least one active Owner. The database trigger `enforce_last_active_owner` rejects demoting, suspending, removing, or deleting the only active Owner (`23514` / `last_active_owner`). Membership mutation functions also acquire the Organization Owner advisory transaction lock; the trigger locks the Organization's active Owner rows and serializes concurrent demotions, so two simultaneous requests cannot both observe another active Owner. `security_hardening.rs` contains a concurrent-demotion test.

## Roles and authorization

Authorization is evaluated on the server from the authenticated User Account, the active Organization Membership, Organization boundary, role, and relational scope. Client-supplied role, Membership, Organization, or permission values are never trusted. `MeResponse.permissions` is derived server-side from the typed `Permission` enum so the dashboard can hide/disable unavailable actions; the API remains the enforcement point.

| Permission | Owner | Administrator | Supervisor | Support Agent | Enforcement notes |
| --- | --- | --- | --- | --- | --- |
| View workspace | Yes | Yes | Yes | Yes | Requires active Membership. |
| View Client Businesses / Teams / Team Memberships | Yes, all org | Yes, all org | Assigned Client Businesses and their Teams/members | Assigned Teams/members | Base permission is role-allowed; RLS helper functions narrow Supervisor rows to active assignments and Support Agent rows to active Team Memberships. |
| Create/update Client Businesses and Teams | Yes | Yes | No | No | `ManageClientBusinesses`, `ManageTeams`; security-definer functions also verify active Owner/Administrator role and Organization. |
| Assign/deactivate Team Memberships | Yes | Yes | No | No | `ManageTeamMemberships`; DB trigger/function rejects Supervisor targets, inactive/removed Organization Memberships, inactive Teams, and cross-Organization memberships. |
| View Members | Yes | Yes | No | No | `ViewMemberships`; RLS limits User Account visibility to self or same-Organization Owner/Administrator. |
| Manage Membership role/state | Yes, including promote/demote Owner | No Owner/Administrator targets and no promoting to Owner | No | No | `ManageMembershipRole`/`ManageMembershipState`; Owner can promote an active member to Owner or demote another Owner while preserving the last-active-Owner invariant; Administrator restrictions are enforced in both service checks and SQL. |
| View/manage invitations | Yes | View/manage only Supervisor/Support Agent invitations | No | No | `ViewInvitations`/`ManageInvitations`; Owner can invite administrator/supervisor/support_agent (never owner); Administrator cannot create/view/revoke Administrator invitations. |
| Manage Supervisor assignments | Yes | Yes | No | No | `ManageSupervisorAssignments`; target must be active supervisor Membership and Client Business in the same Organization. |
| Accept invitation | Any authenticated account with no occupying Membership and matching email; new accounts can create an account from the invitation | | | | Public token preview/accept endpoints are rate-limited by peer IP and fail closed if Redis is unavailable. Existing accounts must sign in with matching normalized email; new accounts must set a password and are created verified atomically with Membership and scope. |

Scope reconciliation is explicit: changing a role to `supervisor` is rejected with `scope_conflict` while active Team Memberships exist, and changing away from `supervisor` is rejected while active Supervisor assignments exist. Suspending/removing an Organization Membership deactivates active Team Memberships and removes active Supervisor assignments in the same transaction (with audit records) while preserving historical rows and attribution. Suspension/removal also revokes the affected account's sessions. Removal is terminal; a removed Membership cannot be reactivated.

## Invitations

- **Creation**: Owner or Administrator creates a pending invitation with normalized email, allowed role, and role-specific scope. `administrator` invitations must not carry Team or Client Business scope; `supervisor` invitations require at least one Client Business and no Teams; `support_agent` invitations require at least one Team and no Client Businesses. All referenced scope rows must belong to the actor's Organization and be active.
- **Token security**: `generate_opaque_token()` creates 32 random bytes (256 bits) encoded URL-safe base64. Domain token/invitation tables persist only `sha256_base64(token)`; the raw token appears only in memory and inside the AES-256-GCM encrypted outbox payload until delivery/expiry. It is never stored in plaintext at rest, in audit metadata, logs, API responses, or the invitation table.
- **Delivery**: Enqueue happens in the same transaction as invitation/account mutation through the encrypted transactional outbox. No API handler calls SMTP. The Worker sends with the retry/lease/expiry behavior documented in `step-02-security-remediation.md`.
- **Expiry**: Invitations expire after 7 days. `expire_organization_invitation_by_token_hash` persists `expired` before preview/accept errors are returned, and the Worker's periodic `expire_organization_invitations()` updates due rows and emits audit events. Expired invitations cannot be accepted or resent; they may be revoked for clarity but are not pending.
- **Resend**: Rotates to a new 256-bit token/hash and a fresh 7-day expiry in one transaction, cancels any unsent pending outbox row for that context via `email_outbox_enqueue`, enqueues a new encrypted message, and writes audit. The old token is immediately invalid.
- **Revocation**: Pending/expired invitations become `revoked` with timestamp; accepted invitations cannot be revoked. Revocation blocks preview/acceptance. Administrator can only revoke/see Supervisor/Support Agent invitations.
- **Preview**: Public, rate-limited endpoint returns Organization name, invited email, role, status, and expiry without echoing the token. Invalid/revoked/expired tokens return safe errors.
- **Acceptance**:
  - Existing-account path requires a valid session whose account's normalized email matches the invitation; otherwise `existing_account_requires_login` or `invitation_email_mismatch`. Requires verified email.
  - New-account path requires `new_password`, validates password policy, hashes with Argon2id, and calls `accept_organization_invitation_new_account` to atomically create a verified account, active Membership, role-appropriate scope rows, mark invitation accepted, and audit. Existing accounts cannot be hijacked by creating a duplicate normalized email.
  - An occupying Membership prevents acceptance with HTTP `409` / `organization_exists` and leaves the invitation pending. A unique pending index per `(organization_id, normalized_email)` prevents duplicate pending invitations.
- **Atomicity**: Invitation state, Membership, scope rows (including Supervisor assignments for supervisor invitations and active Team Memberships for support-agent invitations), audit records, and invitation acceptance are committed in the same transaction.

## API surface

All routes are under `/api/v1/`. Protected routes require the fixed `__Host-omicx_session` cookie and strict Origin validation for unsafe methods; public invitation preview/accept and auth endpoints use peer-IP Redis rate limits and fail closed with safe `503` on Redis outage. Request/response schemas are in `contracts/openapi/openapi.json` and generated client types in `frontend/packages/api-client/src/generated/api.ts`.

- Client Businesses: `GET/POST /client-businesses`, `GET/PATCH /client-businesses/{client_business_id}`.
- Teams: `GET/POST /client-businesses/{client_business_id}/teams`, `GET /teams`, `GET/PATCH /teams/{team_id}`.
- Team Memberships: `GET/POST /teams/{team_id}/memberships`, `POST /team-memberships/{team_membership_id}/deactivate`, `DELETE /team-memberships/{team_membership_id}` (both deactivation/removal paths share the same handler and return the updated `TeamMembershipResponse`, preserving historical attribution).
- Memberships: `GET /memberships`, `GET/PATCH /memberships/{membership_id}`, `PATCH /memberships/{membership_id}/role`, `PATCH /memberships/{membership_id}/state`. `PATCH` accepts exactly one of `role` or `state`.
- Invitations: `GET/POST /invitations`, `POST /invitations/{invitation_id}/resend`, `POST /invitations/{invitation_id}/revoke`, `POST /invitations/preview`, `POST /invitations/accept`.
- Supervisor assignments: `GET/POST /supervisor-assignments` (optional filters `membership_id`, `client_business_id`), `DELETE /supervisor-assignments/{membership_id}/{client_business_id}`.
- Existing endpoints (`/me`, `/organizations`, auth, health, OpenAPI) remain compatible; `/me` now includes derived permissions and workspace context. Invitation preview/accept added explicit `429`/`503` contract responses.

All request DTOs use `deny_unknown_fields`; validation and conflict codes are mapped to stable API error codes consumed by the dashboard error explainer.

## Dashboard UI

The English-only dashboard (`frontend/apps/dashboard`) extends the existing auth provider, router, layout, and generated API client; it does not contain fake data or placeholder feature modules.

- `/dashboard` is the real Overview showing Organization, active Membership/role, Client Business count/list, and Team summary.
- `/workspace/client-businesses` and `/workspace/client-businesses/:clientBusinessId`: list/create/edit Client Businesses (name, IANA timezone), with empty/loading/error states and permission-gated create/edit.
- `/workspace/teams` and `/workspace/teams/:teamId`: list/create Teams under a Client Business, view/update Team details, assign active eligible members, and deactivate/remove Team Memberships with history display.
- `/workspace/members`: member list with role and state labels; Owner/Administrator controls expose only server-permitted actions, block Administrator editing of Owners/Administrators, require confirmation for state/role changes, explain conflicts (last Owner, scope conflicts), and disable duplicate submissions while a request is in flight.
- `/workspace/invitations`: create invitations with role-specific scope selection, list statuses/expiry, resend, and revoke; invalid local/client combinations are prevented before submission and server conflicts are explained.
- `/workspace/supervisors`: list Supervisor assignments, assign an active Supervisor to an active Client Business, and remove assignments.
- `/accept-invitation`: replaces the URL token with router history replacement before previewing/accepting, shows Organization/invited email/role/expiry, handles missing/invalid/expired/revoked/completed states, supports new-account password creation and existing-account sign-in/mismatch flows, prevents StrictMode duplicate preview/accept, and never renders or logs raw tokens after cleanup.
- Navigation/sidebar filters by `permissions` from `/me`; server-side checks and RLS remain authoritative. Only HTTP `401` clears authentication; temporary failures keep context and show retryable `SessionRecovery`.

Accessibility uses semantic landmarks, labeled form controls, error text associated with fields, buttons that expose disabled/busy state, and keyboard-accessible native controls/dialogs. The widget remains unchanged and retains its English/Arabic behavior.

## Audit coverage and safety

Every Step 03 mutation records an `audit_events` row in the same transaction as the mutation, including Client Business create/update, Team create/update, Team Membership activation/deactivation, Supervisor assignment create/remove, invitation create/resend/revoke/expiry/accept, Membership role/state changes, Owner promotion/demotion, session revocation on suspension/removal, and compensating scope deactivation/removal. Public/expired invitation handling records safe metadata. Metadata uses only allowlisted scalar keys (for example `role`, `previous_role`, `new_role`, `state`, `previous_state`, `new_state`, `reason_code`, IDs, and `attempted_action`). Raw tokens, token hashes, password hashes, request bodies, and email content/addresses are never stored in audit metadata. Authorization denials use `record_denied_event` with `attempted_action` only.

## Explicitly deferred and out of scope

Deferred from Step 03 (no placeholder APIs/UI):

- Client Business and Team archival/restore transitions and archive-dependent constraints; role permission for archive; UI for archived lifecycle. The schema permits `active`/`archived` lifecycle values, and creation defaults to `active`, but no archive/restore endpoint or UI is exposed.
- Multi-Organization occupying Memberships, Organization switching/invitation stacking, Organization transfer, platform administration, tenant impersonation.
- Email address changes, account deletion/export, SSO, MFA/passkeys, password history, and notification preferences.
- Organization invitation bulk operations, custom expiration durations, non-expiring invitations, or invitation scope editing in place (scope is immutable; revoke and re-invite).

Out of scope for Step 03 and intentionally absent: WhatsApp/Meta Cloud API/webhooks, Channel Connections, Website Chat business integration, Customers, Visitors, Conversations, Messages, inbox, outbound dispatch, delivery status, attachments, routing queues, round-robin, AI/chatbots/n8n/Paymob/billing, cloud deployment packaging, and platform-admin features.

## Verification map

- `backend/apps/api/tests/workspace.rs`: end-to-end Client Business/Team/Team Membership/Invitation/Supervisor/Membership flows, role enforcement, tenant isolation, resend/revoke/scope validation, existing-account login/email matching, occupying membership conflicts, scope immutability.
- `backend/apps/api/tests/security_hardening.rs`: least-privilege/RLS/composite-FK/audit schema invariants, encrypted outbox and retries, invitation expiry persistence and history, concurrent Owner demotion invariant, trigger rejection tests.
- `backend/apps/api/tests/identity.rs`: auth lifecycle and sensitive endpoint rate limits including invitation preview/accept, Redis fail-closed behavior for all public sensitive endpoints, origin/CORS/cookie controls.
- `frontend/apps/dashboard/src/workspace.test.tsx`, `invitations.test.tsx`, `App.test.tsx`: workspace CRUD/permissions/error/loading/empty states, invitation creation/resend/revoke/accept states, StrictMode/URL token cleanup, session recovery.
- `docs/development/testing.md`: exact commands, manual live PostgreSQL/Redis/Mailpit integration, and Redis outage check.
