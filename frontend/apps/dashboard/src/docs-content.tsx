export type DocBlock =
  | { type: 'p'; text: string }
  | { type: 'h3'; text: string }
  | { type: 'list'; items: string[] }
  | { type: 'table'; columns: string[]; rows: string[][] }
  | { type: 'code'; text: string }
  | { type: 'callout'; tone?: 'info' | 'warning'; text: string }
  | {
      type: 'actions';
      actions: { label: string; to: string; external?: boolean }[];
    };

export interface DocSection {
  id: string;
  title: string;
  summary: string;
  keywords: string[];
  blocks: DocBlock[];
}

export const DOC_SECTIONS: DocSection[] = [
  {
    id: 'overview',
    title: 'Overview',
    summary: 'What OMICX implements today and how the documentation is organized.',
    keywords: ['omicx', 'documentation', 'overview', 'workspace', 'identity', 'access'],
    blocks: [
      {
        type: 'p',
        text: 'OMICX is a multi-tenant workspace for BPO organizations. The current implementation covers verified identity, server-managed sessions, a BPO Organization, Client Businesses, Teams, Organization Memberships, Invitations, Supervisor assignments, Website Chat, direct Meta WhatsApp Cloud API connections, and team-scoped conversations.',
      },
      {
        type: 'p',
        text: 'Use this documentation to understand the behavior that is available in the product and API today. Features outside the current implementation are listed explicitly in Current scope and limitations rather than presented as available.',
      },
      {
        type: 'h3',
        text: 'What you can do in the workspace',
      },
      {
        type: 'list',
        items: [
          'Create a verified account, recover a password, and sign in with a server-managed session.',
          'Create one BPO Organization and become its first active Owner.',
          'Create Client Businesses with an IANA timezone defaulting to Africa/Cairo.',
          'Create Teams under a Client Business and manage Team Membership history.',
          'Manage Organization Members, role changes, and active, suspended, or removed states.',
          'Invite Administrators, Supervisors, and Support Agents with role-specific scope.',
          'Assign active Supervisors to active Client Businesses.',
          'Configure Website Chat and direct Meta WhatsApp Cloud API Channel Connections for each Client Business.',
          'Operate team-scoped conversations, agent replies, WhatsApp delivery recovery, and terminal Routing Exceptions.',
        ],
      },
      {
        type: 'callout',
        tone: 'info',
        text: 'V1.0 deliberately focuses on Website Chat and direct Meta WhatsApp Cloud API messaging. Templates, campaigns, automation, billing, and additional channels remain outside this build.',
      },
      {
        type: 'actions',
        actions: [
          { label: 'Create an account', to: '/register' },
          { label: 'Sign in', to: '/login' },
        ],
      },
    ],
  },
  {
    id: 'getting-started',
    title: 'Getting started',
    summary: 'From account registration to your first BPO Organization.',
    keywords: ['register', 'verify', 'onboarding', 'organization', 'owner', 'sign in', 'password'],
    blocks: [
      {
        type: 'p',
        text: 'Start by creating an account with an email address and a password. Passwords must be between 12 and 128 characters and include at least one letter and one number.',
      },
      {
        type: 'h3',
        text: '1. Verify your email address',
      },
      {
        type: 'p',
        text: 'Registration returns a generic accepted response and sends a verification link when the address is eligible. Verification links are single-use, hashed at rest, and expire after 24 hours. You can request a new link from the check-your-inbox screen.',
      },
      {
        type: 'h3',
        text: '2. Create your BPO Organization',
      },
      {
        type: 'p',
        text: 'After signing in with a verified account that has no occupying Membership, OMICX asks you to name your BPO Organization. Creating it atomically adds you as the active Owner. Organization IDs, Membership IDs, roles, and states are derived on the server; you only submit the name.',
      },
      {
        type: 'h3',
        text: '3. Build the workspace structure',
      },
      {
        type: 'list',
        items: [
          'Create Client Businesses for the clients your BPO serves.',
          'Create Teams inside each Client Business.',
          'Invite members with a role and the scope that role needs.',
          'Optionally assign Supervisors to Client Businesses.',
        ],
      },
      {
        type: 'actions',
        actions: [
          { label: 'Start with an account', to: '/register' },
          { label: 'Already have an account? Sign in', to: '/login' },
        ],
      },
    ],
  },
  {
    id: 'sessions',
    title: 'Sign in and sessions',
    summary: 'How OMICX manages cookies, expiry, sign-out, recovery, and endpoint failures.',
    keywords: [
      'session',
      'cookie',
      '__Host-omicx_session',
      'expiry',
      'logout',
      'sign out',
      'recovery',
      '401',
      '503',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Authentication uses an opaque, server-managed session. The browser receives the session only as a fixed __Host-omicx_session cookie; the database stores a SHA-256 hash of the token, not the token itself.',
      },
      {
        type: 'h3',
        text: 'Cookie and expiry behavior',
      },
      {
        type: 'code',
        text: '__Host-omicx_session=<opaque-token>; Path=/; Secure; HttpOnly; SameSite=Lax',
      },
      {
        type: 'list',
        items: [
          'Secure, HttpOnly, SameSite=Lax, Path=/, and no Domain attribute; local development also serves the dashboard over HTTPS so the __Host- prefix remains valid.',
          'The default idle timeout is 1800 seconds (30 minutes) and the default absolute timeout is 43200 seconds (12 hours).',
          'Each sign-in creates an independent session. Signing out revokes only the current session and clears the cookie.',
          'Password reset and Membership suspension or removal revoke active sessions.',
        ],
      },
      {
        type: 'h3',
        text: 'Session restoration and recovery',
      },
      {
        type: 'p',
        text: 'When the dashboard loads, it asks GET /api/v1/me who is signed in. Only an explicit HTTP 401 response means the visitor is anonymous. Network failures, HTTP 503, and other temporary errors keep the current route and show a retryable session-recovery screen instead of signing the user out.',
      },
      {
        type: 'p',
        text: 'An authenticated user whose session check fails temporarily keeps the workspace context and sees a session warning while server-side authorization remains in force.',
      },
      {
        type: 'h3',
        text: 'Unsafe request protection',
      },
      {
        type: 'p',
        text: 'Unsafe /api/v1/ requests require an exact allowed Origin header. Sensitive authentication, recovery, invitation preview, and invitation acceptance endpoints use Redis-backed rate limits and fail closed with a safe 503 response when Redis is unavailable.',
      },
    ],
  },
  {
    id: 'roles',
    title: 'Roles and permissions',
    summary: 'The four Organization Membership roles and the server-authoritative access model.',
    keywords: [
      'owner',
      'administrator',
      'supervisor',
      'support agent',
      'permissions',
      'role',
      'last active owner',
      'authorization',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Authorization is evaluated on the server from the authenticated account, active Organization Membership, Organization boundary, role, and relational scope. The dashboard filters navigation and controls using server-returned permissions, but the API and database policies remain the enforcement point.',
      },
      {
        type: 'table',
        columns: ['Role', 'Workspace access', 'Management capabilities'],
        rows: [
          [
            'Owner',
            'All Client Businesses, Teams, Members, Invitations, and Supervisor assignments in the Organization.',
            'Manages Client Businesses, Teams, Team Memberships, Members, Invitations, and Supervisor assignments. Can promote an active member to Owner and demote another Owner while preserving at least one active Owner.',
          ],
          [
            'Administrator',
            'All Client Businesses, Teams, Supervisor and Support Agent Invitations, and Member directory.',
            'Manages Client Businesses, Teams, Team Memberships, Supervisor and Support Agent Invitations, and Supervisor assignments. Cannot edit Owners or Administrators, promote to Owner, or view/manage Administrator Invitations.',
          ],
          [
            'Supervisor',
            'Assigned Client Businesses, their Teams and Team Memberships, and the Overview.',
            'Can hold Supervisor assignments. Does not manage workspace structure or Memberships and cannot join Teams.',
          ],
          [
            'Support agent',
            'Assigned Teams and their Team Memberships, and the Overview.',
            'Can belong to one or more Teams. Does not manage workspace structure, Memberships, or Invitations.',
          ],
        ],
      },
      {
        type: 'h3',
        text: 'Membership states and the last active Owner',
      },
      {
        type: 'p',
        text: 'Organization Memberships can be active, suspended, or removed. A removed Membership is terminal and cannot be reactivated. An Organization must always keep at least one active Owner; the database serializes Owner changes so concurrent requests cannot remove the final active Owner.',
      },
      {
        type: 'h3',
        text: 'Scope reconciliation',
      },
      {
        type: 'p',
        text: 'Changing a role to Supervisor is rejected while active Team Memberships exist. Changing away from Supervisor is rejected while active Supervisor assignments exist. Suspending or removing a Membership deactivates active Team Memberships and removes active Supervisor assignments in the same transaction, with audit history and session revocation.',
      },
    ],
  },
  {
    id: 'client-businesses',
    title: 'Client Businesses',
    summary: 'Create and update the client organizations your BPO serves.',
    keywords: [
      'client business',
      'timezone',
      'iana',
      'africa/cairo',
      'europe/london',
      'lifecycle',
      'active',
      'archived',
    ],
    blocks: [
      {
        type: 'p',
        text: 'A Client Business represents a client organization served by the BPO. Each Client Business belongs to exactly one Organization and can contain multiple Teams.',
      },
      {
        type: 'h3',
        text: 'Fields and validation',
      },
      {
        type: 'table',
        columns: ['Field', 'Behavior'],
        rows: [
          ['Name', 'Required, trimmed, 2 to 120 characters, validated against control characters.'],
          [
            'Timezone',
            'Optional valid IANA timezone. Blank or omitted input defaults to Africa/Cairo. Values such as Europe/London are accepted when present in PostgreSQL pg_timezone_names.',
          ],
          [
            'Lifecycle state',
            'New Client Businesses are created as active. The schema permits active and archived, but no archive or restore endpoint is exposed yet.',
          ],
        ],
      },
      {
        type: 'h3',
        text: 'Permissions',
      },
      {
        type: 'p',
        text: 'Owners and Administrators can create and update Client Businesses. Other roles see only Client Businesses allowed by their active scope and cannot create or edit them.',
      },
      {
        type: 'h3',
        text: 'Available operations',
      },
      {
        type: 'list',
        items: [
          'List Client Businesses visible to the current Membership.',
          'Create a Client Business with a name and optional timezone.',
          'Read a Client Business and the Teams visible under it.',
          'Update a Client Business name and timezone.',
        ],
      },
    ],
  },
  {
    id: 'teams',
    title: 'Teams and Team Memberships',
    summary: 'Organize eligible members under a Client Business while keeping history.',
    keywords: [
      'team',
      'team membership',
      'support agent',
      'deactivate',
      'assign',
      'client business',
    ],
    blocks: [
      {
        type: 'p',
        text: 'A Team belongs to exactly one Client Business and inherits that Client Business Organization. Composite foreign keys prevent cross-Organization links.',
      },
      {
        type: 'h3',
        text: 'Who can join a Team',
      },
      {
        type: 'list',
        items: [
          'Active Support Agents can join one or more Teams in their Organization.',
          'Active Owners and Administrators may optionally join Teams.',
          'Supervisors cannot join Teams; they are assigned to Client Businesses instead.',
          'Suspended, removed, or inactive Memberships cannot be assigned.',
        ],
      },
      {
        type: 'h3',
        text: 'Managing Team Memberships',
      },
      {
        type: 'p',
        text: 'Owners and Administrators can add eligible active members to a Team and deactivate or remove a Team Membership. Deactivation records an end time and reason instead of deleting the row, preserving historical attribution.',
      },
      {
        type: 'p',
        text: 'Team Memberships can be listed per Team. Support Agents see only their assigned Teams and the Memberships within that scope; Supervisors see Teams for their assigned Client Businesses.',
      },
    ],
  },
  {
    id: 'members',
    title: 'Organization Members',
    summary: 'Review Memberships, change roles, and manage active, suspended, or removed states.',
    keywords: [
      'members',
      'memberships',
      'role change',
      'suspend',
      'reactivate',
      'remove',
      'owner',
      'administrator',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Organization Memberships connect a User Account to one BPO Organization in the current model. Each account has at most one occupying Membership, meaning an active or suspended Membership. A removed Membership releases that slot.',
      },
      {
        type: 'h3',
        text: 'Viewing Members',
      },
      {
        type: 'p',
        text: 'Owners and Administrators can open the Members page to review role, state, and update timestamps. Other roles do not receive the View Memberships permission or the related navigation route.',
      },
      {
        type: 'h3',
        text: 'Changing roles and states',
      },
      {
        type: 'list',
        items: [
          'Only Owners and Administrators can manage Member roles and states.',
          'Administrators cannot edit Owners or Administrators, cannot promote to Owner, and cannot manage Administrator Invitations.',
          'Role changes that conflict with active Team Memberships or Supervisor assignments are rejected with a scope-conflict explanation.',
          'Suspending or removing a Membership revokes the affected account sessions and reconciles dependent Team Memberships and Supervisor assignments.',
          'Reactivating is available for suspended Memberships. Removal is terminal.',
        ],
      },
      {
        type: 'callout',
        tone: 'info',
        text: 'The dashboard requires confirmation before role or state changes and explains server conflicts such as last-active-Owner or scope-conflict responses.',
      },
    ],
  },
  {
    id: 'invitations',
    title: 'Invitations',
    summary: 'Invite members with a role-specific scope, secure tokens, and a seven-day expiry.',
    keywords: [
      'invitation',
      'invite',
      'expiry',
      'resend',
      'revoke',
      'accept',
      'token',
      'owner',
      'administrator',
      'supervisor',
      'support agent',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Owners and Administrators invite new members by email. Only one pending Invitation can exist per Organization and normalized email address.',
      },
      {
        type: 'h3',
        text: 'Roles and required scope',
      },
      {
        type: 'table',
        columns: ['Invited role', 'Who can send it', 'Required scope'],
        rows: [
          ['Administrator', 'Owner only', 'No Team or Client Business scope.'],
          [
            'Supervisor',
            'Owner or Administrator',
            'At least one active Client Business; no Teams.',
          ],
          [
            'Support agent',
            'Owner or Administrator',
            'At least one active Team; no Client Businesses.',
          ],
        ],
      },
      {
        type: 'p',
        text: 'Owner Invitations are never available; Owner promotion happens through Member role management. Invitation scope rows are immutable after creation. To change scope, revoke the Invitation and create a new one.',
      },
      {
        type: 'h3',
        text: 'Token and delivery safety',
      },
      {
        type: 'list',
        items: [
          'Invitation links use a single-use 256-bit opaque token. Only a SHA-256 hash is stored in the database.',
          'The raw token exists in the email link and encrypted transactional outbox payload, never in audit metadata, APIs, or logs.',
          'Resending rotates the token and resets the expiry to seven days; the previous link stops working immediately.',
          'Invitations expire after seven days. Expired Invitations cannot be accepted or resent, but can be revoked for clarity.',
          'Revoking a pending or expired Invitation blocks preview and acceptance. Accepted Invitations cannot be revoked.',
        ],
      },
      {
        type: 'h3',
        text: 'Accepting an Invitation',
      },
      {
        type: 'p',
        text: 'The invitation page removes the token from the visible URL before previewing or accepting and shows the Organization, invited email, role, and expiry without echoing the token.',
      },
      {
        type: 'list',
        items: [
          'Existing accounts must sign in with an account whose normalized email matches the invitation.',
          'New accounts can set a password directly from the invitation page. The verified account, Membership, scope, Invitation acceptance, and audit records commit atomically.',
          'An account that already has an occupying Membership cannot accept another Invitation; the Invitation remains pending.',
          'Invalid, revoked, expired, or already accepted links show a clear explanation and a path back to sign in.',
        ],
      },
    ],
  },
  {
    id: 'supervisor-assignments',
    title: 'Supervisor assignments',
    summary: 'Assign Supervisors to Client Businesses without granting Team Membership.',
    keywords: ['supervisor', 'assignment', 'client business', 'scope', 'remove', 'team'],
    blocks: [
      {
        type: 'p',
        text: 'Supervisor access is represented by separate Supervisor-to-Client-Business assignments rather than Team Membership.',
      },
      {
        type: 'h3',
        text: 'Assignment rules',
      },
      {
        type: 'list',
        items: [
          'Only an active Membership with the Supervisor role can hold an active assignment.',
          'Only an active Client Business in the same Organization can be assigned.',
          'A Supervisor can be assigned to multiple Client Businesses in the Organization.',
          'Removing an assignment is a soft removal that preserves history for audit and attribution.',
          'An assignment does not create Team Membership or grant any customer-facing reply permission.',
        ],
      },
      {
        type: 'h3',
        text: 'Managing assignments',
      },
      {
        type: 'p',
        text: 'Owners and Administrators can assign eligible Supervisors and remove existing assignments from the Supervisor assignments page. Assignments can also be filtered by Membership or Client Business through the API.',
      },
    ],
  },
  {
    id: 'channels',
    title: 'Channel Connections',
    summary: 'Website Chat and direct Meta WhatsApp Cloud API configuration and activation.',
    keywords: [
      'channels',
      'whatsapp',
      'website chat',
      'cloud api',
      'activation',
      'origins',
      'credentials',
      'lifecycle',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Owners and Administrators create one Channel Connection per Client Business and default receiving Team. A connection moves from draft to pending verification and then active, and can be suspended, resumed, or disconnected. Credentials are encrypted at rest, never returned by the API, and removed when the connection is disconnected.',
      },
      {
        type: 'h3',
        text: 'Website Chat activation',
      },
      {
        type: 'list',
        items: [
          'Configure the widget display name, welcome message, primary color, optional logo, and at least one allowed HTTPS origin.',
          'Open the widget on an allowed origin, send a real test message, answer it from the Inbox, and resolve the test conversation.',
          'Activate Website Chat after the real test conversation is resolved.',
        ],
      },
      {
        type: 'h3',
        text: 'WhatsApp activation',
      },
      {
        type: 'list',
        items: [
          'Enter the Meta phone number ID, WhatsApp Business Account ID, and access token, then start verification with an authorized test recipient phone number.',
          'OMICX displays a single-use 10-minute activation code once. Only its hash is stored.',
          'Send the code from the authorized test recipient to the connected business number. A matching signed webhook creates a flagged Test Conversation; an eligible handler answers through the normal outbound pipeline, and only a matching delivered or read status completes activation.',
        ],
      },
      {
        type: 'callout',
        tone: 'warning',
        text: 'Production WhatsApp delivery requires explicit Meta Cloud API configuration and signed webhook setup. Local development uses a deterministic simulated provider unless WHATSAPP_PROVIDER_MODE=meta is configured.',
      },
    ],
  },
  {
    id: 'inbox',
    title: 'Inbox and conversations',
    summary: 'Team-scoped conversation lifecycle, WhatsApp reliability, and Routing Exceptions.',
    keywords: [
      'inbox',
      'conversation',
      'message',
      'assignment',
      'transfer',
      'delivery unknown',
      'retry',
      'window',
      'routing exception',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Conversations are scoped to one Client Business and Channel Connection, with one participant identity, one receiving Team, and at most one non-resolved conversation per participant and connection. Support Agents see unassigned conversations in their Teams and their own assigned and resolved history; Supervisors see assigned Client Businesses; Owners and Administrators see the Organization.',
      },
      {
        type: 'h3',
        text: 'Lifecycle and assignment',
      },
      {
        type: 'list',
        items: [
          'Claim an unassigned Team conversation, assign or hand off to an eligible Team member, return it to the Team queue, or transfer it to another Team in the same Client Business.',
          'A resolved conversation is terminal. A new qualifying inbound message starts a new conversation in the Channel Connection current default Team.',
          'Only the assigned handler can send replies or recover failed WhatsApp attempts. Owner/Administrator management scope does not bypass handler assignment for sending.',
        ],
      },
      {
        type: 'h3',
        text: 'WhatsApp outbound reliability and 24-hour window',
      },
      {
        type: 'list',
        items: [
          'Agent sends persist first, then dispatch through a FIFO per-conversation outbox. One unresolved WhatsApp attempt is active at a time.',
          'Provider acceptance is not delivery. Statuses move through sent, delivered, read, or failed; ambiguous outcomes become Delivery Unknown and are never resent automatically.',
          'A definitive failure or Delivery Unknown pauses later queued messages until the assigned handler explicitly retries as a new attempt or chooses Skip and Continue. Every recovery decision is audited.',
          'The 24-hour customer service window is derived from the original inbound customer message timestamp on the server. Agent messages, status callbacks, reactions, and other events do not reset it.',
        ],
      },
      {
        type: 'p',
        text: 'Unmatched, unsupported, cross-tenant, or disabled-channel webhooks become terminal Routing Exceptions visible to Owners and Administrators. Routing Exceptions do not support replay in this build.',
      },
    ],
  },
  {
    id: 'website-chat',
    title: 'Website Chat widget',
    summary:
      'Allowed-origin widget loading, visitor sessions, bilingual UI, and first-party storage.',
    keywords: ['widget', 'visitor', 'origin', 'iframe', 'arabic', 'rtl', 'session', 'polling'],
    blocks: [
      {
        type: 'p',
        text: 'The Website Chat widget is served by OMICX and embedded on an allowed HTTPS origin through the loader iframe. The host page supplies its exact origin; the widget rejects forged, mismatched, wildcard, or wrong-scope bridge messages.',
      },
      {
        type: 'list',
        items: [
          'Allowed origins are configured per Website Chat Channel Connection. Suspended, disconnected, draft, or otherwise inactive connections show a generic unavailable state without leaking widget configuration.',
          'Visitors receive an opaque, hashed, origin-bound token stored in host first-party storage. Expired or wrong-scope tokens are rejected and require an explicit new chat.',
          'The widget supports English and Arabic with LTR/RTL layout, polls for messages, and deliberately excludes typing indicators, read receipts, attachments, offline forms, and business-hours automation.',
        ],
      },
    ],
  },
  {
    id: 'security',
    title: 'Security and audit',
    summary: 'Defense-in-depth controls and append-only audit history implemented in the backend.',
    keywords: [
      'security',
      'audit',
      'rls',
      'tenant isolation',
      'encryption',
      'outbox',
      'rate limit',
      'hash',
      'argon2',
    ],
    blocks: [
      {
        type: 'p',
        text: 'Security controls are enforced by the API and PostgreSQL 17 rather than by the browser. The runtime database role cannot bypass row-level security or write workspace tables directly.',
      },
      {
        type: 'h3',
        text: 'Implemented controls',
      },
      {
        type: 'list',
        items: [
          'Argon2id password hashing and explicit password policy validation.',
          'Opaque tokens and sessions stored only as SHA-256 hashes.',
          'Fixed __Host- session cookie attributes and strict Origin validation for unsafe API requests.',
          'Transaction-local tenant context, row-level security, composite foreign keys, and least-privilege grants.',
          'Security-definer functions with pinned search_path, revoked PUBLIC execute, and server-derived actor context.',
          'Redis-backed rate limiting with fail-closed behavior on sensitive endpoints.',
          'Encrypted transactional email outbox using AES-256-GCM, with worker claim/retry/expiry handling.',
        ],
      },
      {
        type: 'h3',
        text: 'Audit history',
      },
      {
        type: 'p',
        text: 'Security-relevant and workspace mutations write an audit event in the same transaction as the change. The audit_events table is append-only: updates, deletes, and truncates are rejected, and the runtime role has no direct DML grant. Metadata is limited to allowlisted scalar values such as roles, states, IDs, and reason codes; tokens, passwords, hashes, and email content are never stored in audit metadata.',
      },
    ],
  },
  {
    id: 'api',
    title: 'API reference',
    summary: 'Supported API groups and links to the live OpenAPI contract.',
    keywords: ['api', 'endpoint', 'openapi', 'rest', 'health', 'contract'],
    blocks: [
      {
        type: 'p',
        text: 'All application routes use the /api/v1/ prefix. Request and response schemas are defined by the committed OpenAPI contract, and protected routes require the session cookie and strict Origin validation for unsafe methods.',
      },
      {
        type: 'table',
        columns: ['Area', 'Endpoints'],
        rows: [
          [
            'Authentication and recovery',
            'POST /api/v1/auth/register, /auth/verify-email, /auth/resend-verification, /auth/login, /auth/logout, /auth/forgot-password, /auth/reset-password; GET /api/v1/me.',
          ],
          [
            'Organizations',
            'POST /api/v1/organizations (creates the BPO Organization and initial Owner Membership).',
          ],
          [
            'Client Businesses and Teams',
            'GET/POST /api/v1/client-businesses; GET/PATCH /api/v1/client-businesses/{id}; GET/POST /api/v1/client-businesses/{id}/teams; GET /api/v1/teams; GET/PATCH /api/v1/teams/{id}.',
          ],
          [
            'Team Memberships',
            'GET/POST /api/v1/teams/{id}/memberships; POST /api/v1/team-memberships/{id}/deactivate; DELETE /api/v1/team-memberships/{id}.',
          ],
          [
            'Memberships',
            'GET /api/v1/memberships; GET/PATCH /api/v1/memberships/{id}; PATCH /api/v1/memberships/{id}/role; PATCH /api/v1/memberships/{id}/state.',
          ],
          [
            'Invitations',
            'GET/POST /api/v1/invitations; POST /api/v1/invitations/{id}/resend; POST /api/v1/invitations/{id}/revoke; POST /api/v1/invitations/preview; POST /api/v1/invitations/accept.',
          ],
          [
            'Supervisor assignments',
            'GET/POST /api/v1/supervisor-assignments; DELETE /api/v1/supervisor-assignments/{membership_id}/{client_business_id}.',
          ],
          [
            'Channels',
            'GET/POST /api/v1/channels; GET/PATCH /api/v1/channels/{id}; PUT /api/v1/channels/{id}/website-chat; PUT /api/v1/channels/{id}/whatsapp; POST /api/v1/channels/{id}/verification; POST /api/v1/channels/{id}/activate; POST /api/v1/channels/{id}/suspend; POST /api/v1/channels/{id}/resume; POST /api/v1/channels/{id}/disconnect; GET /api/v1/channels/{id}/health.',
          ],
          [
            'Conversations',
            'GET /api/v1/conversations; GET /api/v1/conversations/{id}; GET /api/v1/conversations/{id}/messages; POST /api/v1/conversations/{id}/claim; POST /api/v1/conversations/{id}/assign; POST /api/v1/conversations/{id}/return-to-queue; POST /api/v1/conversations/{id}/transfer; PATCH /api/v1/conversations/{id}/status; POST /api/v1/conversations/{id}/messages; POST /api/v1/conversations/{id}/messages/{message_id}/retry; POST /api/v1/conversations/{id}/messages/{message_id}/skip; GET /api/v1/routing-exceptions.',
          ],
          [
            'Public Website Chat and webhooks',
            'GET/POST /api/v1/public/website-chat/{public_id}/bootstrap, /session, /messages; GET/POST /api/v1/webhooks/whatsapp.',
          ],
          ['Health and contract', 'GET /health/live; GET /health/ready; GET /api/v1/openapi.json.'],
        ],
      },
      {
        type: 'callout',
        tone: 'info',
        text: 'The OpenAPI route is available from the running API. The repository also commits the contract at contracts/openapi/openapi.json and generates the dashboard TypeScript client types from it.',
      },
      {
        type: 'actions',
        actions: [
          { label: 'Open OpenAPI JSON', to: '/api/v1/openapi.json', external: true },
          { label: 'Check API readiness', to: '/health/ready', external: true },
        ],
      },
    ],
  },
  {
    id: 'scope',
    title: 'Current scope and limitations',
    summary: 'What is intentionally not implemented so expectations match the real product.',
    keywords: [
      'scope',
      'limitations',
      'roadmap',
      'whatsapp',
      'inbox',
      'analytics',
      'billing',
      'automation',
      'ai',
      'website chat',
    ],
    blocks: [
      {
        type: 'p',
        text: 'OMICX does not ship placeholder product features. The following capabilities are not implemented and are not represented as available in the dashboard or documentation.',
      },
      {
        type: 'h3',
        text: 'Deferred workspace capabilities',
      },
      {
        type: 'list',
        items: [
          'Client Business and Team archive and restore transitions. The schema records a lifecycle state, but only active records are created and no archive endpoint or UI is exposed.',
          'Multiple occupying Memberships, Organization switching, Organization transfer, platform administration, and tenant impersonation.',
          'Email address changes, account deletion or export, SSO, MFA, passkeys, password history, and notification preferences.',
          'Bulk invitations, custom invitation expiry durations, non-expiring invitations, or editing invitation scope in place.',
        ],
      },
      {
        type: 'h3',
        text: 'Out of scope for V1.0',
      },
      {
        type: 'list',
        items: [
          'Instagram, Messenger, email, SMS, voice, BSP aggregators, Embedded Signup, templates, campaigns, AI/chatbots, workflow automation, or billing.',
          'Customer portal, Visitor-to-Customer handoff, typed attachments, typing indicators, read receipts, offline forms, or business-hours automation.',
          'Routing Exception replay, round-robin assignment, analytics, cloud deployment packaging, and production application Dockerfiles.',
          'Live Meta verification, BPO pilot validation, and legal review results are external gates and are not claimed by the repository.',
        ],
      },
      {
        type: 'callout',
        tone: 'warning',
        text: 'Direct Meta WhatsApp Cloud API integration is implemented and locally tested with a deterministic provider harness; it has not been verified against a live Meta production account in this repository. Website Chat is implemented for allowed HTTPS origins and remains within the V1.0 limitations above.',
      },
    ],
  },
];

function normalizeSearchText(value: string): string {
  return value.toLocaleLowerCase().replace(/\s+/g, ' ').trim();
}

export function getDocBlockText(block: DocBlock): string {
  switch (block.type) {
    case 'p':
    case 'h3':
    case 'code':
    case 'callout':
      return block.text;
    case 'list':
      return block.items.join(' ');
    case 'table':
      return [block.columns.join(' '), ...block.rows.map((row) => row.join(' '))].join(' ');
    case 'actions':
      return block.actions.map((action) => action.label).join(' ');
  }
}

export function getDocSectionSearchText(section: DocSection): string {
  return normalizeSearchText(
    [
      section.title,
      section.summary,
      section.keywords.join(' '),
      ...section.blocks.map(getDocBlockText),
    ].join(' '),
  );
}

export function filterDocSections(query: string): DocSection[] {
  const terms = normalizeSearchText(query).split(' ').filter(Boolean);
  if (terms.length === 0) {
    return DOC_SECTIONS;
  }
  return DOC_SECTIONS.filter((section) => {
    const haystack = getDocSectionSearchText(section);
    return terms.every((term) => haystack.includes(term));
  });
}
