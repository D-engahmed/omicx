-- Step 04: Channel management, activation lifecycle, and public Website Chat
-- session/message functions. All mutations validate server-side authorization
-- or Visitor Token scope and are owned by the migration role with a pinned
-- search_path.

-- ---------------------------------------------------------------------------
-- Internal helpers
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_require_user_id()
RETURNS UUID
LANGUAGE PLPGSQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user UUID := app_current_user_id();
BEGIN
    IF v_user IS NULL THEN
        RAISE EXCEPTION 'invalid_session' USING ERRCODE = '28000';
    END IF;
    RETURN v_user;
END;
$$;

CREATE OR REPLACE FUNCTION app_channel_manager_membership_id(
    p_organization_id UUID,
    p_channel_connection_id UUID
)
RETURNS UUID
LANGUAGE PLPGSQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_membership_id UUID;
BEGIN
    PERFORM app_require_user_id();
    SELECT membership.id
      INTO v_membership_id
      FROM organization_memberships membership
     WHERE membership.organization_id = p_organization_id
       AND membership.user_account_id = app_current_user_id()
       AND membership.state = 'active'
       AND membership.role IN ('owner', 'administrator');
    IF v_membership_id IS NULL THEN
        RAISE EXCEPTION 'channel_management_forbidden' USING ERRCODE = '42501';
    END IF;
    RETURN v_membership_id;
END;
$$;

CREATE OR REPLACE FUNCTION app_write_audit(
    p_organization_id UUID,
    p_action TEXT,
    p_target_type TEXT,
    p_target_id UUID,
    p_metadata JSONB DEFAULT '{}'::jsonb
)
RETURNS UUID
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_id UUID := gen_random_uuid();
BEGIN
    INSERT INTO audit_events (
        id,
        actor_user_id,
        organization_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata
    )
    VALUES (
        v_id,
        app_current_user_id(),
        p_organization_id,
        p_action,
        p_target_type,
        p_target_id,
        'success',
        COALESCE(p_metadata, '{}'::jsonb)
    );
    RETURN v_id;
END;
$$;

CREATE OR REPLACE FUNCTION app_validate_reason_code(p_reason_code TEXT)
RETURNS TEXT
LANGUAGE PLPGSQL
IMMUTABLE
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF p_reason_code IS NULL OR p_reason_code !~ '^[a-z][a-z0-9_]{2,63}$' THEN
        RAISE EXCEPTION 'invalid_reason_code' USING ERRCODE = '22023';
    END IF;
    RETURN p_reason_code;
END;
$$;

CREATE OR REPLACE FUNCTION channel_has_credentials(p_channel_connection_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT app_can_read_channel_connection(p_channel_connection_id)
       AND EXISTS (
           SELECT 1 FROM channel_credentials credential
           WHERE credential.channel_connection_id = p_channel_connection_id
       )
$$;

-- ---------------------------------------------------------------------------
-- Channel administration
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION channel_create(
    p_client_business_id UUID,
    p_channel_type TEXT,
    p_display_name TEXT,
    p_default_team_id UUID
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_actor_id UUID := app_require_user_id();
    v_business RECORD;
    v_team RECORD;
    v_channel channel_connections;
BEGIN
    SELECT business.organization_id, business.lifecycle_state
      INTO v_business
      FROM client_businesses business
     WHERE business.id = p_client_business_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'client_business_not_found' USING ERRCODE = 'P0002';
    END IF;

    PERFORM app_channel_manager_membership_id(v_business.organization_id, NULL);

    IF v_business.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'client_business_inactive' USING ERRCODE = '22023';
    END IF;

    IF p_channel_type IS NULL OR p_channel_type NOT IN ('website_chat', 'whatsapp') THEN
        RAISE EXCEPTION 'invalid_channel_type' USING ERRCODE = '22023';
    END IF;

    IF p_display_name IS NULL
       OR btrim(p_display_name) <> p_display_name
       OR char_length(p_display_name) NOT BETWEEN 2 AND 120
       OR p_display_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_channel_display_name' USING ERRCODE = '22023';
    END IF;

    SELECT team.organization_id, team.client_business_id, team.lifecycle_state
      INTO v_team
      FROM teams team
     WHERE team.id = p_default_team_id
       AND team.organization_id = v_business.organization_id
       AND team.client_business_id = p_client_business_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'team_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_team.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'team_inactive' USING ERRCODE = '22023';
    END IF;

    BEGIN
        INSERT INTO channel_connections (
            organization_id,
            client_business_id,
            channel_type,
            display_name,
            default_team_id
        )
        VALUES (
            v_business.organization_id,
            p_client_business_id,
            p_channel_type,
            p_display_name,
            p_default_team_id
        )
        RETURNING * INTO v_channel;
    EXCEPTION WHEN unique_violation THEN
        RAISE EXCEPTION 'channel_already_exists' USING ERRCODE = '23505';
    END;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_created',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'team_id', v_channel.default_team_id,
            'channel_type', v_channel.channel_type
        )
    );

    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_update(
    p_channel_connection_id UUID,
    p_display_name TEXT,
    p_default_team_id UUID
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_team RECORD;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;

    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);

    IF v_channel.lifecycle_state = 'disconnected' THEN
        RAISE EXCEPTION 'channel_disconnected' USING ERRCODE = '55000';
    END IF;
    IF p_display_name IS NULL
       OR btrim(p_display_name) <> p_display_name
       OR char_length(p_display_name) NOT BETWEEN 2 AND 120
       OR p_display_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_channel_display_name' USING ERRCODE = '22023';
    END IF;

    SELECT team.lifecycle_state INTO v_team
      FROM teams team
     WHERE team.id = p_default_team_id
       AND team.organization_id = v_channel.organization_id
       AND team.client_business_id = v_channel.client_business_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'team_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_team.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'team_inactive' USING ERRCODE = '22023';
    END IF;

    UPDATE channel_connections
       SET display_name = p_display_name,
           default_team_id = p_default_team_id,
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_updated',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'team_id', v_channel.default_team_id
        )
    );

    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_configure_website_chat(
    p_channel_connection_id UUID,
    p_widget_display_name TEXT,
    p_primary_color TEXT,
    p_welcome_message TEXT,
    p_logo_url TEXT
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.channel_type <> 'website_chat' THEN
        RAISE EXCEPTION 'invalid_channel_type' USING ERRCODE = '22023';
    END IF;
    IF v_channel.lifecycle_state = 'disconnected' THEN
        RAISE EXCEPTION 'channel_disconnected' USING ERRCODE = '55000';
    END IF;

    IF p_widget_display_name IS NULL
       OR btrim(p_widget_display_name) <> p_widget_display_name
       OR char_length(p_widget_display_name) NOT BETWEEN 2 AND 80
       OR p_widget_display_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_widget_display_name' USING ERRCODE = '22023';
    END IF;
    IF p_primary_color IS NULL OR p_primary_color !~ '^#[0-9A-F]{6}$' THEN
        RAISE EXCEPTION 'invalid_widget_primary_color' USING ERRCODE = '22023';
    END IF;
    IF p_welcome_message IS NULL
       OR btrim(p_welcome_message) <> p_welcome_message
       OR char_length(p_welcome_message) NOT BETWEEN 1 AND 500
       OR translate(p_welcome_message, E'\n\t', '') ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_widget_welcome_message' USING ERRCODE = '22023';
    END IF;
    IF p_logo_url IS NOT NULL AND (
        char_length(p_logo_url) > 500
        OR p_logo_url !~ '^https://'
        OR p_logo_url ~ '[[:cntrl:]]'
        OR p_logo_url ~ '[[:space:]]'
    ) THEN
        RAISE EXCEPTION 'invalid_widget_logo_url' USING ERRCODE = '22023';
    END IF;

    UPDATE channel_connections
       SET widget_display_name = p_widget_display_name,
           widget_primary_color = p_primary_color,
           widget_welcome_message = p_welcome_message,
           widget_logo_url = p_logo_url,
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_configuration_updated',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'channel_type', v_channel.channel_type
        )
    );

    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_set_allowed_origins(
    p_channel_connection_id UUID,
    p_origins TEXT[]
)
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_origin TEXT;
    v_count INT := 0;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.channel_type <> 'website_chat' THEN
        RAISE EXCEPTION 'invalid_channel_type' USING ERRCODE = '22023';
    END IF;
    IF v_channel.lifecycle_state = 'disconnected' THEN
        RAISE EXCEPTION 'channel_disconnected' USING ERRCODE = '55000';
    END IF;

    IF p_origins IS NULL OR cardinality(p_origins) < 1 THEN
        RAISE EXCEPTION 'allowed_origin_required' USING ERRCODE = '22023';
    END IF;
    IF cardinality(p_origins) > 10 THEN
        RAISE EXCEPTION 'channel_origin_limit' USING ERRCODE = '22023';
    END IF;
    IF (SELECT COUNT(DISTINCT origin_value) FROM unnest(p_origins) AS origin_value)
        <> cardinality(p_origins) THEN
        RAISE EXCEPTION 'duplicate_allowed_origin' USING ERRCODE = '22023';
    END IF;

    FOREACH v_origin IN ARRAY p_origins LOOP
        IF v_origin IS NULL
           OR char_length(v_origin) NOT BETWEEN 8 AND 255
           OR v_origin !~ '^https://[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?$' THEN
            RAISE EXCEPTION 'invalid_allowed_origin' USING ERRCODE = '22023';
        END IF;
    END LOOP;

    DELETE FROM channel_allowed_origins
     WHERE channel_connection_id = v_channel.id;

    FOREACH v_origin IN ARRAY p_origins LOOP
        INSERT INTO channel_allowed_origins (
            organization_id, channel_connection_id, origin
        )
        VALUES (v_channel.organization_id, v_channel.id, v_origin);
        v_count := v_count + 1;
    END LOOP;

    UPDATE channel_connections
       SET updated_at = NOW()
     WHERE id = v_channel.id;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_origins_updated',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'reason_code', 'configured'
        )
    );

    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION channel_configure_whatsapp(
    p_channel_connection_id UUID,
    p_phone_number_id TEXT,
    p_waba_id TEXT,
    p_ciphertext BYTEA,
    p_nonce BYTEA,
    p_key_id TEXT
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.channel_type <> 'whatsapp' THEN
        RAISE EXCEPTION 'invalid_channel_type' USING ERRCODE = '22023';
    END IF;
    IF v_channel.lifecycle_state NOT IN ('draft', 'pending_verification') THEN
        RAISE EXCEPTION 'channel_state_conflict' USING ERRCODE = '55000';
    END IF;
    IF p_phone_number_id IS NULL OR p_phone_number_id !~ '^[0-9]{5,32}$' THEN
        RAISE EXCEPTION 'invalid_whatsapp_phone_number_id' USING ERRCODE = '22023';
    END IF;
    IF p_waba_id IS NULL OR p_waba_id !~ '^[0-9]{5,32}$' THEN
        RAISE EXCEPTION 'invalid_whatsapp_waba_id' USING ERRCODE = '22023';
    END IF;
    IF p_ciphertext IS NULL OR octet_length(p_ciphertext) NOT BETWEEN 16 AND 16384
       OR p_nonce IS NULL OR octet_length(p_nonce) <> 12
       OR p_key_id IS NULL OR p_key_id !~ '^[A-Za-z0-9._-]{1,64}$' THEN
        RAISE EXCEPTION 'invalid_channel_credentials' USING ERRCODE = '22023';
    END IF;

    IF v_channel.lifecycle_state = 'pending_verification' THEN
        UPDATE channel_activation_tests
           SET status = 'cancelled',
               failure_code = 'configuration_changed',
               completed_at = NOW(),
               updated_at = NOW()
         WHERE channel_connection_id = v_channel.id
           AND status IN ('pending', 'code_received');
    END IF;

    BEGIN
        UPDATE channel_connections
           SET whatsapp_phone_number_id = p_phone_number_id,
               whatsapp_waba_id = p_waba_id,
               lifecycle_state = 'draft',
               updated_at = NOW()
         WHERE id = v_channel.id
         RETURNING * INTO v_channel;
    EXCEPTION WHEN unique_violation THEN
        RAISE EXCEPTION 'whatsapp_number_already_connected' USING ERRCODE = '23505';
    END;

    INSERT INTO channel_credentials (
        channel_connection_id,
        organization_id,
        ciphertext,
        nonce,
        key_id
    )
    VALUES (
        v_channel.id,
        v_channel.organization_id,
        p_ciphertext,
        p_nonce,
        p_key_id
    )
    ON CONFLICT (channel_connection_id) DO UPDATE
       SET ciphertext = EXCLUDED.ciphertext,
           nonce = EXCLUDED.nonce,
           key_id = EXCLUDED.key_id,
           updated_at = NOW();

    PERFORM app_write_audit(
        v_channel.organization_id,
        'whatsapp_credentials_updated',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'channel_type', v_channel.channel_type
        )
    );

    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_start_verification(
    p_channel_connection_id UUID,
    p_test_phone TEXT,
    p_code_hash TEXT
)
RETURNS TABLE (activation_test_id UUID, expires_at TIMESTAMPTZ)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_actor_membership_id UUID;
    v_business_state TEXT;
    v_team_state TEXT;
    v_test_id UUID;
    v_expires_at TIMESTAMPTZ;
    v_expires_hours INT;
    v_test_phone TEXT := NULLIF(btrim(COALESCE(p_test_phone, '')), '');
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    v_actor_membership_id := app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);

    IF v_channel.lifecycle_state NOT IN ('draft', 'pending_verification') THEN
        RAISE EXCEPTION 'channel_state_conflict' USING ERRCODE = '55000';
    END IF;

    SELECT business.lifecycle_state, team.lifecycle_state
      INTO v_business_state, v_team_state
      FROM client_businesses business
      JOIN teams team
        ON team.organization_id = business.organization_id
       AND team.client_business_id = business.id
     WHERE business.organization_id = v_channel.organization_id
       AND business.id = v_channel.client_business_id
       AND team.id = v_channel.default_team_id;
    IF v_business_state IS DISTINCT FROM 'active' OR v_team_state IS DISTINCT FROM 'active' THEN
        RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
    END IF;

    IF v_channel.channel_type = 'website_chat' THEN
        IF v_channel.widget_display_name IS NULL
           OR v_channel.widget_primary_color IS NULL
           OR v_channel.widget_welcome_message IS NULL
           OR NOT EXISTS (
               SELECT 1 FROM channel_allowed_origins origin
               WHERE origin.channel_connection_id = v_channel.id
           ) THEN
            RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
        END IF;
        v_expires_hours := 24;
    ELSE
        IF NOT EXISTS (
            SELECT 1 FROM channel_credentials credential
            WHERE credential.channel_connection_id = v_channel.id
        ) OR v_channel.whatsapp_phone_number_id IS NULL
           OR v_channel.whatsapp_waba_id IS NULL THEN
            RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
        END IF;
        IF v_test_phone IS NULL OR v_test_phone !~ '^[0-9]{8,15}$' THEN
            RAISE EXCEPTION 'invalid_test_recipient_phone' USING ERRCODE = '22023';
        END IF;
        IF p_code_hash IS NULL OR p_code_hash !~ '^[A-Za-z0-9_-]{43}$' THEN
            RAISE EXCEPTION 'invalid_activation_code' USING ERRCODE = '22023';
        END IF;
        v_expires_hours := 1;
    END IF;

    UPDATE channel_activation_tests
       SET status = 'cancelled',
           failure_code = 'verification_restarted',
           completed_at = NOW(),
           updated_at = NOW()
     WHERE channel_connection_id = v_channel.id
       AND status IN ('pending', 'code_received');

    IF v_channel.channel_type = 'whatsapp' THEN
        v_expires_at := NOW() + INTERVAL '10 minutes';
        INSERT INTO channel_activation_tests (
            organization_id,
            client_business_id,
            channel_connection_id,
            channel_type,
            test_recipient_phone,
            code_hash,
            created_by_membership_id,
            expires_at
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_channel.id,
            v_channel.channel_type,
            v_test_phone,
            p_code_hash,
            v_actor_membership_id,
            v_expires_at
        )
        RETURNING id INTO v_test_id;
    ELSE
        v_expires_at := NOW() + make_interval(hours => v_expires_hours);
        INSERT INTO channel_activation_tests (
            organization_id,
            client_business_id,
            channel_connection_id,
            channel_type,
            created_by_membership_id,
            expires_at
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_channel.id,
            v_channel.channel_type,
            v_actor_membership_id,
            v_expires_at
        )
        RETURNING id INTO v_test_id;
    END IF;

    UPDATE channel_connections
       SET lifecycle_state = 'pending_verification',
           updated_at = NOW()
     WHERE id = v_channel.id;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_verification_started',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'team_id', v_channel.default_team_id,
            'channel_type', v_channel.channel_type
        )
    );

    RETURN QUERY SELECT v_test_id, v_expires_at;
END;
$$;

CREATE OR REPLACE FUNCTION channel_activate_website_chat(p_channel_connection_id UUID)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_test_status TEXT;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.channel_type <> 'website_chat' THEN
        RAISE EXCEPTION 'invalid_channel_type' USING ERRCODE = '22023';
    END IF;
    IF v_channel.lifecycle_state = 'active' THEN
        RETURN v_channel;
    END IF;
    IF v_channel.lifecycle_state <> 'pending_verification' THEN
        RAISE EXCEPTION 'channel_state_conflict' USING ERRCODE = '55000';
    END IF;

    SELECT test.status INTO v_test_status
      FROM channel_activation_tests test
     WHERE test.channel_connection_id = v_channel.id
     ORDER BY test.created_at DESC, test.id DESC
     LIMIT 1;
    IF v_test_status IS DISTINCT FROM 'succeeded' THEN
        RAISE EXCEPTION 'verification_required' USING ERRCODE = '55000';
    END IF;

    UPDATE channel_connections
       SET lifecycle_state = 'active',
           activated_at = NOW(),
           suspended_at = NULL,
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_activated',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'team_id', v_channel.default_team_id,
            'channel_type', v_channel.channel_type
        )
    );
    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_suspend(
    p_channel_connection_id UUID,
    p_reason_code TEXT
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_reason TEXT := app_validate_reason_code(p_reason_code);
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'channel_state_conflict' USING ERRCODE = '55000';
    END IF;

    UPDATE channel_connections
       SET lifecycle_state = 'suspended',
           suspended_at = NOW(),
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_suspended',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'reason_code', v_reason
        )
    );
    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_resume(p_channel_connection_id UUID)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_business_state TEXT;
    v_team_state TEXT;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.lifecycle_state <> 'suspended' THEN
        RAISE EXCEPTION 'channel_state_conflict' USING ERRCODE = '55000';
    END IF;

    SELECT business.lifecycle_state, team.lifecycle_state
      INTO v_business_state, v_team_state
      FROM client_businesses business
      JOIN teams team
        ON team.organization_id = business.organization_id
       AND team.client_business_id = business.id
     WHERE business.organization_id = v_channel.organization_id
       AND business.id = v_channel.client_business_id
       AND team.id = v_channel.default_team_id;
    IF v_business_state IS DISTINCT FROM 'active' OR v_team_state IS DISTINCT FROM 'active' THEN
        RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
    END IF;

    IF v_channel.channel_type = 'website_chat' THEN
        IF v_channel.widget_display_name IS NULL
           OR v_channel.widget_primary_color IS NULL
           OR v_channel.widget_welcome_message IS NULL
           OR NOT EXISTS (
               SELECT 1 FROM channel_allowed_origins origin
               WHERE origin.channel_connection_id = v_channel.id
           ) THEN
            RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
        END IF;
    ELSE
        IF NOT EXISTS (
            SELECT 1 FROM channel_credentials credential
            WHERE credential.channel_connection_id = v_channel.id
        ) OR v_channel.whatsapp_phone_number_id IS NULL THEN
            RAISE EXCEPTION 'channel_configuration_incomplete' USING ERRCODE = '22023';
        END IF;
    END IF;

    UPDATE channel_connections
       SET lifecycle_state = 'active',
           suspended_at = NULL,
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_resumed',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'team_id', v_channel.default_team_id
        )
    );
    RETURN v_channel;
END;
$$;

CREATE OR REPLACE FUNCTION channel_disconnect(
    p_channel_connection_id UUID,
    p_reason_code TEXT
)
RETURNS channel_connections
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_reason TEXT := app_validate_reason_code(p_reason_code);
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = p_channel_connection_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    PERFORM app_channel_manager_membership_id(v_channel.organization_id, v_channel.id);
    IF v_channel.lifecycle_state = 'disconnected' THEN
        RETURN v_channel;
    END IF;

    UPDATE channel_activation_tests
       SET status = 'cancelled',
           failure_code = 'channel_disconnected',
           completed_at = NOW(),
           updated_at = NOW()
     WHERE channel_connection_id = v_channel.id
       AND status IN ('pending', 'code_received');

    DELETE FROM channel_credentials
     WHERE channel_connection_id = v_channel.id;
    DELETE FROM channel_allowed_origins
     WHERE channel_connection_id = v_channel.id;
    UPDATE visitors
       SET revoked_at = COALESCE(revoked_at, NOW())
     WHERE organization_id = v_channel.organization_id
       AND client_business_id = v_channel.client_business_id
       AND channel_connection_id = v_channel.id;

    UPDATE channel_connections
       SET lifecycle_state = 'disconnected',
           widget_display_name = NULL,
           widget_primary_color = NULL,
           widget_welcome_message = NULL,
           widget_logo_url = NULL,
           whatsapp_waba_id = NULL,
           suspended_at = NULL,
           disconnected_at = NOW(),
           updated_at = NOW()
     WHERE id = v_channel.id
     RETURNING * INTO v_channel;

    PERFORM app_write_audit(
        v_channel.organization_id,
        'channel_disconnected',
        'channel_connection',
        v_channel.id,
        jsonb_build_object(
            'client_business_id', v_channel.client_business_id,
            'reason_code', v_reason
        )
    );
    RETURN v_channel;
END;
$$;

-- ---------------------------------------------------------------------------
-- Public Website Chat bootstrap and Visitor APIs
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION website_chat_connection(p_public_id UUID)
RETURNS TABLE (
    organization_id UUID,
    client_business_id UUID,
    channel_connection_id UUID,
    lifecycle_state TEXT,
    widget_display_name TEXT,
    widget_primary_color TEXT,
    widget_welcome_message TEXT,
    widget_logo_url TEXT,
    allowed_origins TEXT[],
    default_team_id UUID,
    default_team_state TEXT,
    client_business_state TEXT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        channel.organization_id,
        channel.client_business_id,
        channel.id AS channel_connection_id,
        channel.lifecycle_state,
        CASE WHEN channel.lifecycle_state IN ('active', 'pending_verification', 'suspended')
             THEN channel.widget_display_name ELSE NULL END,
        CASE WHEN channel.lifecycle_state IN ('active', 'pending_verification', 'suspended')
             THEN channel.widget_primary_color ELSE NULL END,
        CASE WHEN channel.lifecycle_state IN ('active', 'pending_verification', 'suspended')
             THEN channel.widget_welcome_message ELSE NULL END,
        CASE WHEN channel.lifecycle_state IN ('active', 'pending_verification', 'suspended')
             THEN channel.widget_logo_url ELSE NULL END,
        COALESCE(
            ARRAY_AGG(origin.origin ORDER BY origin.origin)
                FILTER (WHERE channel.lifecycle_state IN ('active', 'pending_verification', 'suspended')),
            ARRAY[]::TEXT[]
        ) AS allowed_origins,
        channel.default_team_id,
        team.lifecycle_state,
        business.lifecycle_state
    FROM channel_connections channel
    JOIN client_businesses business
      ON business.organization_id = channel.organization_id
     AND business.id = channel.client_business_id
    JOIN teams team
      ON team.organization_id = channel.organization_id
     AND team.client_business_id = channel.client_business_id
     AND team.id = channel.default_team_id
    LEFT JOIN channel_allowed_origins origin
      ON origin.organization_id = channel.organization_id
     AND origin.channel_connection_id = channel.id
    WHERE channel.public_id = p_public_id
      AND channel.channel_type = 'website_chat'
    GROUP BY channel.id, team.lifecycle_state, business.lifecycle_state
$$;

CREATE OR REPLACE FUNCTION website_chat_open_visitor(
    p_public_id UUID,
    p_host_origin TEXT,
    p_token_hash TEXT,
    p_new_token_hash TEXT
)
RETURNS TABLE (
    visitor_id UUID,
    organization_id UUID,
    client_business_id UUID,
    channel_connection_id UUID,
    created BOOLEAN,
    is_test BOOLEAN,
    expires_at TIMESTAMPTZ,
    conversation_id UUID,
    conversation_status TEXT,
    is_activation_test BOOLEAN
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel RECORD;
    v_test RECORD;
    v_visitor visitors;
    v_conversation conversations;
    v_is_test BOOLEAN;
    v_created BOOLEAN := FALSE;
    v_expires_at TIMESTAMPTZ;
    v_activation_test_id UUID;
BEGIN
    SELECT * INTO v_channel
      FROM website_chat_connection(p_public_id);
    IF NOT FOUND THEN
        RAISE EXCEPTION 'public_channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_channel.lifecycle_state NOT IN ('active', 'pending_verification')
       OR v_channel.client_business_state <> 'active'
       OR v_channel.default_team_state <> 'active' THEN
        RAISE EXCEPTION 'channel_unavailable' USING ERRCODE = '55000';
    END IF;
    IF p_host_origin IS NULL OR NOT (p_host_origin = ANY (v_channel.allowed_origins)) THEN
        RAISE EXCEPTION 'origin_rejected' USING ERRCODE = '42501';
    END IF;
    IF p_new_token_hash IS NULL OR p_new_token_hash !~ '^[A-Za-z0-9_-]{43}$' THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    IF v_channel.lifecycle_state = 'pending_verification' THEN
        SELECT * INTO v_test
          FROM channel_activation_tests test
         WHERE test.channel_connection_id = v_channel.channel_connection_id
           AND test.channel_type = 'website_chat'
           AND test.status IN ('pending', 'code_received')
           AND test.expires_at > NOW()
         ORDER BY test.created_at DESC, test.id DESC
         LIMIT 1
         FOR UPDATE;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'channel_unavailable' USING ERRCODE = '55000';
        END IF;
        v_activation_test_id := v_test.id;
    END IF;

    IF p_token_hash IS NOT NULL AND p_token_hash ~ '^[A-Za-z0-9_-]{43}$' THEN
        SELECT * INTO v_visitor
          FROM visitors visitor
         WHERE visitor.organization_id = v_channel.organization_id
           AND visitor.client_business_id = v_channel.client_business_id
           AND visitor.channel_connection_id = v_channel.channel_connection_id
           AND visitor.host_origin = p_host_origin
           AND visitor.token_hash = p_token_hash
           AND visitor.revoked_at IS NULL
           AND visitor.expires_at > NOW()
         FOR UPDATE;
    END IF;

    IF v_visitor.id IS NOT NULL THEN
        IF (v_channel.lifecycle_state = 'pending_verification'
                AND (NOT v_visitor.is_test
                     OR v_visitor.activation_test_id IS DISTINCT FROM v_activation_test_id))
           OR (v_channel.lifecycle_state = 'active' AND v_visitor.is_test) THEN
            UPDATE visitors
               SET revoked_at = NOW()
             WHERE id = v_visitor.id;
            v_visitor := NULL;
        END IF;
    END IF;

    IF v_visitor.id IS NULL THEN
        v_created := TRUE;
        v_is_test := (v_channel.lifecycle_state = 'pending_verification');
        v_expires_at := NOW() + INTERVAL '30 days';
        BEGIN
            INSERT INTO visitors (
                organization_id,
                client_business_id,
                channel_connection_id,
                host_origin,
                token_hash,
                is_test,
                activation_test_id,
                last_meaningful_activity_at,
                expires_at
            )
            VALUES (
                v_channel.organization_id,
                v_channel.client_business_id,
                v_channel.channel_connection_id,
                p_host_origin,
                p_new_token_hash,
                v_is_test,
                v_activation_test_id,
                NOW(),
                v_expires_at
            )
            RETURNING * INTO v_visitor;
        EXCEPTION WHEN unique_violation THEN
            RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
        END;
    ELSE
        v_is_test := v_visitor.is_test;
        UPDATE visitors
           SET last_meaningful_activity_at = NOW(),
               expires_at = NOW() + INTERVAL '30 days'
         WHERE id = v_visitor.id
         RETURNING * INTO v_visitor;
        v_expires_at := v_visitor.expires_at;
    END IF;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.organization_id = v_channel.organization_id
       AND conversation.client_business_id = v_channel.client_business_id
       AND conversation.channel_connection_id = v_channel.channel_connection_id
       AND conversation.visitor_id = v_visitor.id
       AND conversation.status <> 'resolved'
     ORDER BY conversation.created_at DESC, conversation.id DESC
     LIMIT 1;

    RETURN QUERY SELECT
        v_visitor.id,
        v_channel.organization_id,
        v_channel.client_business_id,
        v_channel.channel_connection_id,
        v_created,
        v_is_test,
        v_expires_at,
        v_conversation.id,
        v_conversation.status,
        v_conversation.is_activation_test;
END;
$$;

CREATE OR REPLACE FUNCTION app_website_chat_validate_visitor(
    p_public_id UUID,
    p_host_origin TEXT,
    p_token_hash TEXT
)
RETURNS TABLE (
    channel_connection_id UUID,
    organization_id UUID,
    client_business_id UUID,
    default_team_id UUID,
    lifecycle_state TEXT,
    visitor_row visitors,
    activation_test_id UUID
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel RECORD;
    v_visitor visitors;
    v_test RECORD;
    v_activation_test_id UUID;
BEGIN
    SELECT * INTO v_channel
      FROM website_chat_connection(p_public_id);
    IF NOT FOUND THEN
        RAISE EXCEPTION 'public_channel_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_channel.lifecycle_state NOT IN ('active', 'pending_verification')
       OR v_channel.client_business_state <> 'active'
       OR v_channel.default_team_state <> 'active' THEN
        RAISE EXCEPTION 'channel_unavailable' USING ERRCODE = '55000';
    END IF;
    IF p_host_origin IS NULL OR NOT (p_host_origin = ANY (v_channel.allowed_origins)) THEN
        RAISE EXCEPTION 'origin_rejected' USING ERRCODE = '42501';
    END IF;
    IF p_token_hash IS NULL OR p_token_hash !~ '^[A-Za-z0-9_-]{43}$' THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_visitor
      FROM visitors visitor
     WHERE visitor.organization_id = v_channel.organization_id
       AND visitor.client_business_id = v_channel.client_business_id
       AND visitor.channel_connection_id = v_channel.channel_connection_id
       AND visitor.host_origin = p_host_origin
       AND visitor.token_hash = p_token_hash
       AND visitor.revoked_at IS NULL
       AND visitor.expires_at > NOW();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    IF v_channel.lifecycle_state = 'pending_verification' THEN
        IF NOT v_visitor.is_test THEN
            RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
        END IF;
        SELECT * INTO v_test
          FROM channel_activation_tests test
         WHERE test.channel_connection_id = v_channel.channel_connection_id
           AND test.channel_type = 'website_chat'
           AND test.id = v_visitor.activation_test_id
           AND test.status IN ('pending', 'code_received')
           AND test.expires_at > NOW()
         ORDER BY test.created_at DESC, test.id DESC
         LIMIT 1;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'channel_unavailable' USING ERRCODE = '55000';
        END IF;
        v_activation_test_id := v_test.id;
    ELSE
        IF v_visitor.is_test THEN
            RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
        END IF;
    END IF;

    RETURN QUERY SELECT
        v_channel.channel_connection_id,
        v_channel.organization_id,
        v_channel.client_business_id,
        v_channel.default_team_id,
        v_channel.lifecycle_state,
        v_visitor,
        v_activation_test_id;
END;
$$;

CREATE OR REPLACE FUNCTION website_chat_visitor_messages(
    p_public_id UUID,
    p_host_origin TEXT,
    p_token_hash TEXT,
    p_after_message_id UUID DEFAULT NULL,
    p_limit INT DEFAULT 200
)
RETURNS TABLE (
    conversation_id UUID,
    conversation_status TEXT,
    is_activation_test BOOLEAN,
    message_id UUID,
    direction TEXT,
    author_type TEXT,
    body TEXT,
    delivery_status TEXT,
    created_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_scope RECORD;
    v_conversation conversations;
    v_cursor messages;
    v_limit INT := LEAST(GREATEST(COALESCE(p_limit, 200), 1), 200);
BEGIN
    SELECT * INTO v_scope
      FROM app_website_chat_validate_visitor(
          p_public_id, p_host_origin, p_token_hash
      );
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.organization_id = v_scope.organization_id
       AND conversation.client_business_id = v_scope.client_business_id
       AND conversation.channel_connection_id = v_scope.channel_connection_id
       AND conversation.visitor_id = (v_scope.visitor_row).id
       AND conversation.status <> 'resolved'
     ORDER BY conversation.created_at DESC, conversation.id DESC
     LIMIT 1;
    IF NOT FOUND THEN
        RETURN;
    END IF;

    IF p_after_message_id IS NOT NULL THEN
        SELECT * INTO v_cursor
          FROM messages message
         WHERE message.id = p_after_message_id
           AND message.conversation_id = v_conversation.id;
    END IF;

    RETURN QUERY
    SELECT
        v_conversation.id,
        v_conversation.status,
        v_conversation.is_activation_test,
        message.id,
        message.direction,
        message.author_type,
        message.body,
        message.delivery_status,
        message.created_at
    FROM messages message
    WHERE message.organization_id = v_conversation.organization_id
      AND message.client_business_id = v_conversation.client_business_id
      AND message.conversation_id = v_conversation.id
      AND (
          v_cursor.id IS NULL
          OR (message.created_at, message.id) > (v_cursor.created_at, v_cursor.id)
      )
    ORDER BY message.created_at, message.id
    LIMIT v_limit;
END;
$$;

CREATE OR REPLACE FUNCTION website_chat_visitor_send_message(
    p_public_id UUID,
    p_host_origin TEXT,
    p_token_hash TEXT,
    p_body TEXT
)
RETURNS TABLE (
    conversation_id UUID,
    message_id UUID,
    created_at TIMESTAMPTZ,
    conversation_status TEXT,
    is_activation_test BOOLEAN
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_scope RECORD;
    v_visitor visitors;
    v_conversation conversations;
    v_message messages;
BEGIN
    IF p_body IS NULL
       OR btrim(p_body) = ''
       OR char_length(p_body) > 4096
       OR translate(p_body, E'\n\t', '') ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_message_body' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_scope
      FROM app_website_chat_validate_visitor(
          p_public_id, p_host_origin, p_token_hash
      );
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    v_visitor := v_scope.visitor_row;
    PERFORM pg_advisory_xact_lock(
        hashtextextended('visitor_send:' || v_visitor.id::TEXT, 0)
    );
    SELECT * INTO v_visitor
      FROM visitors visitor
     WHERE visitor.id = v_visitor.id
       AND visitor.revoked_at IS NULL
       AND visitor.expires_at > NOW()
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    UPDATE visitors
       SET last_meaningful_activity_at = NOW(),
           expires_at = NOW() + INTERVAL '30 days'
     WHERE id = v_visitor.id;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.organization_id = v_scope.organization_id
       AND conversation.client_business_id = v_scope.client_business_id
       AND conversation.channel_connection_id = v_scope.channel_connection_id
       AND conversation.visitor_id = v_visitor.id
       AND conversation.status <> 'resolved'
     ORDER BY conversation.created_at DESC, conversation.id DESC
     LIMIT 1
     FOR UPDATE;

    IF v_conversation.id IS NULL THEN
        INSERT INTO conversations (
            organization_id,
            client_business_id,
            channel_connection_id,
            team_id,
            visitor_id,
            status,
            is_activation_test,
            activation_test_id,
            last_inbound_at
        )
        VALUES (
            v_scope.organization_id,
            v_scope.client_business_id,
            v_scope.channel_connection_id,
            v_scope.default_team_id,
            v_visitor.id,
            'open',
            v_scope.lifecycle_state = 'pending_verification',
            CASE WHEN v_scope.lifecycle_state = 'pending_verification'
                 THEN v_scope.activation_test_id ELSE NULL END,
            NOW()
        )
        RETURNING * INTO v_conversation;
    ELSE
        UPDATE conversations
           SET status = CASE WHEN status = 'pending' THEN 'open' ELSE status END,
               last_inbound_at = NOW(),
               updated_at = NOW()
         WHERE id = v_conversation.id
         RETURNING * INTO v_conversation;
    END IF;

    INSERT INTO messages (
        organization_id,
        client_business_id,
        conversation_id,
        channel_connection_id,
        direction,
        author_type,
        body
    )
    VALUES (
        v_conversation.organization_id,
        v_conversation.client_business_id,
        v_conversation.id,
        v_conversation.channel_connection_id,
        'inbound',
        'visitor',
        p_body
    )
    RETURNING * INTO v_message;

    RETURN QUERY SELECT
        v_conversation.id,
        v_message.id,
        v_message.created_at,
        v_conversation.status,
        v_conversation.is_activation_test;
END;
$$;

-- ---------------------------------------------------------------------------
-- Narrow runtime privileges
-- ---------------------------------------------------------------------------

GRANT EXECUTE ON FUNCTION channel_has_credentials(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_create(UUID, TEXT, TEXT, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_update(UUID, TEXT, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_configure_website_chat(UUID, TEXT, TEXT, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_set_allowed_origins(UUID, TEXT[]) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_configure_whatsapp(UUID, TEXT, TEXT, BYTEA, BYTEA, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_start_verification(UUID, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_activate_website_chat(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_suspend(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_resume(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channel_disconnect(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_connection(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_open_visitor(UUID, TEXT, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_visitor_messages(UUID, TEXT, TEXT, UUID, INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_visitor_send_message(UUID, TEXT, TEXT, TEXT) TO omicx_app;

REVOKE ALL ON FUNCTION app_require_user_id() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_channel_manager_membership_id(UUID, UUID) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_write_audit(UUID, TEXT, TEXT, UUID, JSONB) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_validate_reason_code(TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION channel_has_credentials(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_create(UUID, TEXT, TEXT, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_update(UUID, TEXT, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_configure_website_chat(UUID, TEXT, TEXT, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_set_allowed_origins(UUID, TEXT[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_configure_whatsapp(UUID, TEXT, TEXT, BYTEA, BYTEA, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_start_verification(UUID, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_activate_website_chat(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_suspend(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_resume(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channel_disconnect(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_connection(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_open_visitor(UUID, TEXT, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_website_chat_validate_visitor(UUID, TEXT, TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION website_chat_visitor_messages(UUID, TEXT, TEXT, UUID, INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_visitor_send_message(UUID, TEXT, TEXT, TEXT) FROM PUBLIC;
