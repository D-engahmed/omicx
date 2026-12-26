# Step 04 Security Audit, Remediation Ledger, and Threat Model

Audit date: 2026-12-25. Scope: `main` at `6386c81bc0a469a4a8410597c1141822b76f1113` plus the Step 04 branch diff through PR #4 fix commit `dfbf8d8dfe0beb65ba254ea87d0d71edde65aa64` (`feat/step-04-channels-conversation-core`), including the forward-only outbound-claim concurrency fix in migration `0013`. The review covered the Step 01-03 baseline controls as they interact with Step 04 and the new Rust/PostgreSQL/React code.

## Prioritized audit report

### Open findings

No confirmed **Critical**, **High**, or **Medium** security vulnerability remains open in the Step 04 diff after remediation. No code-quality observation is labeled a vulnerability below. Items that could not be verified locally are listed separately as suspected/external-gate items rather than confirmed defects.

### Confirmed findings remediated on this branch

| ID | Severity | Area | Current evidence / exact location | Reproduction observed before fix | Impact | Remediation / status |
| --- | --- | --- | --- | --- | --- | --- |
| SEC-04-01 | Medium (authorization-boundary correctness / availability) | Conversation handoff and transfer response under RLS | `backend/apps/api/src/conversations/handlers.rs:477`, `:822-874`, `:930-982`; regression test `backend/apps/api/tests/step04.rs:2312-2364` | Authorized assigned Support Agent handoff returned HTTP 404 after the mutation because the post-mutation RLS read no longer exposed the reassigned row. | A legitimate authorized handoff/transfer appeared to fail and was retried or abandoned, creating operational confusion without weakening tenant isolation. | **Fixed.** Handlers load a pre-mutation snapshot and construct the response from the trusted security-definer mutation row via `conversation_after_mutation`; unauthorized callers still fail authorization. Regression test passes. |
| SEC-04-02 | Medium (least-privilege visibility / operational authorization parity) | Transferable Team discovery and assigned-handler controls | `backend/migrations/0011_step04_conversation_functions.sql:1020-1032`; `backend/apps/api/src/conversations/handlers.rs:560-578`, `:940-952`; `frontend/apps/dashboard/src/pages/channels-inbox.tsx:978-982`, `:1118-1126`; test `backend/apps/api/tests/step04.rs:2270-2290`, `:2312-2364` | An assigned Support Agent could be authorized to transfer to another Team in the same Client Business, but the generic Team list endpoint is RLS-limited to the agent's own Teams; the dashboard also hid management controls for Support Agents. | The PRD-authorized same-Client-Business Team transfer was unusable for Support Agents unless they could see destination Team names, while broadening the generic Team list would have weakened Step 03 RLS visibility. | **Fixed.** Added security-definer `conversation_transferable_teams`, callable only when the caller can already read the conversation and returning only active Teams in the same Client Business excluding the current Team. Conversation detail exposes this list; UI permits assigned handlers to perform handoff/return/transfer. Regression test asserts the assigned agent sees the same-Client-Business destination Team but not the current Team or cross-Client-Business Team. Generic `teams` RLS is unchanged. |
| SEC-04-03 | Low (one-time secret lifecycle / UI state) | WhatsApp activation code display across channel reloads | `frontend/apps/dashboard/src/pages/channels-inbox.tsx:172-181`, `:776-780`; dashboard UI test `frontend/apps/dashboard/src/channels-inbox.test.tsx` | `ChannelCard` was keyed by `channel.id + channel.updated_at`, so a parent reload remounted the card and discarded the one-time activation code/form state. | The Owner/Administrator could lose the single-use code before delivering it to the test recipient, encouraging repeated code issuance; no code exposure to unauthorized users was found. | **Fixed.** Card keyed by stable `channel.id`, fields synchronized on prop update, code cleared on explicit disconnect. |
| SEC-04-04 | Low (test isolation, not a product vulnerability) | Parallel Step 04 integration tests sharing the global provider outbox | `backend/apps/api/tests/step04.rs:34`, `:749-750`, `:1222`, `:1665`, `:2141` | Running the full workspace suite in parallel allowed Step 04 tests to claim each other's globally queued WhatsApp outbound rows, producing false failures/count mismatches. | Test reliability risk; could mask real regressions or cause flaky CI. No production runtime impact. | **Fixed test-only.** Added a process-local async mutex serializing Step 04 tests and a bounded timeout on the concurrent-worker barrier; full `cargo test --workspace` now passes on fresh PostgreSQL databases. |

### Suspected / residual items and unverified external gates

| ID | Status | Location / evidence | Why not confirmed or closed | Required follow-up / mitigation |
| --- | --- | --- | --- | --- |
| RES-04-01 | Suspected external integration risk | `backend/apps/api/src/channels/meta.rs:203-289`, `:295-319`; `backend/apps/worker/src/lib.rs` provider selection | No live Meta Cloud API account, live phone number, or public HTTPS webhook endpoint was used. Provider response shapes and Graph API version `v23.0` may drift in production. | Before production launch, run an authorized live Meta verification with a test number: handshake, signed inbound, outbound acceptance, delivered/read callbacks, error payloads, and disconnect. The adapter uses conservative classification (5xx/timeout/malformed success → Delivery Unknown, redirects disabled, response body capped at 64 KiB). |
| RES-04-02 | Suspected browser integration risk | `frontend/apps/widget/public/omicx-chat-loader.js:99-140`; `frontend/apps/widget/src/bridge.ts:57-67` | Bridge logic and widget behavior are covered by Vitest/jsdom, but the actual cross-origin iframe loader was not exercised in a real browser/site in this environment. | Add a browser-level smoke/E2E check on an allowed HTTPS origin (and verify rejected origins/forged `postMessage`) before pilot deployment. |
| RES-04-03 | Documented limitation | `backend/apps/api/src/channels/handlers.rs:821-908` (`public_widget_bootstrap`), website visitor token flow | Any XSS on the embedding host origin can read that origin's first-party visitor token, which is inherent to ADR-0013 first-party storage. The bridge rejects forged source/origin/protocol/token shapes but cannot protect a compromised host page. | Host sites must maintain their own XSS controls; documented in the threat model and local-development security guidance. No cross-origin wildcard token response is accepted. |
| RES-04-04 | Documented limitation | `backend/apps/api/src/channels/handlers.rs` channel health; `docs/architecture/step-04-channels-conversation-core.md` | Health reflects local lifecycle/configuration/credential readiness, not a live Meta Graph API probe. | Treat health as local readiness only; live provider capacity/token revocation is verified by operational monitoring and live Meta checks. |
| RES-04-05 | Documented limitation | `.env.example`, `backend/crates/omicx-runtime/src/config.rs:590-708` | One active channel-credential key ID is supported; rotation needs drain/re-encryption and backup retention. Production startup rejects missing explicit key/secret values and rejects `WHATSAPP_PROVIDER_MODE=simulated`. | Document key rotation runbook; do not log/commit production key material. |
| RES-04-06 | Documented limitation | `backend/apps/api/src/conversations/handlers.rs` Routing Exceptions; RLS migration `0009` | Unscoped Routing Exceptions (`organization_id IS NULL`) are hidden from tenant users and are operational-only/purge-eligible; tenant-scoped exceptions are visible to Owner/Administrator without replay controls. | Keep operational access behind deployment/operator controls; no tenant replay path exists in V1.0. |
| RES-04-07 | External gate, not a code finding | Repository-level | Live Meta verification, BPO validation (interviews/pilots/pricing), legal review, remote CI, and GitHub branch protection status are outside local code execution. | Record remote CI/PR status after push; do not claim any external gate passed until independently verified. |

### Audit methodology and baseline checks

- Re-read `README.md`, `docs/PRD.md`, `docs/GLOSSARY.md`, all `docs/adr/*`, architecture/security/development/design docs, manifests, migrations, and tests.
- Checked runtime role grants and RLS: `omicx_app` remains `NOBYPASSRLS`; Step 04 tables revoke direct runtime DML; security-definer functions pin `search_path = pg_catalog, public`; internal helper execute grants are revoked from `PUBLIC`/`omicx_app`.
- Checked state-changing functions for server-derived actor context (`app_current_user_id()` / active membership), role checks, Organization/Client Business/Team scope, and server-derived audit metadata.
- Checked public unauthenticated routes: origin/HMAC validation, route-specific body limits, rate limits before malformed body rejection, token hashing, generic unavailable state without config leakage, and no raw credentials in responses/logs.
- Checked webhook ingestion for constant-time HMAC verification over raw bytes, strict payload parsing, durable dedupe before acknowledgement, tenant resolution from stored connection config, terminal Routing Exceptions, and duplicate/out-of-order behavior.
- Checked outbound reliability invariants: persist-before-send, FIFO per conversation, one unresolved WhatsApp attempt, no automatic resend for ambiguous outcomes, retry-as-new-attempt, Skip and Continue queue release, audit on recovery decisions, lease > request timeout, simulated provider forbidden in production, and concurrent-worker claim recheck with message-row locking (`0013`).
- Checked frontend permission-aware actions, explicit confirmations for retry/resolve/disconnect, Arabic/English RTL/LTR widget, reduced-motion CSS, and bridge validation.

## Threat model

### Assets

- Organization secrets: channel access tokens, `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN`, channel encryption key, email encryption key, session tokens, visitor tokens, activation codes.
- Tenant data: Client Businesses, Teams, Customers/Visitors, Conversations, Messages, delivery metadata, audit events, Routing Exceptions.
- Operational integrity: provider outbound queue, activation state, 24-hour window computation, conversation assignment/visibility.

### Actors and trust boundaries

| Actor / boundary | Capability | Primary controls |
| --- | --- | --- |
| Anonymous internet visitor / host website | Can call public Website Chat bootstrap/session/send and load iframe on allowed origin | Exact allowed-origin equality, `public_id` lookup, hashed 256-bit visitor token with 30-day expiry refreshed only on session/send, route-specific body limits, Redis rate limits, generic unavailable state, strict bridge `postMessage` validation, no config leak when suspended/inactive. |
| Meta WhatsApp platform / webhook sender | Sends signed webhook POSTs and verify GET | Constant-time `X-Hub-Signature-256` over raw body with app secret, verify-token handshake, raw body size cap, strict parsing, durable dedupe before ack, stored connection `phone_number_id` tenant resolution, terminal Routing Exceptions. Forged/unsigned requests are rejected 401. |
| Support Agent | Reads Team queue/own conversations; can claim, reply when assigned, hand off/return/transfer, retry/skip own failed messages | Server-side membership/role/Team scope + RLS; assigned-handler requirement for send; eligible handler validation; transfer function limited to same Client Business active Teams; UI hides unavailable actions; recovery decisions audited. |
| Supervisor | Assigned Client Business visibility; management actions where allowed; cannot send without handler assignment | RLS via active Supervisor assignment; server checks on every mutation; no Team Membership or send override. |
| Owner / Administrator | Manage channels/credentials/lifecycle and conversations; cannot send unless assigned and a Team member | `ManageChannels`/`ViewRoutingExceptions` permissions + SQL role checks; credentials never returned; one-time activation code only in response to manager; audit events; no impersonation. |
| Worker process | Claims outbound intents, calls provider, reaps leases, processes maintenance/purge | Runtime DB role with narrow execute grants; encrypted credentials decrypted only in worker memory; lease/reclaim invariants; production requires Meta mode and explicit secrets; ambiguous outcomes never auto-resent. |
| Database compromise / SQL injection | N/A as trust boundary inside deployment | Parameterized SQLx queries, `deny_unknown_fields` DTOs, validation, security-definer `search_path`, composite FKs, RLS, narrow grants, append-only audit triggers. |

### Key abuse cases and mitigations

1. **Forged webhook / cross-tenant routing**: invalid HMAC rejected before parsing; valid events resolve only through stored connection `phone_number_id`; unknown/unmatched/suspended/invalid-Team events become terminal Routing Exceptions; duplicates dedupe before ack.
2. **Website Chat origin spoofing / forged bridge**: bootstrap/session/messages reject unlisted origins; suspended/disconnected/draft/archived states return generic unavailable with no widget config; bridge accepts token response only from exact parent source and exact host origin/protocol/public ID/request ID with 43-char token shape; wildcard/mismatched/forged messages are ignored.
3. **Stolen/expired visitor token**: token stored only hashed server-side, bound to origin/scope/connection, 30-day expiry, wrong-origin/wrong-scope/expired rejected; polling does not extend expiry; explicit new chat only.
4. **Credential disclosure**: channel credentials encrypted with AES-256-GCM and channel-bound AAD; never returned in API DTOs, audit metadata, or logs; disconnect deletes credentials; production secrets required explicitly and Debug redacts config.
5. **Duplicate or ambiguous WhatsApp sends**: persist-first FIFO queue; provider acceptance ≠ delivery; Delivery Unknown on ambiguous outcomes; no auto-resend; explicit assigned-handler retry (new attempt) or Skip and Continue; lease must exceed request timeout; simultaneous workers/restart tests cover idempotency and queue blocking; `outbound_claim_next` locks the candidate conversation and message rows so a stale READ COMMITTED snapshot rechecks the updated message and does not lose the next eligible conversation to another worker.
6. **Window manipulation**: 24-hour window derived from original inbound customer timestamp; agent messages/status/read/reaction/system/Website Chat events cannot reset it.
7. **RLS visibility loss after authorized handoff**: response construction uses pre-mutation snapshot + trusted mutation row, never broadening read policy to other users; unauthorized callers still get authorization errors/404 per endpoint.
8. **Test content retention**: activation-test messages hard-purged 30 days after terminal outcome; minimized/redacted terminal metadata retained; test visitors from older/cancelled tests revoked/rejected rather than reused.

### Known security-relevant limitations

- No live Meta verification, no WAF/edge DDoS control in repository scope, no production Dockerfiles/deployment packaging.
- First-party visitor token storage inherits host-origin XSS risk (ADR-0013).
- Single active encryption key ID per secret type.
- Routing Exceptions are terminal and cannot be replayed.
- Staff dashboard is English-only; widget is English/Arabic.
- V1.0 intentionally excludes attachment malware scanning because attachments are not implemented.
