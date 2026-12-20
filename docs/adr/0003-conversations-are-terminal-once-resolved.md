# Conversations are channel-scoped and never reopen

A Conversation pairs one Customer or Visitor with one Channel Connection, and at most one non-resolved Conversation may exist for that pair. Once Resolved, a Conversation is terminal; a later qualifying inbound message starts a new Conversation in the Channel Connection's current default Team with no inherited conversation-handler assignment. This avoids stale ownership and reporting state, while cross-channel continuity remains in the permission-filtered Customer Timeline.

**Considered Options:** Reopening the old Conversation, merging new messages into it, or moving old Conversations to the current Team. These would corrupt reporting periods, silently reassign open work, and blur which Team owns a new request.

**Consequences**

- Returning Customers generate new Conversations and new operational counts rather than continuing an old thread.
- Website Chat and WhatsApp Conversations for the same Customer stay distinct and are never merged.
