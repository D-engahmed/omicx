# OMICX

The domain language for OMICX, a multi-tenant support operations platform used by BPO companies serving multiple client businesses.

## Language

**BPO Organization**:
A BPO company's top-level workspace and tenant boundary in OMICX. It owns **Client Businesses**, members, **Teams**, and configured **Channel Connections**.
_Avoid_: Organization, account, tenant

**Client Business**:
A business served by a **BPO Organization**, whose **Channels**, **Customers**, **Conversations**, and operational data are isolated from other Client Businesses. It is `active` or `archived`; an archived Client Business is a read-only historical workspace.
_Avoid_: Client, client workspace, tenant

**Customer**:
A client-scoped support contact profile owned by exactly one **Client Business**. A Customer may hold one or more verified **Channel Identities** within that Client Business.
_Avoid_: End customer, end user, contact, shared customer

**Visitor**:
An anonymous website user scoped to one **Client Business** and identified by a valid **Visitor Token**, with no verified **Customer** record unless a **Visitor Handoff** succeeds.
_Avoid_: Anonymous customer, guest, lead

**Visitor Token**:
A high-entropy anonymous continuity credential scoped to one **BPO Organization**, **Client Business**, **Website Chat** **Channel Connection**, and host-page origin. It is stored hashed server-side and held in the host page's origin-scoped first-party storage through the Website Chat loader bridge; it is not Customer authentication. The server expires it after 30 days of inactivity unless refreshed by a meaningful Visitor interaction (opening the widget or sending a message); browser storage is best-effort and may be evicted earlier.
_Avoid_: Visitor cookie, session ID, browser fingerprint

**Channel Identity**:
A verified identity on a specific **Channel** that is associated with a **Customer** or **Visitor** within one **Client Business**.
_Avoid_: Contact method, profile, handle

**Visitor Handoff**:
A single-use, WhatsApp-assisted flow that links an anonymous **Visitor** to a **Customer** in the same **Client Business**. It links history at the Customer level without merging the Website Chat and WhatsApp conversations.
_Avoid_: Merge, conversion, identity merge

**Customer Timeline**:
The permission-filtered view of **Conversations** belonging to one **Customer** within one **Client Business**, across that Customer's verified **Channel Identities**. It never grants access beyond each Conversation's own authorization rules.
_Avoid_: Global history, cross-client timeline, authorization bypass

**Channel**:
A first-party communication path configured for one **Client Business** through which **Customers** and **Visitors** exchange messages with **Conversation Handlers**. V1.0 supports only **Website Chat** and **WhatsApp**.
_Avoid_: Integration, inbox, provider

**Website Chat**:
The native OMICX embedded chat widget installed on a **Client Business**'s website.
_Avoid_: Live chat, web widget, chat plugin

**WhatsApp**:
A **Client Business**'s connection to the official WhatsApp Business Platform for exchanging messages with **Customers**.
_Avoid_: WhatsApp Business App, WhatsApp account

**WhatsApp Reply Window**:
The 24-hour period after the **Customer**'s latest qualifying inbound WhatsApp message during which an authorized **Conversation Handler** may send free-form WhatsApp text. Only another qualifying inbound WhatsApp message resets it.
_Avoid_: Session, messaging window, 24-hour window

**Qualifying Inbound Message**:
A genuine message from the conversation counterparty—a **Customer** or **Visitor**—durably received on an active **Channel Connection**, including caption-less media and unsupported-content placeholders. It excludes reactions, calls, receipts, system events, provider notices, and staff messages. It creates or appends to a **Conversation**, returns **Pending** to **Open**, and resets the **WhatsApp Reply Window** where applicable.
_Avoid_: Inbound event, customer event, message

**Owner**:
The **Organization Membership** role with ultimate authority over a **BPO Organization**, including promoting Owners and stepping down. An Owner may optionally handle conversations through **Team Membership**.
_Avoid_: Super admin, founder

**Administrator**:
The **Organization Membership** role with organization-wide operational management authority, excluding ownership changes. An Administrator may optionally handle conversations through **Team Membership**.
_Avoid_: Admin, Organization Administrator, manager

**Supervisor**:
The **Organization Membership** role with authority over assigned **Client Businesses** and every **Team** within them. A Supervisor cannot join Teams or handle conversations.
_Avoid_: Team lead, manager

**Support Agent**:
The **Organization Membership** role that handles **Customer** and **Visitor** conversations for authorized **Client Businesses** through active **Team Memberships**.
_Avoid_: Agent, user, operator, seat

**Conversation Handler**:
An active Team member authorized to handle that Team's **Conversations**: a **Support Agent**, or an **Owner** or **Administrator** holding **Team Membership**. A **Supervisor** is never a Conversation Handler.
_Avoid_: Agent, assignee, seat

**Team**:
A client-scoped operational unit owned by exactly one **Client Business**. **Channels** route conversations to a Team, and **Support Agents** and Owner/Administrator handlers gain access to a Client Business through Team membership. A Team is `active` or `archived`; an archived Team is read-only, its memberships are deactivated with archival provenance, and it cannot be hard-deleted.
_Avoid_: Queue, group, department

**Channel Connection**:
A configured **Channel** owned by exactly one **Client Business**, with exactly one default receiving **Team** inside that Client Business. Its lifecycle state is `draft`, `pending_verification`, `active`, `suspended`, or `disconnected`.
_Avoid_: Channel, integration, inbox

**Unassigned Queue**:
The non-resolved conversations in a **Team** that have no assigned **Conversation Handler**. Eligible active Team members can view and claim this queue for their own Teams.
_Avoid_: Unassigned inbox, pending queue, client queue

**Claim**:
An atomic action in which a **Conversation Handler** assigns an unassigned conversation in that **Team** to themselves.
_Avoid_: Pick, take, grab

**Agent Handoff**:
A transfer of a conversation from one **Conversation Handler** to another eligible active Conversation Handler in the same **Team**.
_Avoid_: Reassignment, escalation, transfer

**Team Transfer**:
Moving a conversation to another **Team** in the same **Client Business**. It clears the individual Conversation Handler assignment and places the conversation in the destination Team's **Unassigned Queue**.
_Avoid_: Escalation, cross-client transfer

**Return to Queue**:
Clearing a conversation's individual **Conversation Handler** assignment while keeping its **Team**, which places it in that Team's **Unassigned Queue**.
_Avoid_: Unassign, release

**Test Identity**:
A temporary WhatsApp identity created only for a **Channel Connection** activation test. It is never a **Customer** or **Visitor**, never appears in normal Customer Timelines, and is hard-purged 30 days after the activation attempt reaches a terminal outcome.
_Avoid_: Test customer, fake customer, test contact

**Channel Activation Attempt**:
A time-limited verification record binding a **Channel Connection** to a declared test-recipient number, a single-use activation code, a **Test Identity**, and a **Test Conversation**. Only a matching `delivered` or `read` status for the Agent's test reply completes activation. Minimized attempt metadata persists under normal Organization retention.
_Avoid_: Test send, setup check, onboarding ping

**Test Conversation**:
A server-classified **Conversation** created solely for a **Channel Connection** activation test, flagged in the Agent workspace and excluded from operational reporting, workload, and adoption metrics. A WhatsApp Test Conversation is text-only, owned by one **Test Identity** rather than a **Customer** or **Visitor**, and hard-purged 30 days after a terminal activation outcome.
_Avoid_: Demo chat, test ticket, sample conversation

**Routing Exception**:
A durable terminal record of an authenticated inbound event that failed a **Channel Connection**, **Client Business**, or routing eligibility gate and therefore cannot enter normal processing. It is visible to **Owners** and **Administrators** for diagnosis, never automatically replayed, and is not a **Conversation** or deferred message.
_Avoid_: Unassigned conversation, dropped webhook, error queue, retry queue, delayed message

**Conversation**:
One continuous support interaction between exactly one **Customer** or **Visitor** and one **Channel Connection** of one **Client Business**. A Conversation always belongs to one **Team**, optionally to one **Conversation Handler**, and is `open`, `pending`, or `resolved`; `resolved` is terminal. A WhatsApp activation-test **Test Conversation** is the sole exception: it is owned by a **Test Identity** and has no Customer or Visitor owner.
_Avoid_: Ticket, case, thread, chat

**Open**:
The **Conversation** status meaning active support handling is required. It is the initial status and remains until a **Conversation Handler**, **Supervisor**, **Owner**, or **Administrator** changes it.
_Avoid_: New, active

**Pending**:
The **Conversation** status meaning the **Team** is waiting for the **Customer** or **Visitor** to respond. It is set manually and returns to **Open** when the counterparty sends a new **Qualifying Inbound Message**.
_Avoid_: Waiting, on hold, snoozed

**Resolved**:
The terminal **Conversation** status meaning the support interaction is complete. A Resolved Conversation cannot be reopened; a later **Qualifying Inbound Message** starts a new **Conversation**.
_Avoid_: Closed, done, archived

**Provider Acceptance**:
The point at which Meta returns a provider message ID for an outbound WhatsApp message. It proves the provider accepted the message, not that the **Customer** received it.
_Avoid_: Sent, delivered, success

**Delivery Unknown**:
The outbound WhatsApp attempt state in which provider acceptance cannot be confirmed or ruled out. OMICX never automatically resends it; a **Conversation Handler** must explicitly choose to retry as a new attempt or stop retrying.
_Avoid_: Failed, pending, timeout

**Conversation Outbound Queue**:
The FIFO sequence of outbound messages for a **Conversation**. A leading message that fails or becomes **Delivery Unknown** pauses later messages until an authorized **Conversation Handler** retries it or chooses **Skip and Continue**.
_Avoid_: Send queue, retry queue, outbox

**Skip and Continue**:
An explicit **Conversation Handler** decision to release a paused **Conversation Outbound Queue** without changing the blocking message's `failed` or **Delivery Unknown** state.
_Avoid_: Cancel, dismiss, resend

**Audit Log**:
The read-only, append-only record of attributable administrative, configuration, conversation-operation, and delivery-recovery events in a **BPO Organization**. It excludes message bodies and credentials.
_Avoid_: Activity feed, application log, event log

**User Account**:
An individual's OMICX login identity, authenticated by email and password. In V1.0, a User Account can hold at most one occupying **Organization Membership**—`active` or `suspended`; only `removed` releases the slot.
_Avoid_: User, member, login, profile

**Organization Membership**:
A person's single membership in one **BPO Organization** in V1.0, created either atomically with Organization creation as the initial **Owner**, or when an **Invitation** is accepted. It carries exactly one Organization role—**Owner**, **Administrator**, **Supervisor**, or **Support Agent**—and is `active`, `suspended`, or `removed`. Organization Membership alone does not grant access to a **Client Business**.
_Avoid_: Account, user profile, multi-org membership, pending membership

**Invitation**:
A separate, single-use, seven-day offer sent to an email address to establish an **Organization Membership** with a specified role and any required scoped assignments. It is `pending`, `accepted`, `expired`, or `revoked`, and never grants access by itself.
_Avoid_: Invite link, seat, onboarding request, pending membership

**Email Change Request**:
A single-use, 30-minute verification request binding a **User Account** to a proposed new primary email address. The old email remains canonical until the new address is verified; completion revokes all sessions and never creates, releases, or alters an **Organization Membership**.
_Avoid_: Email update, account merge, invitation migration

**Team Membership**:
An association between a **Team** and a **Support Agent**—or an **Owner** or **Administrator** acting as a **Conversation Handler**—that permits handling that Team's conversations. A **Supervisor** cannot hold one.
_Avoid_: Team assignment, seat

**Client Supervisor Assignment**:
An assignment that grants a **Supervisor** authority over one **Client Business** and every **Team** within it, including Teams created later.
_Avoid_: Supervisor team, client access

**Notification**:
A persisted, recipient-specific in-app record of an operational event, owned by one **Organization Membership** and marked read or unread. It carries no message content and grants no access.
_Avoid_: Alert, email, toast

**Realtime Event**:
A durable, recipient-specific synchronization record that tells an authenticated client that an authorized entity changed. It carries identifiers and versions, not message bodies, and is replayed by cursor after reconnect. It is not a **Notification** and not an **Audit Log** entry.
_Avoid_: Push notification, WebSocket message, event log

**Emergency Security Suspension**:
An **Owner**-only emergency action that immediately suspends an active **Organization Membership**, revokes its access, and returns all individually assigned **Open** or **Pending** **Conversations** to their Teams' **Unassigned Queues**. It requires re-authentication and written reason/incident reference and writes a protected **Audit Log** record.
_Avoid_: Force unassign, kill switch, admin suspension
