-- Forward hardening for Step 03:
-- * persist expired-invitation status before acceptance fails, so an invalid
--   attempt does not roll back the lifecycle transition or its audit event;
-- * reject inactive Team Membership / already-removed assignment inserts that
--   bypass the normal service workflow.

CREATE OR REPLACE FUNCTION expire_organization_invitation_by_token_hash(p_token_hash TEXT)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_invitation organization_invitations%ROWTYPE;
    v_now TIMESTAMPTZ := NOW();
BEGIN
    UPDATE organization_invitations AS invitation
       SET status = 'expired',
           updated_at = v_now
     WHERE invitation.token_hash = p_token_hash
       AND invitation.status = 'pending'
       AND invitation.expires_at <= v_now
    RETURNING * INTO v_invitation;

    IF v_invitation.id IS NULL THEN
        RETURN FALSE;
    END IF;

    INSERT INTO audit_events (
        actor_user_id, organization_id, action, target_type, target_id, outcome, metadata
    )
    VALUES (
        NULL, v_invitation.organization_id, 'invitation_expired',
        'organization_invitation', v_invitation.id, 'success', '{}'::jsonb
    );
    RETURN TRUE;
END;
$$;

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
    IF TG_OP = 'INSERT' AND NEW.state <> 'active' THEN
        RAISE EXCEPTION 'team_membership_insert_must_be_active' USING ERRCODE = '23514';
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
    IF TG_OP = 'UPDATE' AND NEW.removed_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'INSERT' AND NEW.removed_at IS NOT NULL THEN
        RAISE EXCEPTION 'supervisor_assignment_insert_must_be_active' USING ERRCODE = '23514';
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

REVOKE ALL ON FUNCTION expire_organization_invitation_by_token_hash(TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION expire_organization_invitation_by_token_hash(TEXT) TO omicx_app;
REVOKE ALL ON FUNCTION validate_team_membership_row() FROM PUBLIC;
REVOKE ALL ON FUNCTION validate_supervisor_assignment_row() FROM PUBLIC;
