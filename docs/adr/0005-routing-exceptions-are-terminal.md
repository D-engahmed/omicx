# Routing Exceptions are terminal diagnostics, not deferred messages

An authenticated inbound event that fails a Channel, Client Business, or routing gate becomes a durable terminal Routing Exception, not a Conversation or queued message. Routing Exceptions are visible to Owners and Administrators with sanitized diagnostics, never replay automatically, and have no in-product replay action; fixing configuration or reactivating a Channel affects only future eligible events. Replaying hours-old events would create Conversations after ownership and support context changed, so missed inbound during suspension is intentionally visible but non-recoverable through normal processing.

**Considered Options:** Queue and automatically replay exceptions after recovery, or provide an Administrator Replay button. Both would make Channel suspension and routing repair behave like delayed delivery, which V1.0 does not promise.

**Consequences**

- Messages sent while a Channel Connection is suspended or disconnected are not imported later when it becomes Active.
- Raw exception payloads purge after 30 days, retaining non-identifying metadata.
- Emergency platform reprocessing requires a separate written, audited incident procedure, never a routine product control.
