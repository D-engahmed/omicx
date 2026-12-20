# User account email change

**Status:** Proposed — V1.0 product and security decision  
**Scope:** OMICX V1.0  
**Decision date:** 20 December 2026

## 1. Scope

V1.0 supports authenticated users changing their primary User Account email address.

Email change is an individual account-security operation.

Only the authenticated User Account owner may initiate the change.

Owners, Administrators, Supervisors and Support Agents cannot directly change another member's login email address through Organization administration.

## 2. Authorization

The user must:

- Have an existing verified User Account.
- Be authenticated.
- Reauthenticate with their current password.
- Pass applicable authentication rate limits and security checks.

Users whose Organization Membership is suspended cannot perform email changes until their membership is reactivated.

## 3. Email change request

The user enters a new email address.

The backend:

1. Normalizes the proposed address using the platform's email normalization rules.
2. Checks global uniqueness against existing User Accounts.
3. Rejects an address already assigned to another account.
4. Creates a pending email-change request.
5. Generates a cryptographically random, single-use verification token.
6. Stores only its secure hash.
7. Sends the verification link to the proposed email address.

The previous email remains the canonical account email until the change is successfully verified and committed.

The verification token:

- Is bound to the User Account and proposed normalized email.
- Expires after 30 minutes.
- Is single-use.
- Is invalidated when a newer email-change request is created.
- Must not be written to logs or Audit Log records.

## 4. Enumeration resistance

The request response must not reveal whether an address is already registered.

Return a generic response such as: “If the address is available, a verification email has been sent.”

The user discovers the outcome through the verification email, not through a different error message for an occupied address.

Rate-limit requests and verification attempts per account and per source.

## 5. Verification and atomic update

When the user follows the verification link:

1. Validate the token.
2. Confirm the pending request has not expired or been consumed.
3. Recheck that the proposed email remains globally unique.
4. Update the User Account's primary email.
5. Set the account's email verification state to verified.
6. Mark the email-change request completed.
7. Revoke all existing sessions.
8. Write the account-security event.
9. Commit the operation atomically.

The User Account must never temporarily exist in a state where the old email has been removed but the new email is not verified.

The user must authenticate again using the new email.

## 6. Notifications

After successful change:

- Send a security notification to the previous email address.
- Send a confirmation notification to the new email address.

Neither notification contains the verification token or password.

The previous address notification informs the recipient that an email change occurred and provides an appropriate security-support contact.

It does not provide an automatic one-click reversal mechanism.

## 7. Account and membership integrity

Changing the primary email must not:

- Create a new User Account.
- Create a new Organization Membership.
- Release an existing membership slot.
- Alter the Organization Membership ID.
- Change the Organization role.
- Change Team Memberships.
- Change Supervisor Client assignments.
- Reassign Conversations.
- Change ownership or historical audit references.

All memberships and historical records remain associated with the original stable User Account and Membership identifiers.

The global one-membership rule remains keyed to User Account, not email.

## 8. Invitations

Pending Invitations remain bound to their original normalized invited email address.

An email change does not silently rewrite pending invitation recipients.

If the invitation's invited email no longer matches the authenticated account's primary email:

- Acceptance is rejected.
- The inviter must revoke the old Invitation.
- The inviter must send a new Invitation to the updated address.

All existing role, scope, invitation-expiry and single-use acceptance rules remain authoritative.

## 9. Audit visibility

Email change is an account-security event.

- The User Account owner can see the full event in account security history.
- If the user holds an Organization Membership, the Organization Audit Log records a minimized entry: the fact of the change, the actor, and the timestamp. It does not expose the full old and new addresses to Owners or Administrators.
- Verification tokens, codes, and hashes never appear in any audit record.

The exact audit schema is defined with the Audit Log implementation.

## 10. Security and auditing

Rate-limit email-change requests and verification attempts.

Record:

- Requesting User Account and Membership identifiers.
- Verification outcome.
- Change completion timestamp.
- Session revocation result.
- Correlation ID.

Do not expose verification tokens or unnecessary personal data in logs.

A failed or expired request must leave the original account email unchanged.

## 11. Explicit exclusions

V1.0 does not support:

- Secondary email addresses.
- Multiple login addresses.
- Email aliases.
- Administrator-initiated email changes.
- Cross-account merging.
- Automatic invitation migration.
- Automatic account recovery based solely on a previous email address.

## Considered Options

- **No self-service email change.** Rejected: users change employers and mailboxes; forcing support intervention creates a security and operational burden.
- **Administrator-initiated change.** Rejected: it gives Organization administrators control over a person's login identity.
- **Verification link sent to the old address only.** Rejected: a compromised old mailbox would control the change.
- **Reauthentication plus new-address verification.** Chosen: it proves both account possession and control of the new mailbox.

## Consequences

- A successful change logs the user out everywhere and requires a fresh login with the new address.
- Pending invitations are not migrated; the inviter must re-invite.
- Support must handle users who lose access to both the old and new mailboxes through the documented recovery process.
- The Organization Audit Log keeps a minimized record without exposing personal email addresses.

## Related ADRs

- ADR-0001 — One Organization Membership per User Account.
- ADR-0008 — V1.0 technology stack and application architecture.
