-- Hardening follow-up for Step 03 invitation/workspace functions.
-- Fixes qualified references, serializes the last-active-Owner invariant,
-- and reconciles dependent active scopes on membership suspension/removal
-- while retaining historical records and audit events.

CREATE OR REPLACE FUNCTION enforce_last_active_owner()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_other_owner UUID;
    v_has_other_owner BOOLEAN := FALSE;
BEGIN
    IF OLD.role = 'owner'
       AND OLD.state = 'active'
       AND (
           TG_OP = 'DELETE'
           OR NEW.role <> 'owner'
           OR NEW.state <> 'active'
       ) THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('organization_owner:' || OLD.organization_id::TEXT, 0));
        -- Lock every other active Owner row. Under READ COMMITTED a row
        -- updated by a concurrent transaction is rechecked after the lock
        -- wait, so concurrent demotions/suspensions cannot both observe each
        -- other as active and leave the Organization without an Owner.
        FOR v_other_owner IN
            SELECT membership.id
            FROM organization_memberships membership
            WHERE membership.organization_id = OLD.organization_id
              AND membership.id <> OLD.id
              AND membership.role = 'owner'
              AND membership.state = 'active'
            FOR UPDATE
        LOOP
            v_has_other_owner := TRUE;
        END LOOP;
        IF NOT v_has_other_owner THEN
            RAISE EXCEPTION 'last_active_owner' USING ERRCODE = '23514';
        END IF;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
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
       OR NOT EXISTS (SELECT 1 FROM pg_timezone_names AS timezone_name WHERE timezone_name.name = v_timezone) THEN
        RAISE EXCEPTION 'invalid_timezone' USING ERRCODE = '22023';
    END IF;

    UPDATE client_businesses AS business
       SET name = v_name,
           timezone = v_timezone,
           updated_at = v_updated_at
     WHERE business.id = p_client_business_id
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

    UPDATE teams AS team
       SET name = v_name,
           updated_at = v_updated_at
     WHERE team.id = p_team_id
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

    UPDATE team_memberships AS team_membership
       SET state = 'inactive',
           ended_at = v_now,
           end_reason = 'deactivated',
           updated_at = v_now
     WHERE team_membership.id = p_team_membership_id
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
        UPDATE organization_invitations AS expired_invitation
           SET status = 'expired',
               updated_at = v_now
         WHERE expired_invitation.id = v_expired.id;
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

    UPDATE organization_invitations AS invitation
       SET token_hash = p_token_hash,
           status = 'pending',
           expires_at = v_expires_at,
           accepted_at = NULL,
           revoked_at = NULL,
           updated_at = v_now
     WHERE invitation.id = p_invitation_id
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
        UPDATE organization_invitations AS revoked_invitation
           SET status = 'revoked',
               revoked_at = v_now,
               updated_at = v_now
         WHERE revoked_invitation.id = p_invitation_id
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
    v_scope RECORD;
    v_assignment RECORD;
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

    -- Suspension and removal deactivate active Team Memberships and end
    -- active Supervisor assignments without deleting history.
    IF p_new_state IN ('suspended', 'removed') THEN
        FOR v_scope IN
            SELECT team_membership.id, team_membership.team_id
            FROM team_memberships team_membership
            WHERE team_membership.membership_id = v_target.id
              AND team_membership.organization_id = p_organization_id
              AND team_membership.state = 'active'
            ORDER BY team_membership.id
            FOR UPDATE
        LOOP
            UPDATE team_memberships AS team_membership
               SET state = CASE WHEN p_new_state = 'removed' THEN 'removed' ELSE 'inactive' END,
                   ended_at = v_now,
                   end_reason = CASE WHEN p_new_state = 'removed' THEN 'removed' ELSE 'deactivated' END,
                   updated_at = v_now
             WHERE team_membership.id = v_scope.id;

            INSERT INTO audit_events (
                actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
            )
            VALUES (
                v_user_id, p_organization_id, 'team_membership_deactivated',
                'team_membership', v_scope.id, 'success',
                jsonb_build_object(
                    'team_id', v_scope.team_id,
                    'membership_id', v_target.id,
                    'reason', p_new_state
                )
            );
        END LOOP;

        FOR v_assignment IN
            SELECT assignment.id, assignment.client_business_id
            FROM supervisor_client_business_assignments assignment
            WHERE assignment.membership_id = v_target.id
              AND assignment.organization_id = p_organization_id
              AND assignment.removed_at IS NULL
            ORDER BY assignment.id
            FOR UPDATE
        LOOP
            UPDATE supervisor_client_business_assignments AS assignment
               SET removed_at = v_now,
                   removed_by_user_account_id = v_user_id
             WHERE assignment.id = v_assignment.id;

            INSERT INTO audit_events (
                actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
            )
            VALUES (
                v_user_id, p_organization_id, 'supervisor_assignment_removed',
                'supervisor_assignment', v_assignment.id, 'success',
                jsonb_build_object(
                    'membership_id', v_target.id,
                    'client_business_id', v_assignment.client_business_id,
                    'reason', p_new_state
                )
            );
        END LOOP;
    END IF;

    v_previous_state := v_target.state;    IF v_previous_state = p_new_state THEN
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


