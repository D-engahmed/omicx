-- Step 03 Organization Workspace and Access Management.
--
-- Forward-only migration. Workspace tables keep tenant identity in every
-- row, use composite foreign keys to prevent cross-Organization links, and
-- expose reads through RLS policies backed by narrow security-definer
-- helpers. All mutations go through authorized security-definer functions so
-- the runtime role never needs direct INSERT/UPDATE/DELETE grants.

ALTER TABLE organization_memberships
    ADD CONSTRAINT organization_memberships_organization_id_id_key UNIQUE (organization_id, id);

CREATE TABLE client_businesses (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    timezone TEXT NOT NULL DEFAULT 'Africa/Cairo',
    lifecycle_state TEXT NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT client_businesses_org_id_key UNIQUE (organization_id, id),
    CONSTRAINT client_businesses_name_valid CHECK (
        btrim(name) = name
        AND char_length(name) BETWEEN 2 AND 120
        AND name !~ '[[:cntrl:]]'
    ),
    CONSTRAINT client_businesses_timezone_valid CHECK (
        btrim(timezone) = timezone
        AND timezone <> ''
        AND char_length(timezone) <= 64
        AND timezone !~ '[[:cntrl:]]'
    ),
    CONSTRAINT client_businesses_state_valid CHECK (lifecycle_state IN ('active', 'archived'))
);

CREATE INDEX client_businesses_org_idx ON client_businesses (organization_id, created_at, id);

CREATE TABLE teams (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    name TEXT NOT NULL,
    lifecycle_state TEXT NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT teams_org_id_key UNIQUE (organization_id, id),
    CONSTRAINT teams_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT teams_client_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT teams_name_valid CHECK (
        btrim(name) = name
        AND char_length(name) BETWEEN 2 AND 120
        AND name !~ '[[:cntrl:]]'
    ),
    CONSTRAINT teams_state_valid CHECK (lifecycle_state IN ('active', 'archived'))
);

CREATE INDEX teams_org_client_idx ON teams (organization_id, client_business_id, created_at, id);

CREATE TABLE team_memberships (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    team_id UUID NOT NULL,
    membership_id UUID NOT NULL,
    state TEXT NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    ended_at TIMESTAMPTZ,
    end_reason TEXT,
    CONSTRAINT team_memberships_org_id_key UNIQUE (organization_id, id),
    CONSTRAINT team_memberships_team_fk
        FOREIGN KEY (organization_id, team_id)
        REFERENCES teams (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT team_memberships_membership_fk
        FOREIGN KEY (organization_id, membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT team_memberships_state_valid CHECK (state IN ('active', 'inactive', 'removed')),
    CONSTRAINT team_memberships_end_reason_valid CHECK (
        end_reason IS NULL OR end_reason IN ('deactivated', 'removed')
    ),
    CONSTRAINT team_memberships_state_ended_consistent CHECK (
        (state = 'active' AND ended_at IS NULL AND end_reason IS NULL)
        OR (state <> 'active' AND ended_at IS NOT NULL)
    )
);

CREATE UNIQUE INDEX team_memberships_active_unique
    ON team_memberships (team_id, membership_id) WHERE state = 'active';
CREATE INDEX team_memberships_membership_idx
    ON team_memberships (membership_id, state);

CREATE TABLE supervisor_client_business_assignments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    membership_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    removed_at TIMESTAMPTZ,
    removed_by_user_account_id UUID,
    CONSTRAINT supervisor_assignments_membership_fk
        FOREIGN KEY (organization_id, membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT supervisor_assignments_client_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT
);

CREATE UNIQUE INDEX supervisor_assignments_active_unique
    ON supervisor_client_business_assignments (membership_id, client_business_id)
    WHERE removed_at IS NULL;
CREATE INDEX supervisor_assignments_org_idx
    ON supervisor_client_business_assignments (organization_id, membership_id);

CREATE TABLE organization_invitations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    invited_email TEXT NOT NULL,
    normalized_email TEXT NOT NULL,
    role TEXT NOT NULL,
    token_hash TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    expires_at TIMESTAMPTZ NOT NULL,
    accepted_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    created_by_membership_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT organization_invitations_org_id_key UNIQUE (organization_id, id),
    CONSTRAINT organization_invitations_token_hash_key UNIQUE (token_hash),
    CONSTRAINT organization_invitations_role_valid
        CHECK (role IN ('administrator', 'supervisor', 'support_agent')),
    CONSTRAINT organization_invitations_status_valid
        CHECK (status IN ('pending', 'accepted', 'revoked', 'expired')),
    CONSTRAINT organization_invitations_email_valid CHECK (
        btrim(invited_email) <> ''
        AND char_length(invited_email) <= 254
        AND btrim(normalized_email) <> ''
        AND normalized_email = lower(normalized_email)
        AND invited_email !~ '[[:cntrl:]]'
    ),
    CONSTRAINT organization_invitations_token_valid CHECK (
        char_length(token_hash) BETWEEN 32 AND 128
        AND token_hash ~ '^[A-Za-z0-9_-]+$'
    ),
    CONSTRAINT organization_invitations_expiry_valid CHECK (expires_at > created_at),
    CONSTRAINT organization_invitations_state_timestamps_valid CHECK (
        (status = 'accepted' AND accepted_at IS NOT NULL AND revoked_at IS NULL)
        OR (status = 'revoked' AND revoked_at IS NOT NULL AND accepted_at IS NULL)
        OR (status IN ('pending', 'expired') AND accepted_at IS NULL AND revoked_at IS NULL)
    ),
    CONSTRAINT organization_invitations_creator_fk
        FOREIGN KEY (organization_id, created_by_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT
);

CREATE UNIQUE INDEX organization_invitations_pending_unique
    ON organization_invitations (organization_id, normalized_email)
    WHERE status = 'pending';
CREATE INDEX organization_invitations_org_idx
    ON organization_invitations (organization_id, created_at DESC);

CREATE TABLE organization_invitation_client_businesses (
    organization_id UUID NOT NULL,
    invitation_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    PRIMARY KEY (invitation_id, client_business_id),
    CONSTRAINT invitation_client_businesses_invitation_fk
        FOREIGN KEY (organization_id, invitation_id)
        REFERENCES organization_invitations (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT invitation_client_businesses_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT
);

CREATE TABLE organization_invitation_teams (
    organization_id UUID NOT NULL,
    invitation_id UUID NOT NULL,
    team_id UUID NOT NULL,
    PRIMARY KEY (invitation_id, team_id),
    CONSTRAINT invitation_teams_invitation_fk
        FOREIGN KEY (organization_id, invitation_id)
        REFERENCES organization_invitations (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT invitation_teams_team_fk
        FOREIGN KEY (organization_id, team_id)
        REFERENCES teams (organization_id, id) ON DELETE RESTRICT
);

-- ---------------------------------------------------------------------------
-- Row validation and owner invariant triggers
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION enforce_last_active_owner()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF OLD.role = 'owner'
       AND OLD.state = 'active'
       AND (
           TG_OP = 'DELETE'
           OR NEW.role <> 'owner'
           OR NEW.state <> 'active'
       ) THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('organization_owner:' || OLD.organization_id::TEXT, 0));
        IF NOT EXISTS (
            SELECT 1
            FROM organization_memberships
            WHERE organization_id = OLD.organization_id
              AND id <> OLD.id
              AND role = 'owner'
              AND state = 'active'
        ) THEN
            RAISE EXCEPTION 'last_active_owner' USING ERRCODE = '23514';
        END IF;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER organization_memberships_last_active_owner
    BEFORE UPDATE OR DELETE ON organization_memberships
    FOR EACH ROW
    EXECUTE FUNCTION enforce_last_active_owner();

CREATE OR REPLACE FUNCTION validate_team_membership_row()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_role TEXT;
    v_state TEXT;
    v_team_org UUID;
    v_team_state TEXT;
    v_business_state TEXT;
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.state <> 'active' THEN
        RETURN NEW;
    END IF;

    SELECT membership.role, membership.state
      INTO v_role, v_state
      FROM organization_memberships membership
     WHERE membership.id = NEW.membership_id
       AND membership.organization_id = NEW.organization_id
     FOR SHARE;

    IF v_role IS NULL THEN
        RAISE EXCEPTION 'team_membership_invalid_membership' USING ERRCODE = '23514';
    END IF;
    IF v_state <> 'active' THEN
        RAISE EXCEPTION 'team_membership_requires_active_membership' USING ERRCODE = '23514';
    END IF;
    IF v_role = 'supervisor' THEN
        RAISE EXCEPTION 'supervisor_cannot_join_team' USING ERRCODE = '23514';
    END IF;
    IF v_role NOT IN ('support_agent', 'owner', 'administrator') THEN
        RAISE EXCEPTION 'team_membership_role_not_allowed' USING ERRCODE = '23514';
    END IF;

    SELECT team.organization_id, team.lifecycle_state, business.lifecycle_state
      INTO v_team_org, v_team_state, v_business_state
      FROM teams team
      JOIN client_businesses business
        ON business.organization_id = team.organization_id
       AND business.id = team.client_business_id
     WHERE team.id = NEW.team_id
       AND team.organization_id = NEW.organization_id
     FOR SHARE;

    IF v_team_org IS NULL THEN
        RAISE EXCEPTION 'team_membership_invalid_team' USING ERRCODE = '23514';
    END IF;
    IF v_team_state <> 'active' OR v_business_state <> 'active' THEN
        RAISE EXCEPTION 'team_membership_inactive_team' USING ERRCODE = '23514';
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER team_memberships_validate_row
    BEFORE INSERT OR UPDATE ON team_memberships
    FOR EACH ROW
    EXECUTE FUNCTION validate_team_membership_row();

CREATE OR REPLACE FUNCTION validate_supervisor_assignment_row()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_role TEXT;
    v_state TEXT;
BEGIN
    IF NEW.removed_at IS NOT NULL THEN
        RETURN NEW;
    END IF;

    SELECT membership.role, membership.state
      INTO v_role, v_state
      FROM organization_memberships membership
     WHERE membership.id = NEW.membership_id
       AND membership.organization_id = NEW.organization_id
     FOR SHARE;

    IF v_role IS NULL THEN
        RAISE EXCEPTION 'supervisor_assignment_invalid_membership' USING ERRCODE = '23514';
    END IF;
    IF v_role <> 'supervisor' THEN
        RAISE EXCEPTION 'supervisor_assignment_requires_supervisor' USING ERRCODE = '23514';
    END IF;
    IF v_state NOT IN ('active', 'suspended') THEN
        RAISE EXCEPTION 'supervisor_assignment_requires_occupying_membership' USING ERRCODE = '23514';
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER supervisor_assignment_validate_row
    BEFORE INSERT OR UPDATE ON supervisor_client_business_assignments
    FOR EACH ROW
    EXECUTE FUNCTION validate_supervisor_assignment_row();

-- ---------------------------------------------------------------------------
-- RLS helper functions and read policies
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_has_org_role(p_organization_id UUID, p_roles TEXT[])
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM organization_memberships membership
        WHERE membership.organization_id = p_organization_id
          AND membership.user_account_id = app_current_user_id()
          AND membership.state = 'active'
          AND membership.role = ANY (p_roles)
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_client_business(p_client_business_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM client_businesses business
        JOIN organization_memberships membership
          ON membership.organization_id = business.organization_id
         AND membership.user_account_id = app_current_user_id()
         AND membership.state = 'active'
        WHERE business.id = p_client_business_id
          AND (
              membership.role IN ('owner', 'administrator')
              OR (
                  membership.role = 'supervisor'
                  AND EXISTS (
                      SELECT 1
                      FROM supervisor_client_business_assignments assignment
                      WHERE assignment.organization_id = business.organization_id
                        AND assignment.membership_id = membership.id
                        AND assignment.client_business_id = business.id
                        AND assignment.removed_at IS NULL
                  )
              )
              OR (
                  membership.role = 'support_agent'
                  AND EXISTS (
                      SELECT 1
                      FROM teams team
                      JOIN team_memberships team_membership
                        ON team_membership.organization_id = team.organization_id
                       AND team_membership.team_id = team.id
                       AND team_membership.membership_id = membership.id
                       AND team_membership.state = 'active'
                      WHERE team.organization_id = business.organization_id
                        AND team.client_business_id = business.id
                        AND team.lifecycle_state = 'active'
                  )
              )
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_team(p_team_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM teams team
        JOIN organization_memberships membership
          ON membership.organization_id = team.organization_id
         AND membership.user_account_id = app_current_user_id()
         AND membership.state = 'active'
        WHERE team.id = p_team_id
          AND (
              membership.role IN ('owner', 'administrator')
              OR (
                  membership.role = 'supervisor'
                  AND EXISTS (
                      SELECT 1
                      FROM supervisor_client_business_assignments assignment
                      WHERE assignment.organization_id = team.organization_id
                        AND assignment.membership_id = membership.id
                        AND assignment.client_business_id = team.client_business_id
                        AND assignment.removed_at IS NULL
                  )
              )
              OR (
                  membership.role = 'support_agent'
                  AND EXISTS (
                      SELECT 1
                      FROM team_memberships team_membership
                      WHERE team_membership.organization_id = team.organization_id
                        AND team_membership.team_id = team.id
                        AND team_membership.membership_id = membership.id
                        AND team_membership.state = 'active'
                  )
              )
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_team_membership(p_team_id UUID, p_membership_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM teams team
        JOIN organization_memberships membership
          ON membership.organization_id = team.organization_id
         AND membership.user_account_id = app_current_user_id()
         AND membership.state = 'active'
        WHERE team.id = p_team_id
          AND (
              membership.role IN ('owner', 'administrator')
              OR (
                  membership.role = 'supervisor'
                  AND EXISTS (
                      SELECT 1
                      FROM supervisor_client_business_assignments assignment
                      WHERE assignment.organization_id = team.organization_id
                        AND assignment.membership_id = membership.id
                        AND assignment.client_business_id = team.client_business_id
                        AND assignment.removed_at IS NULL
                  )
              )
              OR (
                  membership.role = 'support_agent'
                  AND team.id IN (
                      SELECT team_membership.team_id
                      FROM team_memberships team_membership
                      WHERE team_membership.membership_id = membership.id
                        AND team_membership.state = 'active'
                  )
                  AND p_membership_id = membership.id
              )
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_supervisor_assignment(
    p_organization_id UUID,
    p_membership_id UUID
)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM organization_memberships actor
        WHERE actor.organization_id = p_organization_id
          AND actor.user_account_id = app_current_user_id()
          AND actor.state = 'active'
          AND (
              actor.role IN ('owner', 'administrator')
              OR (actor.role = 'supervisor' AND actor.id = p_membership_id)
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_invitation_by_id(p_invitation_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM organization_invitations invitation
        JOIN organization_memberships actor
          ON actor.organization_id = invitation.organization_id
         AND actor.user_account_id = app_current_user_id()
         AND actor.state = 'active'
        WHERE invitation.id = p_invitation_id
          AND (
              actor.role = 'owner'
              OR (actor.role = 'administrator' AND invitation.role IN ('supervisor', 'support_agent'))
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_user_account(p_user_account_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        p_user_account_id = app_current_user_id()
        OR EXISTS (
            SELECT 1
            FROM organization_memberships actor
            JOIN organization_memberships target
              ON target.organization_id = actor.organization_id
            WHERE actor.user_account_id = app_current_user_id()
              AND actor.state = 'active'
              AND actor.role IN ('owner', 'administrator')
              AND target.user_account_id = p_user_account_id
        )
$$;

ALTER TABLE client_businesses ENABLE ROW LEVEL SECURITY;
CREATE POLICY client_businesses_reader_select ON client_businesses
    FOR SELECT USING (app_can_read_client_business(id));

ALTER TABLE teams ENABLE ROW LEVEL SECURITY;
CREATE POLICY teams_reader_select ON teams
    FOR SELECT USING (app_can_read_team(id));

ALTER TABLE team_memberships ENABLE ROW LEVEL SECURITY;
CREATE POLICY team_memberships_reader_select ON team_memberships
    FOR SELECT USING (app_can_read_team_membership(team_id, membership_id));

ALTER TABLE supervisor_client_business_assignments ENABLE ROW LEVEL SECURITY;
CREATE POLICY supervisor_assignments_reader_select ON supervisor_client_business_assignments
    FOR SELECT USING (app_can_read_supervisor_assignment(organization_id, membership_id));

ALTER TABLE organization_invitations ENABLE ROW LEVEL SECURITY;
CREATE POLICY organization_invitations_reader_select ON organization_invitations
    FOR SELECT USING (app_can_read_invitation_by_id(id));

ALTER TABLE organization_invitation_client_businesses ENABLE ROW LEVEL SECURITY;
CREATE POLICY invitation_client_businesses_reader_select ON organization_invitation_client_businesses
    FOR SELECT USING (app_can_read_invitation_by_id(invitation_id));

ALTER TABLE organization_invitation_teams ENABLE ROW LEVEL SECURITY;
CREATE POLICY invitation_teams_reader_select ON organization_invitation_teams
    FOR SELECT USING (app_can_read_invitation_by_id(invitation_id));

CREATE POLICY organization_memberships_org_admin_select ON organization_memberships
    FOR SELECT USING (app_has_org_role(organization_id, ARRAY['owner', 'administrator']));

CREATE POLICY user_accounts_org_admin_select ON user_accounts
    FOR SELECT USING (app_can_read_user_account(id));

-- ---------------------------------------------------------------------------
-- Workspace mutations
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION create_client_business(p_name TEXT, p_timezone TEXT)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    name TEXT,
    timezone TEXT,
    lifecycle_state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_membership organization_memberships%ROWTYPE;
    v_name TEXT := btrim(COALESCE(p_name, ''));
    v_timezone TEXT := COALESCE(NULLIF(btrim(COALESCE(p_timezone, '')), ''), 'Africa/Cairo');
    v_id UUID := gen_random_uuid();
    v_created_at TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_membership
      FROM organization_memberships membership
     WHERE membership.user_account_id = v_user_id
       AND membership.state = 'active'
     LIMIT 1;

    IF v_membership.id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_membership.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF char_length(v_name) < 2 OR char_length(v_name) > 120 OR v_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_client_business_name' USING ERRCODE = '22023';
    END IF;
    IF char_length(v_timezone) > 64 OR v_timezone ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_timezone' USING ERRCODE = '22023';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = v_timezone) THEN
        RAISE EXCEPTION 'invalid_timezone' USING ERRCODE = '22023';
    END IF;

    INSERT INTO client_businesses (id, organization_id, name, timezone, created_at, updated_at)
    VALUES (v_id, v_membership.organization_id, v_name, v_timezone, v_created_at, v_created_at);

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_membership.organization_id, 'client_business_created',
        'client_business', v_id, 'success', '{}'::jsonb
    );

    RETURN QUERY
    SELECT v_id, v_membership.organization_id, v_name, v_timezone, 'active'::TEXT, v_created_at, v_created_at;
END;
$$;

CREATE OR REPLACE FUNCTION update_client_business(
    p_client_business_id UUID,
    p_name TEXT,
    p_timezone TEXT
)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    name TEXT,
    timezone TEXT,
    lifecycle_state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_business client_businesses%ROWTYPE;
    v_membership organization_memberships%ROWTYPE;
    v_name TEXT := btrim(COALESCE(p_name, ''));
    v_timezone TEXT := btrim(COALESCE(p_timezone, ''));
    v_updated_at TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_business FROM client_businesses business WHERE business.id = p_client_business_id FOR UPDATE;
    IF v_business.id IS NULL THEN
        RAISE EXCEPTION 'client_business_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_membership
      FROM organization_memberships membership
     WHERE membership.organization_id = v_business.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_membership.id IS NULL OR v_membership.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF char_length(v_name) < 2 OR char_length(v_name) > 120 OR v_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_client_business_name' USING ERRCODE = '22023';
    END IF;
    IF char_length(v_timezone) > 64 OR v_timezone ~ '[[:cntrl:]]'
       OR NOT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = v_timezone) THEN
        RAISE EXCEPTION 'invalid_timezone' USING ERRCODE = '22023';
    END IF;

    UPDATE client_businesses
       SET name = v_name,
           timezone = v_timezone,
           updated_at = v_updated_at
     WHERE id = p_client_business_id
    RETURNING * INTO v_business;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_business.organization_id, 'client_business_updated',
        'client_business', v_business.id, 'success', '{}'::jsonb
    );

    RETURN QUERY
    SELECT v_business.id, v_business.organization_id, v_business.name, v_business.timezone,
           v_business.lifecycle_state, v_business.created_at, v_business.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION create_team(p_client_business_id UUID, p_name TEXT)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    client_business_id UUID,
    name TEXT,
    lifecycle_state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_business client_businesses%ROWTYPE;
    v_membership organization_memberships%ROWTYPE;
    v_name TEXT := btrim(COALESCE(p_name, ''));
    v_id UUID := gen_random_uuid();
    v_created_at TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_business FROM client_businesses business WHERE business.id = p_client_business_id;
    IF v_business.id IS NULL THEN
        RAISE EXCEPTION 'client_business_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_membership
      FROM organization_memberships membership
     WHERE membership.organization_id = v_business.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_membership.id IS NULL OR v_membership.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_business.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'client_business_inactive' USING ERRCODE = '23514';
    END IF;
    IF char_length(v_name) < 2 OR char_length(v_name) > 120 OR v_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_team_name' USING ERRCODE = '22023';
    END IF;

    INSERT INTO teams (id, organization_id, client_business_id, name, created_at, updated_at)
    VALUES (v_id, v_business.organization_id, v_business.id, v_name, v_created_at, v_created_at);

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_business.organization_id, 'team_created',
        'team', v_id, 'success', jsonb_build_object('client_business_id', v_business.id)
    );

    RETURN QUERY
    SELECT v_id, v_business.organization_id, v_business.id, v_name, 'active'::TEXT, v_created_at, v_created_at;
END;
$$;

CREATE OR REPLACE FUNCTION update_team(p_team_id UUID, p_name TEXT)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    client_business_id UUID,
    name TEXT,
    lifecycle_state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_team teams%ROWTYPE;
    v_membership organization_memberships%ROWTYPE;
    v_name TEXT := btrim(COALESCE(p_name, ''));
    v_updated_at TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_team FROM teams team WHERE team.id = p_team_id FOR UPDATE;
    IF v_team.id IS NULL THEN
        RAISE EXCEPTION 'team_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_membership
      FROM organization_memberships membership
     WHERE membership.organization_id = v_team.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_membership.id IS NULL OR v_membership.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF char_length(v_name) < 2 OR char_length(v_name) > 120 OR v_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_team_name' USING ERRCODE = '22023';
    END IF;

    UPDATE teams
       SET name = v_name,
           updated_at = v_updated_at
     WHERE id = p_team_id
    RETURNING * INTO v_team;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_team.organization_id, 'team_updated',
        'team', v_team.id, 'success', jsonb_build_object('client_business_id', v_team.client_business_id)
    );

    RETURN QUERY
    SELECT v_team.id, v_team.organization_id, v_team.client_business_id, v_team.name,
           v_team.lifecycle_state, v_team.created_at, v_team.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION assign_team_membership(p_team_id UUID, p_membership_id UUID)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    team_id UUID,
    membership_id UUID,
    state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ,
    ended_at TIMESTAMPTZ,
    end_reason TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_team teams%ROWTYPE;
    v_business client_businesses%ROWTYPE;
    v_actor organization_memberships%ROWTYPE;
    v_target organization_memberships%ROWTYPE;
    v_id UUID := gen_random_uuid();
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_team FROM teams team WHERE team.id = p_team_id;
    IF v_team.id IS NULL THEN
        RAISE EXCEPTION 'team_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = v_team.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_business
      FROM client_businesses business
     WHERE business.organization_id = v_team.organization_id
       AND business.id = v_team.client_business_id;
    IF v_team.lifecycle_state <> 'active' OR v_business.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'team_inactive' USING ERRCODE = '23514';
    END IF;

    SELECT * INTO v_target
      FROM organization_memberships membership
     WHERE membership.id = p_membership_id;
    IF v_target.id IS NULL THEN
        RAISE EXCEPTION 'membership_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_target.organization_id <> v_team.organization_id THEN
        RAISE EXCEPTION 'cross_organization_membership' USING ERRCODE = '42501';
    END IF;
    IF v_target.state <> 'active' THEN
        RAISE EXCEPTION 'team_membership_requires_active_membership' USING ERRCODE = '23514';
    END IF;
    IF v_target.role = 'supervisor' THEN
        RAISE EXCEPTION 'supervisor_cannot_join_team' USING ERRCODE = '23514';
    END IF;
    IF v_target.role NOT IN ('support_agent', 'owner', 'administrator') THEN
        RAISE EXCEPTION 'team_membership_role_not_allowed' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (
        SELECT 1 FROM team_memberships existing
        WHERE existing.team_id = v_team.id
          AND existing.membership_id = v_target.id
          AND existing.state = 'active'
    ) THEN
        RAISE EXCEPTION 'team_membership_exists' USING ERRCODE = '23505';
    END IF;

    INSERT INTO team_memberships (id, organization_id, team_id, membership_id, state, created_at, updated_at)
    VALUES (v_id, v_team.organization_id, v_team.id, v_target.id, 'active', v_now, v_now);

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_team.organization_id, 'team_membership_activated',
        'team_membership', v_id, 'success',
        jsonb_build_object('team_id', v_team.id, 'membership_id', v_target.id)
    );

    RETURN QUERY
    SELECT v_id, v_team.organization_id, v_team.id, v_target.id, 'active'::TEXT, v_now, v_now, NULL::TIMESTAMPTZ, NULL::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION deactivate_team_membership(p_team_membership_id UUID)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    team_id UUID,
    membership_id UUID,
    state TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ,
    ended_at TIMESTAMPTZ,
    end_reason TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_row team_memberships%ROWTYPE;
    v_actor organization_memberships%ROWTYPE;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_row FROM team_memberships row_item WHERE row_item.id = p_team_membership_id FOR UPDATE;
    IF v_row.id IS NULL THEN
        RAISE EXCEPTION 'team_membership_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = v_row.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_row.state <> 'active' THEN
        RAISE EXCEPTION 'team_membership_not_active' USING ERRCODE = '55000';
    END IF;

    UPDATE team_memberships
       SET state = 'inactive',
           ended_at = v_now,
           end_reason = 'deactivated',
           updated_at = v_now
     WHERE id = p_team_membership_id
    RETURNING * INTO v_row;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_row.organization_id, 'team_membership_deactivated',
        'team_membership', v_row.id, 'success',
        jsonb_build_object('team_id', v_row.team_id, 'membership_id', v_row.membership_id)
    );

    RETURN QUERY
    SELECT v_row.id, v_row.organization_id, v_row.team_id, v_row.membership_id, v_row.state,
           v_row.created_at, v_row.updated_at, v_row.ended_at, v_row.end_reason;
END;
$$;

CREATE OR REPLACE FUNCTION assign_supervisor_client_business(
    p_membership_id UUID,
    p_client_business_id UUID
)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    membership_id UUID,
    client_business_id UUID,
    created_at TIMESTAMPTZ,
    removed_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_business client_businesses%ROWTYPE;
    v_actor organization_memberships%ROWTYPE;
    v_target organization_memberships%ROWTYPE;
    v_id UUID := gen_random_uuid();
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_business FROM client_businesses business WHERE business.id = p_client_business_id;
    IF v_business.id IS NULL THEN
        RAISE EXCEPTION 'client_business_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = v_business.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_business.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'client_business_inactive' USING ERRCODE = '23514';
    END IF;

    SELECT * INTO v_target FROM organization_memberships membership WHERE membership.id = p_membership_id;
    IF v_target.id IS NULL THEN
        RAISE EXCEPTION 'membership_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_target.organization_id <> v_business.organization_id THEN
        RAISE EXCEPTION 'cross_organization_membership' USING ERRCODE = '42501';
    END IF;
    IF v_target.role <> 'supervisor' THEN
        RAISE EXCEPTION 'supervisor_assignment_requires_supervisor' USING ERRCODE = '23514';
    END IF;
    IF v_target.state <> 'active' THEN
        RAISE EXCEPTION 'supervisor_assignment_requires_active_membership' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (
        SELECT 1 FROM supervisor_client_business_assignments existing
        WHERE existing.membership_id = v_target.id
          AND existing.client_business_id = v_business.id
          AND existing.removed_at IS NULL
    ) THEN
        RAISE EXCEPTION 'supervisor_assignment_exists' USING ERRCODE = '23505';
    END IF;

    INSERT INTO supervisor_client_business_assignments (
        id, organization_id, membership_id, client_business_id, created_at
    )
    VALUES (v_id, v_business.organization_id, v_target.id, v_business.id, v_now);

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_business.organization_id, 'supervisor_assignment_created',
        'supervisor_assignment', v_id, 'success',
        jsonb_build_object('membership_id', v_target.id, 'client_business_id', v_business.id)
    );

    RETURN QUERY
    SELECT v_id, v_business.organization_id, v_target.id, v_business.id, v_now, NULL::TIMESTAMPTZ;
END;
$$;

CREATE OR REPLACE FUNCTION remove_supervisor_client_business(
    p_membership_id UUID,
    p_client_business_id UUID
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_business client_businesses%ROWTYPE;
    v_actor organization_memberships%ROWTYPE;
    v_assignment_id UUID;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_business FROM client_businesses business WHERE business.id = p_client_business_id;
    IF v_business.id IS NULL THEN
        RAISE EXCEPTION 'client_business_not_found' USING ERRCODE = 'P0002';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = v_business.organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    UPDATE supervisor_client_business_assignments
       SET removed_at = v_now,
           removed_by_user_account_id = v_user_id
     WHERE organization_id = v_business.organization_id
       AND membership_id = p_membership_id
       AND client_business_id = p_client_business_id
       AND removed_at IS NULL
    RETURNING id INTO v_assignment_id;

    IF v_assignment_id IS NULL THEN
        RETURN FALSE;
    END IF;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, v_business.organization_id, 'supervisor_assignment_removed',
        'supervisor_assignment', v_assignment_id, 'success',
        jsonb_build_object('membership_id', p_membership_id, 'client_business_id', p_client_business_id)
    );

    RETURN TRUE;
END;
$$;

-- ---------------------------------------------------------------------------
-- Organization invitations
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION create_organization_invitation(
    p_organization_id UUID,
    p_invited_email TEXT,
    p_normalized_email TEXT,
    p_role TEXT,
    p_token_hash TEXT,
    p_client_business_ids UUID[] DEFAULT ARRAY[]::UUID[],
    p_team_ids UUID[] DEFAULT ARRAY[]::UUID[]
)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    invited_email TEXT,
    normalized_email TEXT,
    role TEXT,
    status TEXT,
    expires_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_actor organization_memberships%ROWTYPE;
    v_business_ids UUID[] := COALESCE(p_client_business_ids, ARRAY[]::UUID[]);
    v_team_ids UUID[] := COALESCE(p_team_ids, ARRAY[]::UUID[]);
    v_id UUID := gen_random_uuid();
    v_now TIMESTAMPTZ := NOW();
    v_expires_at TIMESTAMPTZ := NOW() + INTERVAL '7 days';
    v_valid_count INTEGER;
    v_invited_email TEXT := btrim(COALESCE(p_invited_email, ''));
    v_normalized_email TEXT := lower(btrim(COALESCE(p_normalized_email, '')));
    v_expired RECORD;
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    IF p_role IS NULL OR p_role NOT IN ('administrator', 'supervisor', 'support_agent') THEN
        RAISE EXCEPTION 'invalid_invitation_role' USING ERRCODE = '22023';
    END IF;
    IF v_actor.role = 'owner' THEN
        NULL;
    ELSIF v_actor.role = 'administrator' THEN
        IF p_role NOT IN ('supervisor', 'support_agent') THEN
            RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
        END IF;
    ELSE
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    IF v_invited_email = '' OR char_length(v_invited_email) > 254 OR v_invited_email ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_invitation_email' USING ERRCODE = '22023';
    END IF;
    IF v_normalized_email = '' OR v_normalized_email <> lower(v_normalized_email) THEN
        RAISE EXCEPTION 'invalid_invitation_email' USING ERRCODE = '22023';
    END IF;
    IF p_token_hash IS NULL OR char_length(p_token_hash) NOT BETWEEN 32 AND 128 OR p_token_hash !~ '^[A-Za-z0-9_-]+$' THEN
        RAISE EXCEPTION 'invalid_invitation_token_hash' USING ERRCODE = '22023';
    END IF;

    IF EXISTS (
        SELECT 1 FROM user_accounts account
        JOIN organization_memberships membership
          ON membership.user_account_id = account.id
         AND membership.state IN ('active', 'suspended')
        WHERE account.normalized_email = v_normalized_email
    ) THEN
        RAISE EXCEPTION 'invitation_email_occupied' USING ERRCODE = '23505';
    END IF;

    IF (SELECT count(*) FROM unnest(v_business_ids) AS item(value) WHERE item.value IS NOT NULL)
       <> COALESCE(cardinality(v_business_ids), 0)
       OR (SELECT count(DISTINCT item.value) FROM unnest(v_business_ids) AS item(value))
       <> COALESCE(cardinality(v_business_ids), 0) THEN
        RAISE EXCEPTION 'invalid_invitation_scope' USING ERRCODE = '22023';
    END IF;
    IF (SELECT count(*) FROM unnest(v_team_ids) AS item(value) WHERE item.value IS NOT NULL)
       <> COALESCE(cardinality(v_team_ids), 0)
       OR (SELECT count(DISTINCT item.value) FROM unnest(v_team_ids) AS item(value))
       <> COALESCE(cardinality(v_team_ids), 0) THEN
        RAISE EXCEPTION 'invalid_invitation_scope' USING ERRCODE = '22023';
    END IF;

    IF p_role = 'administrator' THEN
        IF cardinality(v_business_ids) > 0 OR cardinality(v_team_ids) > 0 THEN
            RAISE EXCEPTION 'invalid_invitation_scope' USING ERRCODE = '22023';
        END IF;
    ELSIF p_role = 'supervisor' THEN
        IF cardinality(v_business_ids) < 1 OR cardinality(v_team_ids) > 0 THEN
            RAISE EXCEPTION 'supervisor_scope_required' USING ERRCODE = '22023';
        END IF;
        SELECT count(*) INTO v_valid_count
          FROM client_businesses business
         WHERE business.organization_id = p_organization_id
           AND business.id = ANY (v_business_ids)
           AND business.lifecycle_state = 'active';
        IF v_valid_count <> cardinality(v_business_ids) THEN
            RAISE EXCEPTION 'invalid_invitation_scope' USING ERRCODE = '22023';
        END IF;
    ELSIF p_role = 'support_agent' THEN
        IF cardinality(v_team_ids) < 1 OR cardinality(v_business_ids) > 0 THEN
            RAISE EXCEPTION 'support_agent_scope_required' USING ERRCODE = '22023';
        END IF;
        SELECT count(*) INTO v_valid_count
          FROM teams team
          JOIN client_businesses business
            ON business.organization_id = team.organization_id
           AND business.id = team.client_business_id
         WHERE team.organization_id = p_organization_id
           AND team.id = ANY (v_team_ids)
           AND team.lifecycle_state = 'active'
           AND business.lifecycle_state = 'active';
        IF v_valid_count <> cardinality(v_team_ids) THEN
            RAISE EXCEPTION 'invalid_invitation_scope' USING ERRCODE = '22023';
        END IF;
    END IF;

    FOR v_expired IN
        SELECT invitation.id
        FROM organization_invitations invitation
        WHERE invitation.organization_id = p_organization_id
          AND invitation.normalized_email = v_normalized_email
          AND invitation.status = 'pending'
          AND invitation.expires_at <= NOW()
        FOR UPDATE
    LOOP
        UPDATE organization_invitations
           SET status = 'expired',
               updated_at = v_now
         WHERE id = v_expired.id;
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            NULL, p_organization_id, 'invitation_expired',
            'organization_invitation', v_expired.id, 'success', '{}'::jsonb
        );
    END LOOP;

    IF EXISTS (
        SELECT 1 FROM organization_invitations invitation
        WHERE invitation.organization_id = p_organization_id
          AND invitation.normalized_email = v_normalized_email
          AND invitation.status = 'pending'
    ) THEN
        RAISE EXCEPTION 'invitation_pending_exists' USING ERRCODE = '23505';
    END IF;

    INSERT INTO organization_invitations (
        id, organization_id, invited_email, normalized_email, role,
        token_hash, status, expires_at, created_by_membership_id, created_at, updated_at
    )
    VALUES (
        v_id, p_organization_id, v_invited_email, v_normalized_email, p_role,
        p_token_hash, 'pending', v_expires_at, v_actor.id, v_now, v_now
    );

    INSERT INTO organization_invitation_client_businesses (organization_id, invitation_id, client_business_id)
    SELECT p_organization_id, v_id, item.value FROM unnest(v_business_ids) AS item(value);

    INSERT INTO organization_invitation_teams (organization_id, invitation_id, team_id)
    SELECT p_organization_id, v_id, item.value FROM unnest(v_team_ids) AS item(value);

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, p_organization_id, 'invitation_created',
        'organization_invitation', v_id, 'success',
        jsonb_build_object('role', p_role)
    );

    RETURN QUERY
    SELECT v_id, p_organization_id, v_invited_email, v_normalized_email, p_role, 'pending'::TEXT,
           v_expires_at, v_now, v_now;
END;
$$;

CREATE OR REPLACE FUNCTION resend_organization_invitation(
    p_organization_id UUID,
    p_invitation_id UUID,
    p_token_hash TEXT
)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    invited_email TEXT,
    normalized_email TEXT,
    role TEXT,
    status TEXT,
    expires_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_actor organization_memberships%ROWTYPE;
    v_invitation organization_invitations%ROWTYPE;
    v_now TIMESTAMPTZ := NOW();
    v_expires_at TIMESTAMPTZ := NOW() + INTERVAL '7 days';
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_invitation
      FROM organization_invitations invitation
     WHERE invitation.id = p_invitation_id
       AND invitation.organization_id = p_organization_id
     FOR UPDATE;
    IF v_invitation.id IS NULL THEN
        RAISE EXCEPTION 'invitation_not_found' USING ERRCODE = 'P0002';
    END IF;

    IF v_actor.role = 'owner' THEN
        NULL;
    ELSIF v_actor.role = 'administrator' THEN
        IF v_invitation.role NOT IN ('supervisor', 'support_agent') THEN
            RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
        END IF;
    ELSE
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    IF v_invitation.status IN ('accepted', 'revoked') THEN
        RAISE EXCEPTION 'invitation_not_resendable' USING ERRCODE = '55000';
    END IF;
    IF p_token_hash IS NULL OR char_length(p_token_hash) NOT BETWEEN 32 AND 128 OR p_token_hash !~ '^[A-Za-z0-9_-]+$' THEN
        RAISE EXCEPTION 'invalid_invitation_token_hash' USING ERRCODE = '22023';
    END IF;

    UPDATE organization_invitations
       SET token_hash = p_token_hash,
           status = 'pending',
           expires_at = v_expires_at,
           accepted_at = NULL,
           revoked_at = NULL,
           updated_at = v_now
     WHERE id = p_invitation_id
    RETURNING * INTO v_invitation;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, p_organization_id, 'invitation_resent',
        'organization_invitation', v_invitation.id, 'success',
        jsonb_build_object('role', v_invitation.role)
    );

    RETURN QUERY
    SELECT v_invitation.id, v_invitation.organization_id, v_invitation.invited_email,
           v_invitation.normalized_email, v_invitation.role, v_invitation.status,
           v_invitation.expires_at, v_invitation.created_at, v_invitation.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION revoke_organization_invitation(
    p_organization_id UUID,
    p_invitation_id UUID
)
RETURNS TABLE (
    id UUID,
    organization_id UUID,
    invited_email TEXT,
    normalized_email TEXT,
    role TEXT,
    status TEXT,
    expires_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_actor organization_memberships%ROWTYPE;
    v_invitation organization_invitations%ROWTYPE;
    v_now TIMESTAMPTZ := NOW();
    v_changed BOOLEAN := FALSE;
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_invitation
      FROM organization_invitations invitation
     WHERE invitation.id = p_invitation_id
       AND invitation.organization_id = p_organization_id
     FOR UPDATE;
    IF v_invitation.id IS NULL THEN
        RAISE EXCEPTION 'invitation_not_found' USING ERRCODE = 'P0002';
    END IF;

    IF v_actor.role = 'owner' THEN
        NULL;
    ELSIF v_actor.role = 'administrator' THEN
        IF v_invitation.role NOT IN ('supervisor', 'support_agent') THEN
            RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
        END IF;
    ELSE
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    IF v_invitation.status = 'accepted' THEN
        RAISE EXCEPTION 'invitation_already_accepted' USING ERRCODE = '55000';
    END IF;
    IF v_invitation.status IN ('pending', 'expired') THEN
        UPDATE organization_invitations
           SET status = 'revoked',
               revoked_at = v_now,
               updated_at = v_now
         WHERE id = p_invitation_id
        RETURNING * INTO v_invitation;
        v_changed := TRUE;
    END IF;

    IF v_changed THEN
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            v_user_id, p_organization_id, 'invitation_revoked',
            'organization_invitation', v_invitation.id, 'success',
            jsonb_build_object('role', v_invitation.role)
        );
    END IF;

    RETURN QUERY
    SELECT v_invitation.id, v_invitation.organization_id, v_invitation.invited_email,
           v_invitation.normalized_email, v_invitation.role, v_invitation.status,
           v_invitation.expires_at, v_invitation.created_at, v_invitation.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION preview_invitation_by_token_hash(p_token_hash TEXT)
RETURNS TABLE (
    invitation_id UUID,
    organization_id UUID,
    organization_name TEXT,
    invited_email TEXT,
    normalized_email TEXT,
    role TEXT,
    status TEXT,
    expires_at TIMESTAMPTZ
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        invitation.id,
        invitation.organization_id,
        organization.name,
        invitation.invited_email,
        invitation.normalized_email,
        invitation.role,
        invitation.status,
        invitation.expires_at
    FROM organization_invitations invitation
    JOIN organizations organization ON organization.id = invitation.organization_id
    WHERE invitation.token_hash = p_token_hash
    LIMIT 1
$$;

CREATE OR REPLACE FUNCTION accept_organization_invitation_existing(p_token_hash TEXT)
RETURNS TABLE (
    invitation_id UUID,
    organization_id UUID,
    organization_name TEXT,
    membership_id UUID,
    role TEXT,
    state TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_actor_id UUID := app_current_user_id();
    v_invitation organization_invitations%ROWTYPE;
    v_account user_accounts%ROWTYPE;
    v_new_membership_id UUID := gen_random_uuid();
    v_org_name TEXT;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_actor_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_invitation
      FROM organization_invitations invitation
     WHERE invitation.token_hash = p_token_hash
     FOR UPDATE;
    IF v_invitation.id IS NULL THEN
        RAISE EXCEPTION 'invalid_invitation' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'pending' AND v_invitation.expires_at <= v_now THEN
        UPDATE organization_invitations
           SET status = 'expired', updated_at = v_now
         WHERE id = v_invitation.id;
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            NULL, v_invitation.organization_id, 'invitation_expired',
            'organization_invitation', v_invitation.id, 'success', '{}'::jsonb
        );
        RAISE EXCEPTION 'invitation_expired' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'revoked' THEN
        RAISE EXCEPTION 'invitation_revoked' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'accepted' THEN
        RAISE EXCEPTION 'invitation_already_accepted' USING ERRCODE = '55000';
    END IF;
    IF v_invitation.status = 'expired' THEN
        RAISE EXCEPTION 'invitation_expired' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_account FROM user_accounts account WHERE account.id = v_actor_id;
    IF v_account.id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;
    IF v_account.normalized_email <> v_invitation.normalized_email THEN
        RAISE EXCEPTION 'invitation_email_mismatch' USING ERRCODE = '42501';
    END IF;
    IF v_account.email_verified_at IS NULL THEN
        RAISE EXCEPTION 'email_not_verified' USING ERRCODE = '42501';
    END IF;
    IF EXISTS (
        SELECT 1 FROM organization_memberships membership
        WHERE membership.user_account_id = v_actor_id
          AND membership.state IN ('active', 'suspended')
    ) THEN
        RAISE EXCEPTION 'membership_exists' USING ERRCODE = '23505';
    END IF;

    INSERT INTO organization_memberships (
        id, organization_id, user_account_id, role, state, created_at, updated_at
    )
    VALUES (
        v_new_membership_id, v_invitation.organization_id, v_actor_id,
        v_invitation.role, 'active', v_now, v_now
    );

    INSERT INTO supervisor_client_business_assignments (
        id, organization_id, membership_id, client_business_id, created_at
    )
    SELECT gen_random_uuid(), invitation_scope.organization_id, v_new_membership_id,
           invitation_scope.client_business_id, v_now
    FROM organization_invitation_client_businesses invitation_scope
    WHERE invitation_scope.invitation_id = v_invitation.id;

    INSERT INTO team_memberships (
        id, organization_id, team_id, membership_id, state, created_at, updated_at
    )
    SELECT gen_random_uuid(), invitation_scope.organization_id, invitation_scope.team_id,
           v_new_membership_id, 'active', v_now, v_now
    FROM organization_invitation_teams invitation_scope
    WHERE invitation_scope.invitation_id = v_invitation.id;

    UPDATE organization_invitations
       SET status = 'accepted',
           accepted_at = v_now,
           updated_at = v_now
     WHERE id = v_invitation.id;

    SELECT organization.name INTO v_org_name
      FROM organizations organization
     WHERE organization.id = v_invitation.organization_id;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_actor_id, v_invitation.organization_id, 'invitation_accepted',
        'organization_invitation', v_invitation.id, 'success',
        jsonb_build_object('role', v_invitation.role, 'membership_id', v_new_membership_id)
    );

    RETURN QUERY
    SELECT v_invitation.id, v_invitation.organization_id, v_org_name,
           v_new_membership_id, v_invitation.role, 'active'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION accept_organization_invitation_new_account(
    p_token_hash TEXT,
    p_new_user_account_id UUID,
    p_password_hash TEXT
)
RETURNS TABLE (
    invitation_id UUID,
    organization_id UUID,
    organization_name TEXT,
    membership_id UUID,
    role TEXT,
    state TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_invitation organization_invitations%ROWTYPE;
    v_new_membership_id UUID := gen_random_uuid();
    v_org_name TEXT;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF p_new_user_account_id IS NULL OR p_password_hash IS NULL OR p_password_hash = '' THEN
        RAISE EXCEPTION 'invalid_invitation_acceptance' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_invitation
      FROM organization_invitations invitation
     WHERE invitation.token_hash = p_token_hash
     FOR UPDATE;
    IF v_invitation.id IS NULL THEN
        RAISE EXCEPTION 'invalid_invitation' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'pending' AND v_invitation.expires_at <= v_now THEN
        UPDATE organization_invitations
           SET status = 'expired', updated_at = v_now
         WHERE id = v_invitation.id;
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            NULL, v_invitation.organization_id, 'invitation_expired',
            'organization_invitation', v_invitation.id, 'success', '{}'::jsonb
        );
        RAISE EXCEPTION 'invitation_expired' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'revoked' THEN
        RAISE EXCEPTION 'invitation_revoked' USING ERRCODE = '22023';
    END IF;
    IF v_invitation.status = 'accepted' THEN
        RAISE EXCEPTION 'invitation_already_accepted' USING ERRCODE = '55000';
    END IF;
    IF v_invitation.status = 'expired' THEN
        RAISE EXCEPTION 'invitation_expired' USING ERRCODE = '22023';
    END IF;

    IF EXISTS (
        SELECT 1 FROM user_accounts account
        WHERE account.id = p_new_user_account_id
           OR account.normalized_email = v_invitation.normalized_email
    ) THEN
        RAISE EXCEPTION 'existing_account_requires_login' USING ERRCODE = '42501';
    END IF;

    INSERT INTO user_accounts (
        id, email, normalized_email, password_hash, email_verified_at, created_at, updated_at
    )
    VALUES (
        p_new_user_account_id,
        v_invitation.invited_email,
        v_invitation.normalized_email,
        p_password_hash,
        v_now,
        v_now,
        v_now
    );

    INSERT INTO organization_memberships (
        id, organization_id, user_account_id, role, state, created_at, updated_at
    )
    VALUES (
        v_new_membership_id, v_invitation.organization_id, p_new_user_account_id,
        v_invitation.role, 'active', v_now, v_now
    );

    INSERT INTO supervisor_client_business_assignments (
        id, organization_id, membership_id, client_business_id, created_at
    )
    SELECT gen_random_uuid(), invitation_scope.organization_id, v_new_membership_id,
           invitation_scope.client_business_id, v_now
    FROM organization_invitation_client_businesses invitation_scope
    WHERE invitation_scope.invitation_id = v_invitation.id;

    INSERT INTO team_memberships (
        id, organization_id, team_id, membership_id, state, created_at, updated_at
    )
    SELECT gen_random_uuid(), invitation_scope.organization_id, invitation_scope.team_id,
           v_new_membership_id, 'active', v_now, v_now
    FROM organization_invitation_teams invitation_scope
    WHERE invitation_scope.invitation_id = v_invitation.id;

    UPDATE organization_invitations
       SET status = 'accepted',
           accepted_at = v_now,
           updated_at = v_now
     WHERE id = v_invitation.id;

    SELECT organization.name INTO v_org_name
      FROM organizations organization
     WHERE organization.id = v_invitation.organization_id;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES
        (p_new_user_account_id, NULL, 'account_registration_accepted',
         'user_account', p_new_user_account_id, 'success', '{}'::jsonb),
        (p_new_user_account_id, NULL, 'email_verification_completed',
         'user_account', p_new_user_account_id, 'success', '{}'::jsonb),
        (p_new_user_account_id, v_invitation.organization_id, 'invitation_accepted',
         'organization_invitation', v_invitation.id, 'success',
         jsonb_build_object('role', v_invitation.role, 'membership_id', v_new_membership_id));

    RETURN QUERY
    SELECT v_invitation.id, v_invitation.organization_id, v_org_name,
           v_new_membership_id, v_invitation.role, 'active'::TEXT;
END;
$$;

-- ---------------------------------------------------------------------------
-- Membership role and state administration
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION update_organization_membership_role(
    p_organization_id UUID,
    p_membership_id UUID,
    p_new_role TEXT
)
RETURNS TABLE (
    membership_id UUID,
    organization_id UUID,
    user_account_id UUID,
    email TEXT,
    role TEXT,
    state TEXT,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_actor organization_memberships%ROWTYPE;
    v_target organization_memberships%ROWTYPE;
    v_email TEXT;
    v_old_role TEXT;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;
    IF p_new_role IS NULL OR p_new_role NOT IN ('owner', 'administrator', 'supervisor', 'support_agent') THEN
        RAISE EXCEPTION 'invalid_membership_role' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_target
      FROM organization_memberships membership
     WHERE membership.id = p_membership_id
       AND membership.organization_id = p_organization_id
     FOR UPDATE;
    IF v_target.id IS NULL THEN
        RAISE EXCEPTION 'membership_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_target.state <> 'active' THEN
        RAISE EXCEPTION 'membership_not_active' USING ERRCODE = '55000';
    END IF;
    IF v_actor.role = 'administrator'
       AND (
           v_target.role IN ('owner', 'administrator')
           OR p_new_role IN ('owner', 'administrator')
       ) THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    IF v_target.role = p_new_role THEN
        SELECT account.email INTO v_email FROM user_accounts account WHERE account.id = v_target.user_account_id;
        RETURN QUERY
        SELECT v_target.id, v_target.organization_id, v_target.user_account_id, v_email,
               v_target.role, v_target.state, v_target.updated_at;
        RETURN;
    END IF;

    IF p_new_role = 'supervisor' AND EXISTS (
        SELECT 1 FROM team_memberships tm
        WHERE tm.membership_id = v_target.id AND tm.state = 'active'
    ) THEN
        RAISE EXCEPTION 'scope_conflict' USING ERRCODE = '23514';
    END IF;
    IF p_new_role <> 'supervisor' AND EXISTS (
        SELECT 1 FROM supervisor_client_business_assignments assignment
        WHERE assignment.membership_id = v_target.id AND assignment.removed_at IS NULL
    ) THEN
        RAISE EXCEPTION 'scope_conflict' USING ERRCODE = '23514';
    END IF;

    IF v_target.role = 'owner' AND p_new_role <> 'owner' THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('organization_owner:' || p_organization_id::TEXT, 0));
        IF NOT EXISTS (
            SELECT 1 FROM organization_memberships membership
            WHERE membership.organization_id = p_organization_id
              AND membership.id <> v_target.id
              AND membership.role = 'owner'
              AND membership.state = 'active'
        ) THEN
            RAISE EXCEPTION 'last_active_owner' USING ERRCODE = '23514';
        END IF;
    END IF;

    v_old_role := v_target.role;

    UPDATE organization_memberships
       SET role = p_new_role, updated_at = v_now
     WHERE id = v_target.id
    RETURNING * INTO v_target;

    SELECT account.email INTO v_email FROM user_accounts account WHERE account.id = v_target.user_account_id;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, p_organization_id, 'membership_role_changed',
        'organization_membership', v_target.id, 'success',
        jsonb_build_object('previous_role', v_old_role, 'new_role', p_new_role, 'membership_id', v_target.id)
    );

    IF p_new_role = 'owner' THEN
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            v_user_id, p_organization_id, 'owner_promoted',
            'organization_membership', v_target.id, 'success',
            jsonb_build_object('previous_role', v_old_role, 'new_role', 'owner', 'membership_id', v_target.id)
        );
    END IF;
    IF v_old_role = 'owner' AND p_new_role <> 'owner' THEN
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            v_user_id, p_organization_id, 'owner_demoted',
            'organization_membership', v_target.id, 'success',
            jsonb_build_object('previous_role', 'owner', 'new_role', p_new_role, 'membership_id', v_target.id)
        );
    END IF;

    RETURN QUERY
    SELECT v_target.id, v_target.organization_id, v_target.user_account_id, v_email,
           v_target.role, v_target.state, v_target.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION update_organization_membership_state(
    p_organization_id UUID,
    p_membership_id UUID,
    p_new_state TEXT
)
RETURNS TABLE (
    membership_id UUID,
    organization_id UUID,
    user_account_id UUID,
    email TEXT,
    role TEXT,
    state TEXT,
    updated_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_current_user_id();
    v_actor organization_memberships%ROWTYPE;
    v_target organization_memberships%ROWTYPE;
    v_email TEXT;
    v_previous_state TEXT;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;
    IF p_new_state IS NULL OR p_new_state NOT IN ('active', 'suspended', 'removed') THEN
        RAISE EXCEPTION 'invalid_membership_state' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_actor
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active';
    IF v_actor.id IS NULL OR v_actor.role NOT IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_target
      FROM organization_memberships membership
     WHERE membership.id = p_membership_id
       AND membership.organization_id = p_organization_id
     FOR UPDATE;
    IF v_target.id IS NULL THEN
        RAISE EXCEPTION 'membership_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_actor.role = 'administrator' AND v_target.role IN ('owner', 'administrator') THEN
        RAISE EXCEPTION 'forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_target.state = 'removed' AND p_new_state <> 'removed' THEN
        RAISE EXCEPTION 'membership_removed_terminal' USING ERRCODE = '23514';
    END IF;

    IF v_target.role = 'owner' AND v_target.state = 'active' AND p_new_state <> 'active' THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('organization_owner:' || p_organization_id::TEXT, 0));
        IF NOT EXISTS (
            SELECT 1 FROM organization_memberships membership
            WHERE membership.organization_id = p_organization_id
              AND membership.id <> v_target.id
              AND membership.role = 'owner'
              AND membership.state = 'active'
        ) THEN
            RAISE EXCEPTION 'last_active_owner' USING ERRCODE = '23514';
        END IF;
    END IF;

    v_previous_state := v_target.state;
    IF v_previous_state = p_new_state THEN
        SELECT account.email INTO v_email FROM user_accounts account WHERE account.id = v_target.user_account_id;
        RETURN QUERY
        SELECT v_target.id, v_target.organization_id, v_target.user_account_id, v_email,
               v_target.role, v_target.state, v_target.updated_at;
        RETURN;
    END IF;

    UPDATE organization_memberships
       SET state = p_new_state, updated_at = v_now
     WHERE id = v_target.id
    RETURNING * INTO v_target;

    SELECT account.email INTO v_email FROM user_accounts account WHERE account.id = v_target.user_account_id;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        v_user_id, p_organization_id,
        CASE p_new_state
            WHEN 'suspended' THEN 'membership_suspended'
            WHEN 'removed' THEN 'membership_removed'
            ELSE 'membership_reactivated'
        END,
        'organization_membership', v_target.id, 'success',
        jsonb_build_object(
            'previous_state', v_previous_state,
            'new_state', p_new_state,
            'role', v_target.role,
            'membership_id', v_target.id
        )
    );

    IF p_new_state IN ('suspended', 'removed') THEN
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            v_user_id, p_organization_id, 'session_revoked',
            'user_account', v_target.user_account_id, 'success',
            jsonb_build_object('reason_code', 'membership_state_changed', 'membership_id', v_target.id)
        );
    END IF;

    RETURN QUERY
    SELECT v_target.id, v_target.organization_id, v_target.user_account_id, v_email,
           v_target.role, v_target.state, v_target.updated_at;
END;
$$;

CREATE OR REPLACE FUNCTION expire_organization_invitations()
RETURNS INTEGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_invitation RECORD;
    v_count INTEGER := 0;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    FOR v_invitation IN
        SELECT invitation.id, invitation.organization_id
        FROM organization_invitations invitation
        WHERE invitation.status = 'pending'
          AND invitation.expires_at <= v_now
        FOR UPDATE SKIP LOCKED
    LOOP
        UPDATE organization_invitations
           SET status = 'expired', updated_at = v_now
         WHERE id = v_invitation.id;
        INSERT INTO audit_events (
            actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
        )
        VALUES (
            NULL, v_invitation.organization_id, 'invitation_expired',
            'organization_invitation', v_invitation.id, 'success', '{}'::jsonb
        );
        v_count := v_count + 1;
    END LOOP;
    RETURN v_count;
END;
$$;

-- ---------------------------------------------------------------------------
-- Narrow runtime privileges
-- ---------------------------------------------------------------------------

GRANT SELECT ON client_businesses TO omicx_app;
GRANT SELECT ON teams TO omicx_app;
GRANT SELECT ON team_memberships TO omicx_app;
GRANT SELECT ON supervisor_client_business_assignments TO omicx_app;
GRANT SELECT (
    id, organization_id, invited_email, normalized_email, role, status,
    expires_at, accepted_at, revoked_at, created_by_membership_id, created_at, updated_at
) ON organization_invitations TO omicx_app;
GRANT SELECT ON organization_invitation_client_businesses TO omicx_app;
GRANT SELECT ON organization_invitation_teams TO omicx_app;

GRANT EXECUTE ON FUNCTION app_has_org_role(UUID, TEXT[]) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_client_business(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_team(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_team_membership(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_supervisor_assignment(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_invitation_by_id(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_user_account(UUID) TO omicx_app;

GRANT EXECUTE ON FUNCTION create_client_business(TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION update_client_business(UUID, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION create_team(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION update_team(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION assign_team_membership(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION deactivate_team_membership(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION assign_supervisor_client_business(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION remove_supervisor_client_business(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION create_organization_invitation(UUID, TEXT, TEXT, TEXT, TEXT, UUID[], UUID[]) TO omicx_app;
GRANT EXECUTE ON FUNCTION resend_organization_invitation(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION revoke_organization_invitation(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION preview_invitation_by_token_hash(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION accept_organization_invitation_existing(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION accept_organization_invitation_new_account(TEXT, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION update_organization_membership_role(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION update_organization_membership_state(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION expire_organization_invitations() TO omicx_app;

REVOKE ALL ON FUNCTION enforce_last_active_owner() FROM PUBLIC;
REVOKE ALL ON FUNCTION validate_team_membership_row() FROM PUBLIC;
REVOKE ALL ON FUNCTION validate_supervisor_assignment_row() FROM PUBLIC;
REVOKE ALL ON FUNCTION app_has_org_role(UUID, TEXT[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_client_business(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_team(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_team_membership(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_supervisor_assignment(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_invitation_by_id(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_user_account(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION create_client_business(TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION update_client_business(UUID, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION create_team(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION update_team(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION assign_team_membership(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION deactivate_team_membership(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION assign_supervisor_client_business(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION remove_supervisor_client_business(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION create_organization_invitation(UUID, TEXT, TEXT, TEXT, TEXT, UUID[], UUID[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION resend_organization_invitation(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION revoke_organization_invitation(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION preview_invitation_by_token_hash(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION accept_organization_invitation_existing(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION accept_organization_invitation_new_account(TEXT, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION update_organization_membership_role(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION update_organization_membership_state(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION expire_organization_invitations() FROM PUBLIC;
REVOKE ALL ON TABLE client_businesses, teams, team_memberships,
    supervisor_client_business_assignments, organization_invitations,
    organization_invitation_client_businesses, organization_invitation_teams FROM PUBLIC;
