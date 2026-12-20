# WhatsApp Delivery Unknown and per-Conversation FIFO outbound

Each Conversation uses a persistent FIFO Conversation Outbound Queue with one unresolved WhatsApp attempt at a time. An ambiguous send becomes **Delivery Unknown**, is never automatically resent, pauses later queued messages, and requires a Conversation Handler to retry it as a new attempt with a duplicate warning or choose **Skip and Continue**. Because Meta does not provide an end-to-end idempotency contract for ambiguous send timeouts, this chooses visible failure and possible duplicate risk over silent message loss or reordering.

**Considered Options:** Blind automatic retry on timeout, parallel fire-and-forget sends, or treating Provider Acceptance as delivery. All three hide failures or create silent duplicates or ordering violations.

**Consequences**

- Agents see paused queues and must make an explicit recovery decision.
- Provider Acceptance proves acceptance, not Customer delivery; First Response Time counts only `sent`, `delivered`, or `read` statuses for WhatsApp.
- No exactly-once delivery guarantee is claimed.
