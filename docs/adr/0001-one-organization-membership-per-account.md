# One Organization Membership per User Account

V1.0 allows a User Account to hold at most one occupying Organization Membership—`active` or `suspended`—with no multi-Organization switching, no invitations to occupied emails, and no self-leave; removal releases the slot. This avoids cross-organization session, authorization, notification, and audit complexity during the pilot, and matches the single-workspace workflow of the target BPOs.

**Consequences**

- A person working with two BPOs needs separate accounts in V1.0; moving requires removal and a new invitation.
- Suspended memberships still occupy the slot, so an Owner or Administrator must remove the member before another Organization can invite them.
