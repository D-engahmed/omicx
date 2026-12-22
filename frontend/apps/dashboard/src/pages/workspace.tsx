import {
  type AcceptInvitationResponse,
  type ClientBusinessResponse,
  type CreateInvitationRequest,
  type InvitationResponse,
  type MembershipResponse,
  MembershipRole,
  MembershipState,
  Permission,
  type SupervisorAssignmentResponse,
  type TeamMembershipResponse,
  type TeamResponse,
} from '@omicx/api-client';
import type { FormEvent } from 'react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Link, useNavigate, useParams } from 'react-router';
import {
  ApiClientError,
  acceptInvitation,
  assignSupervisor,
  assignTeamMembership,
  createClientBusiness,
  createInvitation,
  createTeam,
  deactivateTeamMembership,
  getClientBusiness,
  getTeam,
  listClientBusinesses,
  listInvitations,
  listMemberships,
  listSupervisorAssignments,
  listTeamMemberships,
  listTeams,
  previewInvitation,
  removeSupervisorAssignment,
  resendInvitation,
  revokeInvitation,
  updateClientBusiness,
  updateMembershipRole,
  updateMembershipState,
  updateTeam,
} from '../api';
import { useAuth } from '../auth';
import { AuthCard, FieldError, FormError, LoadingScreen, Notice } from '../components';
import { SessionRecovery } from '../layout';
import {
  describeError,
  validateEmail,
  validateOrganizationName,
  validatePassword,
} from '../validation';
import { useUrlToken } from './auth';

export const roleLabels: Record<MembershipRole, string> = {
  owner: 'Owner',
  administrator: 'Administrator',
  supervisor: 'Supervisor',
  support_agent: 'Support agent',
};

export const stateLabels: Record<MembershipState, string> = {
  active: 'Active',
  suspended: 'Suspended',
  removed: 'Removed',
};

export function describeWorkspaceError(error: unknown): string {
  if (error instanceof ApiClientError) {
    switch (error.code) {
      case 'invitation_expired':
        return 'This invitation has expired. Ask an Owner or Administrator to send a new one.';
      case 'invitation_revoked':
        return 'This invitation has been revoked. Ask an Owner or Administrator for a new invitation.';
      case 'invitation_already_accepted':
        return 'This invitation has already been accepted. Sign in to continue.';
      case 'invitation_email_mismatch':
        return 'This invitation belongs to a different email address. Sign in with the invited account.';
      case 'existing_account_requires_login':
        return 'An account already exists for this email. Sign in to accept the invitation.';
      case 'invalid_token':
        return 'This invitation link is invalid. Check that you opened the complete link.';
      case 'last_active_owner':
        return 'The Organization must keep at least one active Owner.';
      case 'scope_conflict':
        return 'Remove active Team Memberships or Supervisor assignments before changing this role.';
      case 'supervisor_cannot_join_team':
        return 'Supervisors cannot join Teams. Assign a Client Business instead.';
      case 'invitation_pending_exists':
        return 'A pending invitation already exists for this email. Resend or revoke it instead.';
      case 'invitation_email_occupied':
        return 'This email already has an occupying Organization Membership.';
      case 'organization_exists':
        return 'This account already has an occupying Organization Membership.';
      case 'team_membership_exists':
        return 'This member already belongs to the Team.';
      case 'supervisor_assignment_exists':
        return 'This Supervisor is already assigned to that Client Business.';
      case 'membership_not_active':
        return 'This Membership is not active.';
      case 'team_inactive':
      case 'client_business_inactive':
        return 'The selected Team or Client Business is not active.';
      case 'invitation_not_resendable':
        return 'This invitation can no longer be resent.';
      case 'membership_removed_terminal':
        return 'A removed Membership cannot be reactivated.';
      case 'forbidden':
      case 'active_membership_required':
        return 'You do not have permission to perform this action.';
      case 'validation_error':
        return error.message;
      default:
        return describeError(error, 'The request could not be completed. Please try again.');
    }
  }
  return 'The request could not be completed. Please try again.';
}

function PageHeader({
  eyebrow,
  title,
  description,
}: {
  eyebrow: string;
  title: string;
  description: string;
}) {
  return (
    <header className="workspace-page-header">
      <p className="eyebrow">{eyebrow}</p>
      <h1>{title}</h1>
      <p className="lede">{description}</p>
    </header>
  );
}

function ErrorNotice({ message, onRetry }: { message: string | null; onRetry?: () => void }) {
  if (message === null) {
    return null;
  }
  return (
    <div className="notice notice-warning" role="alert">
      <span>{message}</span>
      {onRetry ? (
        <button className="button button-secondary" type="button" onClick={onRetry}>
          Retry
        </button>
      ) : null}
    </div>
  );
}

function EmptyState({ children }: { children: string }) {
  return <p className="empty-state">{children}</p>;
}

function useReloadable(loader: () => Promise<void>, deps: unknown[]) {
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;
  const dependenciesKey = JSON.stringify(deps);

  useEffect(() => {
    void dependenciesKey;
    void reloadKey;
    let active = true;
    setLoading(true);
    setError(null);
    void loaderRef
      .current()
      .catch((caught: unknown) => {
        if (active) setError(describeWorkspaceError(caught));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [dependenciesKey, reloadKey]);

  const reload = useCallback(() => setReloadKey((key) => key + 1), []);
  return { loading, error, reload, setError };
}

function usePermission(permission: Permission): boolean {
  const { state } = useAuth();
  return state.permissions.includes(permission);
}

export function ClientBusinessesPage() {
  const [items, setItems] = useState<ClientBusinessResponse[]>([]);
  const [name, setName] = useState('');
  const [timezone, setTimezone] = useState('Africa/Cairo');
  const [formError, setFormError] = useState<string | null>(null);
  const [fieldError, setFieldError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const canManage = usePermission(Permission.ManageClientBusinesses);
  const load = useCallback(async () => {
    setItems(await listClientBusinesses());
  }, []);
  const { loading, error, reload } = useReloadable(load, []);

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    const nextNameError = validateOrganizationName(name);
    setFieldError(nextNameError);
    if (nextNameError !== null) return;
    setSubmitting(true);
    try {
      await createClientBusiness({ name: name.trim(), timezone: timezone.trim() || undefined });
      setName('');
      setTimezone('Africa/Cairo');
      reload();
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Workspace"
        title="Client Businesses"
        description="The client organizations your BPO serves. Each Team belongs to exactly one Client Business."
      />
      {canManage ? (
        <section className="card workspace-panel" aria-labelledby="create-client-title">
          <h2 id="create-client-title">Create Client Business</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleCreate(event)}
            noValidate
          >
            <FormError message={formError} />
            <div className="field">
              <label htmlFor="client-name">Client Business name</label>
              <input
                id="client-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                maxLength={120}
                disabled={submitting}
                aria-invalid={fieldError !== null}
              />
              <FieldError message={fieldError} />
            </div>
            <div className="field">
              <label htmlFor="client-timezone">IANA timezone</label>
              <input
                id="client-timezone"
                value={timezone}
                onChange={(event) => setTimezone(event.target.value)}
                disabled={submitting}
              />
              <small>
                Defaults to Africa/Cairo. Use a valid IANA timezone such as Europe/London.
              </small>
            </div>
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Creating…' : 'Create Client Business'}
            </button>
          </form>
        </section>
      ) : null}
      <section className="workspace-list" aria-label="Client Businesses">
        {loading ? <LoadingScreen message="Loading Client Businesses…" /> : null}
        <ErrorNotice message={error} onRetry={reload} />
        {!loading && error === null && items.length === 0 ? (
          <EmptyState>No Client Businesses are visible to your membership.</EmptyState>
        ) : null}
        {items.map((item) => (
          <article className="card workspace-row" key={item.id}>
            <div>
              <h2>
                <Link to={`/workspace/client-businesses/${item.id}`}>{item.name}</Link>
              </h2>
              <p className="muted">
                {item.timezone} · {item.lifecycle_state} · ID <code>{item.id}</code>
              </p>
            </div>
            <span className="value-pill">{item.lifecycle_state}</span>
          </article>
        ))}
      </section>
    </div>
  );
}

export function ClientBusinessDetailPage() {
  const { clientBusinessId = '' } = useParams();
  const [item, setItem] = useState<ClientBusinessResponse | null>(null);
  const [teams, setTeams] = useState<TeamResponse[]>([]);
  const [name, setName] = useState('');
  const [timezone, setTimezone] = useState('Africa/Cairo');
  const [formError, setFormError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const canManage = usePermission(Permission.ManageClientBusinesses);
  const load = useCallback(async () => {
    const [business, teamList] = await Promise.all([
      getClientBusiness(clientBusinessId),
      listTeams(clientBusinessId),
    ]);
    setItem(business);
    setTeams(teamList);
    setName(business.name);
    setTimezone(business.timezone);
  }, [clientBusinessId]);
  const { loading, error, reload } = useReloadable(load, [clientBusinessId]);

  async function handleUpdate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    setSaved(false);
    const nameError = validateOrganizationName(name);
    if (nameError !== null) {
      setFormError(nameError);
      return;
    }
    setSubmitting(true);
    try {
      const updated = await updateClientBusiness(clientBusinessId, {
        name: name.trim(),
        timezone: timezone.trim(),
      });
      setItem(updated);
      setSaved(true);
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  if (loading && item === null) {
    return <LoadingScreen message="Loading Client Business…" />;
  }
  if (error !== null && item === null) {
    return (
      <div className="workspace-page">
        <ErrorNotice message={error} onRetry={reload} />
        <Link to="/workspace/client-businesses">Back to Client Businesses</Link>
      </div>
    );
  }
  if (item === null) {
    return <EmptyState>Client Business not found.</EmptyState>;
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Client Business"
        title={item.name}
        description={`Timezone ${item.timezone}. Lifecycle state: ${item.lifecycle_state}.`}
      />
      <Link to="/workspace/client-businesses">← All Client Businesses</Link>
      <section className="card workspace-panel">
        <h2>Details</h2>
        <dl className="detail-list">
          <div>
            <dt>ID</dt>
            <dd>
              <code>{item.id}</code>
            </dd>
          </div>
          <div>
            <dt>Organization ID</dt>
            <dd>
              <code>{item.organization_id}</code>
            </dd>
          </div>
          <div>
            <dt>Created</dt>
            <dd>{item.created_at}</dd>
          </div>
          <div>
            <dt>Updated</dt>
            <dd>{item.updated_at}</dd>
          </div>
        </dl>
      </section>
      {canManage ? (
        <section className="card workspace-panel">
          <h2>Edit Client Business</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleUpdate(event)}
            noValidate
          >
            <FormError message={formError} />
            {saved ? <Notice tone="success">Client Business saved.</Notice> : null}
            <div className="field">
              <label htmlFor="edit-client-name">Client Business name</label>
              <input
                id="edit-client-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                maxLength={120}
                disabled={submitting}
              />
            </div>
            <div className="field">
              <label htmlFor="edit-client-timezone">IANA timezone</label>
              <input
                id="edit-client-timezone"
                value={timezone}
                onChange={(event) => setTimezone(event.target.value)}
                disabled={submitting}
              />
            </div>
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Saving…' : 'Save changes'}
            </button>
          </form>
        </section>
      ) : null}
      <section className="workspace-list" aria-label="Teams for this Client Business">
        <h2>Teams</h2>
        {teams.length === 0 ? (
          <EmptyState>No Teams exist for this Client Business.</EmptyState>
        ) : null}
        {teams.map((team) => (
          <article className="card workspace-row" key={team.id}>
            <div>
              <h3>
                <Link to={`/workspace/teams/${team.id}`}>{team.name}</Link>
              </h3>
              <p className="muted">{team.lifecycle_state}</p>
            </div>
            <span className="value-pill">{team.lifecycle_state}</span>
          </article>
        ))}
      </section>
    </div>
  );
}

export function TeamsPage() {
  const [teams, setTeams] = useState<TeamResponse[]>([]);
  const [businesses, setBusinesses] = useState<ClientBusinessResponse[]>([]);
  const [clientBusinessId, setClientBusinessId] = useState('');
  const [name, setName] = useState('');
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const canManage = usePermission(Permission.ManageTeams);
  const load = useCallback(async () => {
    const [teamList, businessList] = await Promise.all([listTeams(), listClientBusinesses()]);
    setTeams(teamList);
    setBusinesses(businessList);
    setClientBusinessId((current) => current || businessList[0]?.id || '');
  }, []);
  const { loading, error, reload } = useReloadable(load, []);

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    if (clientBusinessId === '') {
      setFormError('Select a Client Business for the Team.');
      return;
    }
    const nameError = validateOrganizationName(name);
    if (nameError !== null) {
      setFormError(nameError);
      return;
    }
    setSubmitting(true);
    try {
      await createTeam(clientBusinessId, { name: name.trim() });
      setName('');
      reload();
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Workspace"
        title="Teams"
        description="Teams are scoped to one Client Business. Support Agents join Teams; Supervisors never join Teams."
      />
      {canManage ? (
        <section className="card workspace-panel">
          <h2>Create Team</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleCreate(event)}
            noValidate
          >
            <FormError message={formError} />
            <div className="field">
              <label htmlFor="team-client">Client Business</label>
              <select
                id="team-client"
                value={clientBusinessId}
                onChange={(event) => setClientBusinessId(event.target.value)}
                disabled={submitting || businesses.length === 0}
              >
                {businesses.length === 0 ? (
                  <option value="">No Client Businesses available</option>
                ) : null}
                {businesses.map((business) => (
                  <option key={business.id} value={business.id}>
                    {business.name}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="team-name">Team name</label>
              <input
                id="team-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                maxLength={120}
                disabled={submitting}
              />
            </div>
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Creating…' : 'Create Team'}
            </button>
          </form>
        </section>
      ) : null}
      <section className="workspace-list" aria-label="Teams">
        {loading ? <LoadingScreen message="Loading Teams…" /> : null}
        <ErrorNotice message={error} onRetry={reload} />
        {!loading && error === null && teams.length === 0 ? (
          <EmptyState>No Teams are visible to your membership.</EmptyState>
        ) : null}
        {teams.map((team) => (
          <article className="card workspace-row" key={team.id}>
            <div>
              <h2>
                <Link to={`/workspace/teams/${team.id}`}>{team.name}</Link>
              </h2>
              <p className="muted">
                Client Business <code>{team.client_business_id}</code> · {team.lifecycle_state}
              </p>
            </div>
            <span className="value-pill">{team.lifecycle_state}</span>
          </article>
        ))}
      </section>
    </div>
  );
}

export function TeamDetailPage() {
  const { teamId = '' } = useParams();
  const [team, setTeam] = useState<TeamResponse | null>(null);
  const [memberships, setMemberships] = useState<TeamMembershipResponse[]>([]);
  const [orgMemberships, setOrgMemberships] = useState<MembershipResponse[]>([]);
  const [name, setName] = useState('');
  const [membershipId, setMembershipId] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const canManageTeam = usePermission(Permission.ManageTeams);
  const canManageMembers = usePermission(Permission.ManageTeamMemberships);
  const canListMembers = usePermission(Permission.ViewMemberships);

  const load = useCallback(async () => {
    const [teamItem, teamMembers] = await Promise.all([
      getTeam(teamId),
      listTeamMemberships(teamId),
    ]);
    setTeam(teamItem);
    setName(teamItem.name);
    setMemberships(teamMembers);
    if (canListMembers) {
      const all = await listMemberships();
      setOrgMemberships(all.filter((membership) => membership.state === MembershipState.Active));
      setMembershipId(
        (current) =>
          current ||
          all.find((membership) => membership.state === MembershipState.Active)?.id ||
          '',
      );
    }
  }, [canListMembers, teamId]);
  const { loading, error: loadError, reload } = useReloadable(load, [teamId, canListMembers]);

  async function handleUpdate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    const nameError = validateOrganizationName(name);
    if (nameError !== null) {
      setFormError(nameError);
      return;
    }
    setSubmitting(true);
    try {
      const updated = await updateTeam(teamId, { name: name.trim() });
      setTeam(updated);
      setSaved(true);
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleAssign(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || membershipId === '') return;
    setError(null);
    setSubmitting(true);
    try {
      await assignTeamMembership(teamId, { membership_id: membershipId });
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleDeactivate(id: string) {
    if (submitting) return;
    setError(null);
    setSubmitting(true);
    try {
      await deactivateTeamMembership(id);
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  if (loading && team === null) return <LoadingScreen message="Loading Team…" />;
  if (loadError !== null && team === null) {
    return (
      <div className="workspace-page">
        <ErrorNotice message={loadError} onRetry={reload} />
        <Link to="/workspace/teams">Back to Teams</Link>
      </div>
    );
  }
  if (team === null) return <EmptyState>Team not found.</EmptyState>;

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Team"
        title={team.name}
        description={`Client Business ${team.client_business_id} · ${team.lifecycle_state}`}
      />
      <Link to="/workspace/teams">← All Teams</Link>
      {canManageTeam ? (
        <section className="card workspace-panel">
          <h2>Edit Team</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleUpdate(event)}
            noValidate
          >
            <FormError message={formError} />
            {saved ? <Notice tone="success">Team saved.</Notice> : null}
            <div className="field">
              <label htmlFor="edit-team-name">Team name</label>
              <input
                id="edit-team-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                maxLength={120}
                disabled={submitting}
              />
            </div>
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Saving…' : 'Save Team'}
            </button>
          </form>
        </section>
      ) : null}
      <section className="card workspace-panel" aria-labelledby="team-members-title">
        <h2 id="team-members-title">Team Memberships</h2>
        <ErrorNotice message={error} />
        {canManageMembers ? (
          <form className="workspace-form" onSubmit={(event) => void handleAssign(event)}>
            <div className="field">
              <label htmlFor="team-member-select">Active Organization Member</label>
              <select
                id="team-member-select"
                value={membershipId}
                onChange={(event) => setMembershipId(event.target.value)}
                disabled={submitting || orgMemberships.length === 0}
              >
                {orgMemberships.length === 0 ? <option value="">No active members</option> : null}
                {orgMemberships.map((membership) => (
                  <option key={membership.id} value={membership.id}>
                    {membership.email} ({roleLabels[membership.role]})
                  </option>
                ))}
              </select>
              <small>Only active Support Agents, Owners, and Administrators can join a Team.</small>
            </div>
            <button
              className="button button-primary"
              type="submit"
              disabled={submitting || membershipId === ''}
            >
              {submitting ? 'Assigning…' : 'Add to Team'}
            </button>
          </form>
        ) : null}
        {memberships.length === 0 ? <EmptyState>No Team Memberships yet.</EmptyState> : null}
        {memberships.map((membership) => (
          <div className="workspace-row" key={membership.id}>
            <div>
              <strong>Membership {membership.membership_id}</strong>
              <p className="muted">
                {membership.state}
                {membership.end_reason ? ` · ${membership.end_reason}` : ''}
                {membership.ended_at ? ` · ended ${membership.ended_at}` : ''}
              </p>
            </div>
            {membership.state === 'active' && canManageMembers ? (
              <button
                className="button button-secondary"
                type="button"
                onClick={() => void handleDeactivate(membership.id)}
                disabled={submitting}
              >
                Deactivate
              </button>
            ) : (
              <span className="value-pill">{membership.state}</span>
            )}
          </div>
        ))}
      </section>
    </div>
  );
}

export function MembersPage() {
  const [members, setMembers] = useState<MembershipResponse[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const canRole = usePermission(Permission.ManageMembershipRole);
  const canState = usePermission(Permission.ManageMembershipState);
  const load = useCallback(async () => {
    setMembers(await listMemberships());
  }, []);
  const { loading, error: loadError, reload } = useReloadable(load, []);

  async function changeRole(id: string, role: MembershipRole) {
    if (busyId !== null) return;
    setError(null);
    setBusyId(id);
    try {
      await updateMembershipRole(id, role);
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setBusyId(null);
    }
  }

  async function changeState(id: string, state: MembershipState) {
    if (busyId !== null) return;
    setError(null);
    setBusyId(id);
    try {
      await updateMembershipState(id, state);
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Access management"
        title="Members"
        description="Organization Memberships and their roles. The Organization must always retain one active Owner."
      />
      {loading ? <LoadingScreen message="Loading Members…" /> : null}
      <ErrorNotice message={loadError} onRetry={reload} />
      <ErrorNotice message={error} />
      {!loading && loadError === null && members.length === 0 ? (
        <EmptyState>No Memberships found.</EmptyState>
      ) : null}
      {members.map((member) => (
        <article className="card workspace-row" key={member.id}>
          <div>
            <h2>{member.email}</h2>
            <p className="muted">
              {roleLabels[member.role]} · {stateLabels[member.state]} · updated {member.updated_at}
            </p>
          </div>
          <div className="workspace-actions">
            {canRole ? (
              <label>
                <span className="sr-only">Role for {member.email}</span>
                <select
                  aria-label={`Role for ${member.email}`}
                  value={member.role}
                  onChange={(event) =>
                    void changeRole(member.id, event.target.value as MembershipRole)
                  }
                  disabled={busyId !== null || member.state === MembershipState.Removed}
                >
                  {Object.entries(roleLabels).map(([role, label]) => (
                    <option key={role} value={role}>
                      {label}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <span className="value-pill">{roleLabels[member.role]}</span>
            )}
            {canState ? (
              <>
                {member.state === MembershipState.Active ? (
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => void changeState(member.id, MembershipState.Suspended)}
                    disabled={busyId !== null}
                  >
                    Suspend
                  </button>
                ) : null}
                {member.state !== MembershipState.Removed ? (
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => void changeState(member.id, MembershipState.Removed)}
                    disabled={busyId !== null}
                  >
                    Remove
                  </button>
                ) : null}
                {member.state === MembershipState.Suspended ? (
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => void changeState(member.id, MembershipState.Active)}
                    disabled={busyId !== null}
                  >
                    Reactivate
                  </button>
                ) : null}
              </>
            ) : null}
            <span className="value-pill">{stateLabels[member.state]}</span>
          </div>
        </article>
      ))}
    </div>
  );
}

export function InvitationsPage() {
  const [invitations, setInvitations] = useState<InvitationResponse[]>([]);
  const [businesses, setBusinesses] = useState<ClientBusinessResponse[]>([]);
  const [teams, setTeams] = useState<TeamResponse[]>([]);
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<MembershipRole>(MembershipRole.SupportAgent);
  const [clientBusinessIds, setClientBusinessIds] = useState<string[]>([]);
  const [teamIds, setTeamIds] = useState<string[]>([]);
  const [formError, setFormError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const canManage = usePermission(Permission.ManageInvitations);
  const load = useCallback(async () => {
    const [invitationList, businessList, teamList] = await Promise.all([
      listInvitations(),
      listClientBusinesses(),
      listTeams(),
    ]);
    setInvitations(invitationList);
    setBusinesses(businessList);
    setTeams(teamList);
  }, []);
  const { loading, error: loadError, reload } = useReloadable(load, []);

  function toggle(values: string[], value: string): string[] {
    return values.includes(value) ? values.filter((item) => item !== value) : [...values, value];
  }

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    const emailError = validateEmail(email);
    if (emailError !== null) {
      setFormError(emailError);
      return;
    }
    if (role === MembershipRole.Supervisor && clientBusinessIds.length === 0) {
      setFormError('Select at least one Client Business for a Supervisor invitation.');
      return;
    }
    if (role === MembershipRole.SupportAgent && teamIds.length === 0) {
      setFormError('Select at least one Team for a Support Agent invitation.');
      return;
    }
    const input: CreateInvitationRequest = {
      email: email.trim(),
      role,
      client_business_ids: role === MembershipRole.Supervisor ? clientBusinessIds : [],
      team_ids: role === MembershipRole.SupportAgent ? teamIds : [],
    };
    setSubmitting(true);
    try {
      await createInvitation(input);
      setEmail('');
      setClientBusinessIds([]);
      setTeamIds([]);
      reload();
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleResend(id: string) {
    if (busyId !== null) return;
    setActionError(null);
    setBusyId(id);
    try {
      await resendInvitation(id);
      reload();
    } catch (caught) {
      setActionError(describeWorkspaceError(caught));
    } finally {
      setBusyId(null);
    }
  }

  async function handleRevoke(id: string) {
    if (busyId !== null) return;
    setActionError(null);
    setBusyId(id);
    try {
      await revokeInvitation(id);
      reload();
    } catch (caught) {
      setActionError(describeWorkspaceError(caught));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Access management"
        title="Invitations"
        description="Invite Administrators, Supervisors, and Support Agents with immutable Organization scope. Invitations expire after 7 days."
      />
      {canManage ? (
        <section className="card workspace-panel">
          <h2>Invite a member</h2>
          <form
            className="workspace-form"
            onSubmit={(event) => void handleCreate(event)}
            noValidate
          >
            <FormError message={formError} />
            <div className="field">
              <label htmlFor="invite-email">Email address</label>
              <input
                id="invite-email"
                type="email"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
                autoComplete="email"
                disabled={submitting}
              />
            </div>
            <div className="field">
              <label htmlFor="invite-role">Role</label>
              <select
                id="invite-role"
                value={role}
                onChange={(event) => setRole(event.target.value as MembershipRole)}
                disabled={submitting}
              >
                <option value="administrator">Administrator</option>
                <option value="supervisor">Supervisor</option>
                <option value="support_agent">Support Agent</option>
              </select>
            </div>
            {role === MembershipRole.Supervisor ? (
              <fieldset className="field">
                <legend>Assigned Client Businesses (required)</legend>
                {businesses.length === 0 ? <p>No Client Businesses available.</p> : null}
                {businesses.map((business) => (
                  <label key={business.id} className="checkbox-row">
                    <input
                      type="checkbox"
                      checked={clientBusinessIds.includes(business.id)}
                      onChange={() =>
                        setClientBusinessIds((current) => toggle(current, business.id))
                      }
                      disabled={submitting}
                    />
                    {business.name}
                  </label>
                ))}
              </fieldset>
            ) : null}
            {role === MembershipRole.SupportAgent ? (
              <fieldset className="field">
                <legend>Team Memberships (required)</legend>
                {teams.length === 0 ? <p>No Teams available.</p> : null}
                {teams.map((team) => (
                  <label key={team.id} className="checkbox-row">
                    <input
                      type="checkbox"
                      checked={teamIds.includes(team.id)}
                      onChange={() => setTeamIds((current) => toggle(current, team.id))}
                      disabled={submitting}
                    />
                    {team.name}
                  </label>
                ))}
              </fieldset>
            ) : null}
            <button className="button button-primary" type="submit" disabled={submitting}>
              {submitting ? 'Sending invitation…' : 'Create invitation'}
            </button>
          </form>
        </section>
      ) : null}
      <ErrorNotice message={actionError} />
      <section className="workspace-list" aria-label="Invitations">
        {loading ? <LoadingScreen message="Loading Invitations…" /> : null}
        <ErrorNotice message={loadError} onRetry={reload} />
        {!loading && loadError === null && invitations.length === 0 ? (
          <EmptyState>No Invitations yet.</EmptyState>
        ) : null}
        {invitations.map((invitation) => (
          <article className="card workspace-row" key={invitation.id}>
            <div>
              <h2>{invitation.invited_email}</h2>
              <p className="muted">
                {roleLabels[invitation.role]} · {invitation.status} · expires{' '}
                {invitation.expires_at}
              </p>
              {invitation.client_business_ids.length > 0 ? (
                <p className="muted">
                  Client Businesses: {invitation.client_business_ids.join(', ')}
                </p>
              ) : null}
              {invitation.team_ids.length > 0 ? (
                <p className="muted">Teams: {invitation.team_ids.join(', ')}</p>
              ) : null}
            </div>
            <div className="workspace-actions">
              {canManage && invitation.status === 'pending' ? (
                <>
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => void handleResend(invitation.id)}
                    disabled={busyId !== null}
                  >
                    Resend
                  </button>
                  <button
                    className="button button-secondary"
                    type="button"
                    onClick={() => void handleRevoke(invitation.id)}
                    disabled={busyId !== null}
                  >
                    Revoke
                  </button>
                </>
              ) : null}
              <span className="value-pill">{invitation.status}</span>
            </div>
          </article>
        ))}
      </section>
    </div>
  );
}

export function SupervisorsPage() {
  const [assignments, setAssignments] = useState<SupervisorAssignmentResponse[]>([]);
  const [members, setMembers] = useState<MembershipResponse[]>([]);
  const [businesses, setBusinesses] = useState<ClientBusinessResponse[]>([]);
  const [membershipId, setMembershipId] = useState('');
  const [clientBusinessId, setClientBusinessId] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const canManage = usePermission(Permission.ManageSupervisorAssignments);
  const canViewMembers = usePermission(Permission.ViewMemberships);
  const load = useCallback(async () => {
    const [assignmentList, businessList] = await Promise.all([
      listSupervisorAssignments(),
      listClientBusinesses(),
    ]);
    setAssignments(assignmentList);
    setBusinesses(businessList);
    setClientBusinessId((current) => current || businessList[0]?.id || '');
    if (canViewMembers) {
      const all = await listMemberships();
      const supervisors = all.filter(
        (membership) =>
          membership.role === MembershipRole.Supervisor &&
          membership.state === MembershipState.Active,
      );
      setMembers(supervisors);
      setMembershipId((current) => current || supervisors[0]?.id || '');
    }
  }, [canViewMembers]);
  const { loading, error: loadError, reload } = useReloadable(load, [canViewMembers]);

  async function handleAssign(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || membershipId === '' || clientBusinessId === '') return;
    setError(null);
    setSubmitting(true);
    try {
      await assignSupervisor({ membership_id: membershipId, client_business_id: clientBusinessId });
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleRemove(assignment: SupervisorAssignmentResponse) {
    if (submitting) return;
    setError(null);
    setSubmitting(true);
    try {
      await removeSupervisorAssignment(assignment.membership_id, assignment.client_business_id);
      reload();
    } catch (caught) {
      setError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  if (!canManage && !canViewMembers) {
    return (
      <div className="workspace-page">
        <PageHeader
          eyebrow="Supervisor scope"
          title="Supervisor assignments"
          description="Your membership can view Supervisor assignments through Client Business access."
        />
        <ErrorNotice message={loadError} onRetry={reload} />
        <section className="workspace-list" aria-label="Supervisor assignments">
          {assignments.map((assignment) => (
            <article className="card workspace-row" key={assignment.id}>
              <div>
                <h2>Membership {assignment.membership_id}</h2>
                <p className="muted">Client Business {assignment.client_business_id}</p>
              </div>
            </article>
          ))}
        </section>
      </div>
    );
  }

  return (
    <div className="workspace-page">
      <PageHeader
        eyebrow="Scope management"
        title="Supervisor assignments"
        description="Supervisors see only their assigned Client Businesses. Assignments require a Supervisor Organization Membership."
      />
      {canManage ? (
        <section className="card workspace-panel">
          <h2>Assign Client Business</h2>
          <form className="workspace-form" onSubmit={(event) => void handleAssign(event)}>
            <div className="field">
              <label htmlFor="supervisor-membership">Supervisor</label>
              <select
                id="supervisor-membership"
                value={membershipId}
                onChange={(event) => setMembershipId(event.target.value)}
                disabled={submitting || members.length === 0}
              >
                {members.length === 0 ? <option value="">No active Supervisors</option> : null}
                {members.map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.email}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="supervisor-client">Client Business</label>
              <select
                id="supervisor-client"
                value={clientBusinessId}
                onChange={(event) => setClientBusinessId(event.target.value)}
                disabled={submitting || businesses.length === 0}
              >
                {businesses.length === 0 ? <option value="">No Client Businesses</option> : null}
                {businesses.map((business) => (
                  <option key={business.id} value={business.id}>
                    {business.name}
                  </option>
                ))}
              </select>
            </div>
            <button
              className="button button-primary"
              type="submit"
              disabled={submitting || membershipId === '' || clientBusinessId === ''}
            >
              {submitting ? 'Assigning…' : 'Assign Supervisor'}
            </button>
          </form>
        </section>
      ) : null}
      {canManage ? null : <Link to="/workspace/invitations">Invite a Supervisor</Link>}
      <ErrorNotice message={loadError} onRetry={reload} />
      <ErrorNotice message={error} />
      <section className="workspace-list" aria-label="Supervisor assignments">
        {loading ? <LoadingScreen message="Loading assignments…" /> : null}
        {!loading && assignments.length === 0 ? (
          <EmptyState>No active Supervisor assignments.</EmptyState>
        ) : null}
        {assignments.map((assignment) => (
          <article className="card workspace-row" key={assignment.id}>
            <div>
              <h2>Membership {assignment.membership_id}</h2>
              <p className="muted">
                Client Business {assignment.client_business_id} · assigned {assignment.created_at}
              </p>
            </div>
            {canManage ? (
              <button
                className="button button-secondary"
                type="button"
                onClick={() => void handleRemove(assignment)}
                disabled={submitting}
              >
                Remove
              </button>
            ) : null}
          </article>
        ))}
      </section>
    </div>
  );
}

export function AcceptInvitationPage() {
  const token = useUrlToken();
  const { state, refresh } = useAuth();
  const navigate = useNavigate();
  const [preview, setPreview] = useState<{
    organization_name: string;
    invited_email: string;
    role: MembershipRole;
    status: string;
    expires_at: string;
  } | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [loadingPreview, setLoadingPreview] = useState(true);
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [accepted, setAccepted] = useState<AcceptInvitationResponse | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const previewStarted = useRef<string | null>(null);

  useEffect(() => {
    if (previewStarted.current === token) return;
    previewStarted.current = token;
    if (token.length === 0) {
      setLoadingPreview(false);
      setPreviewError('This invitation link is missing its token.');
      return;
    }
    let active = true;
    void previewInvitation(token)
      .then((result) => {
        if (active) setPreview(result);
      })
      .catch((caught: unknown) => {
        if (active) setPreviewError(describeWorkspaceError(caught));
      })
      .finally(() => {
        if (active) setLoadingPreview(false);
      });
    return () => {
      active = false;
    };
  }, [token]);

  async function handleAcceptExisting() {
    if (submitting) return;
    setFormError(null);
    if (state.status !== 'authenticated') {
      setFormError('Sign in with the invited account to accept this invitation.');
      return;
    }
    setSubmitting(true);
    try {
      const result = await acceptInvitation({ token });
      setAccepted(result);
      await refresh();
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleAcceptNew(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    setFormError(null);
    const nextPasswordError = validatePassword(password);
    const nextConfirmError = confirmPassword === password ? null : 'The passwords do not match.';
    setPasswordError(nextPasswordError);
    setConfirmError(nextConfirmError);
    if (nextPasswordError !== null || nextConfirmError !== null) return;
    setSubmitting(true);
    try {
      const result = await acceptInvitation({ token, new_password: password });
      setAccepted(result);
    } catch (caught) {
      setFormError(describeWorkspaceError(caught));
    } finally {
      setSubmitting(false);
    }
  }

  if (loadingPreview) return <LoadingScreen message="Checking invitation…" />;
  if (previewError !== null) {
    return (
      <AuthCard
        eyebrow="Invitation"
        title="This invitation cannot be used"
        description="Invitation links are single-use, expire after seven days, and can be revoked."
      >
        <Notice tone="warning">{previewError}</Notice>
        <div className="auth-links">
          <Link to="/login">Back to sign in</Link>
        </div>
      </AuthCard>
    );
  }
  if (preview === null) {
    return <LoadingScreen message="Checking invitation…" />;
  }
  if (accepted !== null) {
    const signedIn = state.status === 'authenticated';
    return (
      <AuthCard
        eyebrow="Invitation accepted"
        title={`Welcome to ${accepted.organization_name}`}
        description="Your Organization Membership and scope were created together."
      >
        <Notice tone="success">
          You joined as {roleLabels[accepted.role]} ({accepted.state}).
        </Notice>
        <div className="auth-links">
          {signedIn ? (
            <button
              className="button button-primary"
              type="button"
              onClick={() => navigate('/workspace', { replace: true })}
            >
              Open workspace
            </button>
          ) : (
            <Link to="/login">Sign in to continue</Link>
          )}
        </div>
      </AuthCard>
    );
  }
  if (preview.status !== 'pending') {
    return (
      <AuthCard
        eyebrow="Invitation"
        title="This invitation is no longer active"
        description="Invitation links are single-use, expire after seven days, and can be revoked."
      >
        <Notice tone="warning">
          This invitation is {preview.status}. Ask for a new invitation.
        </Notice>
        <div className="auth-links">
          <Link to="/login">Back to sign in</Link>
        </div>
      </AuthCard>
    );
  }
  if (state.status === 'loading') {
    return <LoadingScreen message="Checking your session…" />;
  }
  if (state.status === 'unavailable') {
    return <SessionRecovery />;
  }

  const signedInEmail = state.status === 'authenticated' ? state.account?.email : null;
  return (
    <AuthCard
      eyebrow="Organization invitation"
      title={`Join ${preview.organization_name}`}
      description={`You were invited as ${roleLabels[preview.role]}. The link expires ${preview.expires_at}.`}
    >
      <Notice tone="info">
        Invitation for <strong>{preview.invited_email}</strong>
      </Notice>
      <FormError message={formError} />
      {state.status === 'authenticated' ? (
        <>
          <Notice tone="info">Signed in as {signedInEmail}. The invited email must match.</Notice>
          <button
            className="button button-primary"
            type="button"
            onClick={() => void handleAcceptExisting()}
            disabled={submitting}
          >
            {submitting ? 'Accepting…' : 'Accept invitation'}
          </button>
        </>
      ) : (
        <form className="form" onSubmit={(event) => void handleAcceptNew(event)} noValidate>
          <p className="muted">
            Already have an account for this email? <Link to="/login">Sign in first</Link> and then
            open this link again.
          </p>
          <div className="field">
            <label htmlFor="accept-password">Create a password</label>
            <input
              id="accept-password"
              type="password"
              autoComplete="new-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              disabled={submitting}
              aria-invalid={passwordError !== null}
            />
            <FieldError message={passwordError} />
            <small>Use 12–128 characters including a letter and a number.</small>
          </div>
          <div className="field">
            <label htmlFor="accept-confirm">Confirm password</label>
            <input
              id="accept-confirm"
              type="password"
              autoComplete="new-password"
              value={confirmPassword}
              onChange={(event) => setConfirmPassword(event.target.value)}
              disabled={submitting}
              aria-invalid={confirmError !== null}
            />
            <FieldError message={confirmError} />
          </div>
          <button className="button button-primary" type="submit" disabled={submitting}>
            {submitting ? 'Accepting…' : 'Accept invitation'}
          </button>
        </form>
      )}
      <div className="auth-links">
        <Link to="/login">Back to sign in</Link>
      </div>
    </AuthCard>
  );
}
