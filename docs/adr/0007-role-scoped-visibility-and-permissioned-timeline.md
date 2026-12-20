# Role-scoped visibility with a permission-filtered Customer Timeline

Each Organization Membership carries exactly one role in V1.0. Owners and Administrators operate organization-wide and may join a Team only to handle conversations; Supervisors are scoped to assigned Client Businesses and never handle conversations; Support Agents reach Client Businesses only through active Team Memberships. The Customer Timeline aggregates Conversations only within the viewer's existing permissions, so accessing a Customer's history never becomes an authorization bypass.

**Considered Options:** A combined Supervisor/Agent role, a client-wide Timeline visible to any Agent handling that Customer, or custom per-user roles. Each weakens the separation between supervision and handling or creates indirect access paths to conversations outside the viewer's scope.

**Consequences**

- A person who must both supervise and handle conversations needs an Owner or Administrator role plus Team Membership, not a dual Supervisor role.
- Removing Team or role access with active assignments is blocked until the affected Conversations are explicitly handed off, transferred, or returned to queue; no automatic reassignment occurs.
- An Agent may not see another Team's history for the same Customer, even from the Customer Timeline, unless independently authorized.
