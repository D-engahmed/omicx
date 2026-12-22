-- Forward-only fix for Step 03 Client Business timezone validation.
-- In PL/pgSQL, RETURNS TABLE output column "name" collides with the
-- unqualified catalog column pg_timezone_names.name. Qualify the catalog
-- reference without changing validation, authorization, audit, or return
-- behavior. Ownership and existing grants are preserved.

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
    IF NOT EXISTS (
        SELECT 1
          FROM pg_timezone_names AS timezone_name
         WHERE timezone_name.name = v_timezone
    ) THEN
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

REVOKE ALL ON FUNCTION create_client_business(TEXT, TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION create_client_business(TEXT, TEXT) TO omicx_app;
