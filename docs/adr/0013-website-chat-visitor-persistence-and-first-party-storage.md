# Website Chat visitor persistence and first-party storage

**Status:** Proposed — V1.0 architecture decision  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

## 1. Authoritative identity lifetime

The anonymous Visitor token has a server-side sliding inactivity expiration of 30 calendar days.

This is the authoritative OMICX identity-retention rule, not a guarantee that every browser will preserve the token for 30 days.

The backend records:

- `created_at`
- `last_meaningful_activity_at`
- `expires_at`
- `revoked_at`

Meaningful Visitor interactions refresh the 30-day expiration. For V1.0, “meaningful” means opening the widget or sending a message; passive loads, Agent replies, receipts, and keepalives do not refresh it.

Browser storage availability does not override server-side expiration.

## 2. First-party storage architecture

The OMICX Website Chat iframe must not depend on third-party iframe storage for durable Visitor identity.

The Website Chat loader executes in the Client Business's top-level page context and provides a narrow first-party storage bridge.

Store the opaque Visitor token in the host website's own origin-scoped `localStorage`.

Use a key scoped to the public Website Chat Connection identifier, for example `omicx:visitor:<public_connection_id>`.

The iframe requests the token through a validated `postMessage` exchange.

The host loader must:

- Accept requests only from the expected OMICX iframe.
- Validate the exact iframe origin and `event.source`.
- Verify the expected public Channel Connection identifier.
- Return data only to the expected iframe origin.
- Use exact `postMessage` target origins.
- Never accept arbitrary origins or wildcard messaging.

The iframe must validate the parent origin against the connection's allowed origins and verify `event.source === window.parent`.

The backend independently verifies token validity and Client Business scope.

The iframe must not treat a browser-supplied token as authorization without server validation.

## 3. Loader bridge protocol

Use a small versioned protocol:

- `omicx:visitor-token:get`
- `omicx:visitor-token:set`
- `omicx:visitor-token:clear`

Each request carries a protocol version, request ID, and the public Channel Connection identifier.

The iframe sends a request and waits for a response with a short timeout, initially one second, with one retry.

If the bridge is unavailable, blocked, or times out:

- The iframe may use an in-memory token for the current page session.
- A reload creates a new Visitor.
- No durable identity is promised without the bridge.

The loader passes the top-level `window.location.origin` in the message so the iframe can validate it against the connection's allowed origins. The backend independently validates the `Origin` header; the message value is not trusted on its own.

## 4. Safari and browser privacy behavior

V1.0 must not rely on third-party cookies, third-party LocalStorage, third-party IndexedDB or unpartitioned iframe storage for Visitor continuity.

Safari/WebKit partitions third-party storage by top-level website and may make it ephemeral.

First-party storage can also be removed by browser tracking-prevention and privacy policies.

Therefore:

- The 30-day expiration is enforced server-side.
- Browser storage is best-effort persistence.
- Browser deletion may cause earlier identity loss.
- No Storage Access API permission prompt is required.
- No fingerprinting or cross-site tracking is permitted.
- No browser is promised to preserve the token for the entire 30-day period.

## 5. Origin-specific Visitor identity

Each allowed top-level Website Chat origin maintains its own anonymous Visitor token.

The same Client Business using two unrelated allowed origins must not be assumed to have the same anonymous Visitor.

A valid token in one origin does not authorize retrieval of Visitor history through another origin.

Do not automatically share or merge Visitor identities across different origins.

Authenticated Customer linking continues to use the separately approved explicit WhatsApp-assisted handoff.

## 6. Identity loss

If the browser token is unavailable, deleted, invalid or expired:

- Create a new Visitor identity.
- Do not fingerprint or infer the previous identity.
- Do not retrieve the previous Visitor's Conversation history.
- Do not merge records based on IP address, phone number or browser characteristics.

Old Visitor records and Conversations remain preserved under the existing retention policy.

An expired or unavailable token does not automatically resolve or modify an old Conversation or its Team/Agent assignment.

## 7. Multiple connections on one origin

A host page may load more than one OMICX Website Chat connection.

Each connection uses its own storage key and its own Visitor token.

The loader must not return one connection's token to another connection's iframe.

The iframe must send the public Channel Connection identifier with every bridge request, and the loader must verify it matches the iframe it is talking to.

## 8. Trust boundary

Any script running on the host origin can read the host's `localStorage`.

This is inherent to first-party storage and is accepted for V1.0.

The token is opaque, scoped to one connection and origin, and validated server-side. It contains no personal data.

The loader should keep the token in a closure rather than a global variable, but this does not protect against host-page XSS. Client sites remain responsible for their own script security.

## 9. CSP and consent

The host page's Content Security Policy must allow the OMICX loader script and the iframe origin.

Document the required directives for clients, including `script-src`, `frame-src`, and the iframe's `frame-ancestors` allowlist.

The iframe serves a dynamic `frame-ancestors` policy limited to the connection's allowed origins.

The Visitor token is strictly necessary for the chat service. Clients must cover it in their privacy notice and consent posture where required by applicable law. OMICX does not add a separate consent banner.

## 10. Testing requirements

Validate:

- Safari normal browsing.
- Safari Private Browsing.
- Safari with tracking prevention enabled.
- Browser restart and storage eviction.
- Firefox partitioned storage.
- Chrome and Edge storage behavior.
- Same-origin widget reload.
- Multiple allowed origins under one Client Business.
- Multiple OMICX connections on one origin.
- Different browser and device contexts.
- Expired server-side tokens.
- Deleted or corrupted browser tokens.
- Unauthorized `postMessage` origin attempts.
- Loader blocked by CSP or missing from the page.
- Bridge timeout and retry behavior.

## Considered Options

- **Third-party cookies or CHIPS.** Rejected: third-party cookies are blocked or partitioned by major browsers, and CHIPS is not a durable cross-browser answer.
- **Iframe-local storage only.** Rejected: it is partitioned and evictable, and the 30-day promise would be weaker.
- **First-party host-origin storage via the loader bridge.** Chosen: it uses the client's own origin and survives third-party storage restrictions.
- **Fingerprinting.** Rejected: privacy risk, unreliable, and outside the product's trust posture.

## Consequences

- The loader is no longer a trivial script tag; it owns a small storage bridge.
- Host CSP and privacy notices must account for the loader and token.
- Safari and privacy tools can still evict the token; the product promise is server-side 30 days, not guaranteed browser persistence.
- Visitor identity is origin-specific; the same person on two origins is two Visitors until a WhatsApp handoff links them to a Customer.
- The host page's scripts can read the token; this is an accepted first-party trust boundary.

## Related ADRs

- ADR-0008 — V1.0 technology stack and application architecture.
- ADR-0010 — Realtime event stream and WebSocket recovery.
