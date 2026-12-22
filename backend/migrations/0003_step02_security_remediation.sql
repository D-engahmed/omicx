-- Step 02 security remediation.
--
-- This forward-only migration:
-- * splits credential lookup from non-credential account lookup;
-- * adds the encrypted transactional email outbox and its narrow worker API;
-- * adds append-only security audit events;
-- * records key authentication events atomically with the action;
-- * keeps runtime grants narrow and revokes PUBLIC execution on every function.

-- ---------------------------------------------------------------------------
-- Durable encrypted email outbox
-- ---------------------------------------------------------------------------

CREATE TABLE email_outbox (
    id UUID PRIMARY KEY,
    kind TEXT NOT NULL,
    context_id UUID NOT NULL,
    user_account_id UUID REFERENCES user_accounts(id) ON DELETE SET NULL,
    organization_id UUID REFERENCES organizations(id) ON DELETE SET NULL,
    payload_ciphertext BYTEA NOT NULL,
    nonce BYTEA NOT NULL,
    key_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    available_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    lease_owner TEXT,
    lease_expires_at TIMESTAMPTZ,
    last_error_code TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    delivered_at TIMESTAMPTZ,
    terminal_failed_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL DEFAULT NOW() + INTERVAL '7 days',
    CONSTRAINT email_outbox_kind_valid
        CHECK (kind IN ('email_verification', 'password_reset', 'organization_invitation')),
    CONSTRAINT email_outbox_status_valid
        CHECK (status IN ('pending', 'processing', 'delivered', 'terminal_failed', 'expired', 'cancelled')),
    CONSTRAINT email_outbox_ciphertext_not_empty CHECK (octet_length(payload_ciphertext) > 0),
    CONSTRAINT email_outbox_nonce_length CHECK (octet_length(nonce) = 12),
    CONSTRAINT email_outbox_key_id_valid CHECK (btrim(key_id) <> '' AND char_length(key_id) <= 128),
    CONSTRAINT email_outbox_attempts_valid CHECK (attempt_count >= 0 AND max_attempts BETWEEN 1 AND 20),
    CONSTRAINT email_outbox_lease_consistent CHECK (
        status <> 'processing' OR (lease_owner IS NOT NULL AND lease_expires_at IS NOT NULL)
    ),
    CONSTRAINT email_outbox_expiry_order CHECK (expires_at > created_at),
    CONSTRAINT email_outbox_terminal_error_safe CHECK (
        last_error_code IS NULL OR last_error_code ~ '^[a-z0-9_]{1,64}$'
    )
);

CREATE INDEX email_outbox_claim_idx
    ON email_outbox (status, available_at, lease_expires_at, created_at);
CREATE INDEX email_outbox_context_idx
    ON email_outbox (kind, context_id, created_at DESC);
CREATE INDEX email_outbox_retention_idx
    ON email_outbox (status, updated_at);

ALTER TABLE email_outbox ENABLE ROW LEVEL SECURITY;

CREATE OR REPLACE FUNCTION email_outbox_enqueue(
    p_kind TEXT,
    p_context_id UUID,
    p_user_account_id UUID,
    p_organization_id UUID,
    p_payload_ciphertext BYTEA,
    p_nonce BYTEA,
    p_key_id TEXT,
    p_expires_in_seconds INTEGER
)
RETURNS UUID
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_id UUID := gen_random_uuid();
BEGIN
    IF p_kind IS NULL OR p_kind NOT IN ('email_verification', 'password_reset', 'organization_invitation') THEN
        RAISE EXCEPTION 'invalid_outbox_kind' USING ERRCODE = '22023';
    END IF;
    IF p_context_id IS NULL OR p_payload_ciphertext IS NULL OR octet_length(p_payload_ciphertext) = 0 THEN
        RAISE EXCEPTION 'invalid_outbox_payload' USING ERRCODE = '22023';
    END IF;
    IF p_nonce IS NULL OR octet_length(p_nonce) <> 12 THEN
        RAISE EXCEPTION 'invalid_outbox_nonce' USING ERRCODE = '22023';
    END IF;
    IF p_key_id IS NULL OR btrim(p_key_id) = '' OR char_length(p_key_id) > 128 THEN
        RAISE EXCEPTION 'invalid_outbox_key_id' USING ERRCODE = '22023';
    END IF;
    IF p_expires_in_seconds IS NULL OR p_expires_in_seconds < 60 OR p_expires_in_seconds > 30 * 24 * 60 * 60 THEN
        RAISE EXCEPTION 'invalid_outbox_expiry' USING ERRCODE = '22023';
    END IF;

    -- A replacement token supersedes an unsent pending message for the same
    -- workflow. Already delivered messages and historical rows remain intact.
    UPDATE email_outbox
       SET status = 'cancelled',
           updated_at = NOW()
     WHERE kind = p_kind
       AND context_id = p_context_id
       AND status = 'pending';

    INSERT INTO email_outbox (
        id,
        kind,
        context_id,
        user_account_id,
        organization_id,
        payload_ciphertext,
        nonce,
        key_id,
        expires_at
    )
    VALUES (
        v_id,
        p_kind,
        p_context_id,
        p_user_account_id,
        p_organization_id,
        p_payload_ciphertext,
        p_nonce,
        p_key_id,
        NOW() + make_interval(secs => p_expires_in_seconds)
    );

    RETURN v_id;
END;
$$;

CREATE OR REPLACE FUNCTION email_outbox_claim(
    p_worker_id TEXT,
    p_batch_size INTEGER,
    p_lease_seconds INTEGER
)
RETURNS TABLE (
    id UUID,
    kind TEXT,
    user_account_id UUID,
    organization_id UUID,
    context_id UUID,
    payload_ciphertext BYTEA,
    nonce BYTEA,
    key_id TEXT,
    attempt_count INTEGER,
    max_attempts INTEGER
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_worker_id TEXT := btrim(COALESCE(p_worker_id, ''));
    v_batch INTEGER := GREATEST(1, LEAST(COALESCE(p_batch_size, 1), 50));
    v_lease INTEGER := GREATEST(1, LEAST(COALESCE(p_lease_seconds, 60), 3600));
BEGIN
    IF v_worker_id = '' OR char_length(v_worker_id) > 128 THEN
        RAISE EXCEPTION 'invalid_worker_id' USING ERRCODE = '22023';
    END IF;

    -- Pending work past its retention/expiry deadline is never sent.
    UPDATE email_outbox
       SET status = 'expired',
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE status IN ('pending', 'processing')
       AND expires_at <= NOW();

    -- An abandoned lease whose delivery attempts are exhausted becomes a
    -- terminal failure instead of being reclaimed forever.
    UPDATE email_outbox
       SET status = 'terminal_failed',
           terminal_failed_at = NOW(),
           lease_owner = NULL,
           lease_expires_at = NULL,
           last_error_code = 'lease_expired_attempts_exhausted',
           updated_at = NOW()
     WHERE status = 'processing'
       AND lease_expires_at <= NOW()
       AND attempt_count >= max_attempts;

    RETURN QUERY
    WITH candidates AS (
        SELECT outbox.id
        FROM email_outbox outbox
        WHERE outbox.expires_at > NOW()
          AND outbox.attempt_count < outbox.max_attempts
          AND (
              (outbox.status = 'pending' AND outbox.available_at <= NOW())
              OR (outbox.status = 'processing' AND outbox.lease_expires_at <= NOW())
          )
        ORDER BY outbox.created_at, outbox.id
        FOR UPDATE SKIP LOCKED
        LIMIT v_batch
    )
    UPDATE email_outbox target
       SET status = 'processing',
           attempt_count = target.attempt_count + 1,
           lease_owner = v_worker_id,
           lease_expires_at = NOW() + make_interval(secs => v_lease),
           updated_at = NOW()
      FROM candidates
     WHERE target.id = candidates.id
    RETURNING
        target.id AS id,
        target.kind AS kind,
        target.user_account_id AS user_account_id,
        target.organization_id AS organization_id,
        target.context_id AS context_id,
        target.payload_ciphertext AS payload_ciphertext,
        target.nonce AS nonce,
        target.key_id AS key_id,
        target.attempt_count AS attempt_count,
        target.max_attempts AS max_attempts;
END;
$$;

CREATE OR REPLACE FUNCTION email_outbox_mark_delivered(
    p_id UUID,
    p_worker_id TEXT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    UPDATE email_outbox
       SET status = 'delivered',
           delivered_at = NOW(),
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE id = p_id
       AND status = 'processing'
       AND lease_owner = p_worker_id;
    RETURN FOUND;
END;
$$;

CREATE OR REPLACE FUNCTION email_outbox_mark_failed(
    p_id UUID,
    p_worker_id TEXT,
    p_error_code TEXT,
    p_retry_seconds INTEGER,
    p_terminal BOOLEAN DEFAULT FALSE
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_error_code TEXT := CASE
        WHEN p_error_code IS NOT NULL AND p_error_code ~ '^[a-z0-9_]{1,64}$' THEN p_error_code
        ELSE 'delivery_failed'
    END;
    v_base_retry INTEGER := GREATEST(COALESCE(p_retry_seconds, 30), 1);
BEGIN
    UPDATE email_outbox
       SET status = CASE
               WHEN expires_at <= NOW() THEN 'expired'
               WHEN COALESCE(p_terminal, FALSE) OR attempt_count >= max_attempts THEN 'terminal_failed'
               ELSE 'pending'
           END,
           last_error_code = v_error_code,
           available_at = CASE
               WHEN COALESCE(p_terminal, FALSE)
                 OR attempt_count >= max_attempts
                 OR expires_at <= NOW() THEN available_at
               ELSE NOW() + make_interval(secs => LEAST(3600, v_base_retry * (1 << LEAST(GREATEST(attempt_count - 1, 0), 10))))
           END,
           terminal_failed_at = CASE
               WHEN NOT COALESCE(p_terminal, FALSE)
                 AND attempt_count < max_attempts
                 AND expires_at > NOW() THEN terminal_failed_at
               WHEN expires_at <= NOW() THEN terminal_failed_at
               ELSE NOW()
           END,
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE id = p_id
       AND status = 'processing'
       AND lease_owner = p_worker_id;
    RETURN FOUND;
END;
$$;

CREATE OR REPLACE FUNCTION email_outbox_cleanup(p_retention_days INTEGER DEFAULT 7)
RETURNS BIGINT
LANGUAGE SQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH deleted AS (
        DELETE FROM email_outbox
         WHERE status IN ('delivered', 'terminal_failed', 'expired', 'cancelled')
           AND updated_at < NOW() - make_interval(days => GREATEST(1, LEAST(COALESCE(p_retention_days, 7), 3650)))
        RETURNING 1
    )
    SELECT count(*)::BIGINT FROM deleted
$$;

CREATE OR REPLACE FUNCTION email_outbox_stats()
RETURNS TABLE (status TEXT, count BIGINT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT outbox.status, count(*)::BIGINT
    FROM email_outbox outbox
    GROUP BY outbox.status
    ORDER BY outbox.status
$$;

-- ---------------------------------------------------------------------------
-- Append-only audit events
-- ---------------------------------------------------------------------------

CREATE TABLE audit_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    actor_user_id UUID,
    organization_id UUID,
    action TEXT NOT NULL,
    target_type TEXT,
    target_id UUID,
    outcome TEXT NOT NULL DEFAULT 'success',
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT audit_events_action_valid CHECK (action ~ '^[a-z][a-z0-9_]{2,63}$'),
    CONSTRAINT audit_events_target_type_valid CHECK (
        target_type IS NULL OR target_type ~ '^[a-z][a-z0-9_]{1,63}$'
    ),
    CONSTRAINT audit_events_outcome_valid CHECK (outcome IN ('success', 'failure', 'denied')),
    CONSTRAINT audit_events_metadata_object CHECK (jsonb_typeof(metadata) = 'object')
);

CREATE INDEX audit_events_organization_time_idx
    ON audit_events (organization_id, occurred_at DESC);
CREATE INDEX audit_events_actor_time_idx
    ON audit_events (actor_user_id, occurred_at DESC);
CREATE INDEX audit_events_action_time_idx
    ON audit_events (action, occurred_at DESC);

ALTER TABLE audit_events ENABLE ROW LEVEL SECURITY;

CREATE OR REPLACE FUNCTION audit_record_event(
    p_organization_id UUID,
    p_action TEXT,
    p_target_type TEXT,
    p_target_id UUID,
    p_outcome TEXT,
    p_metadata JSONB DEFAULT '{}'::jsonb
)
RETURNS UUID
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_metadata JSONB := COALESCE(p_metadata, '{}'::jsonb);
    v_id UUID := gen_random_uuid();
    v_actor UUID := app_current_user_id();
    v_allowed_keys TEXT[] := ARRAY[
        'role',
        'previous_role',
        'new_role',
        'state',
        'previous_state',
        'new_state',
        'reason_code',
        'client_business_id',
        'team_id',
        'membership_id',
        'invitation_id',
        'email_hash',
        'source_hash',
        'sessions_revoked_count',
        'attempted_action'
    ];
BEGIN
    IF p_action IS NULL OR p_action !~ '^[a-z][a-z0-9_]{2,63}$' THEN
        RAISE EXCEPTION 'invalid_audit_action' USING ERRCODE = '22023';
    END IF;
    IF p_outcome IS NULL OR p_outcome NOT IN ('success', 'failure', 'denied') THEN
        RAISE EXCEPTION 'invalid_audit_outcome' USING ERRCODE = '22023';
    END IF;
    IF p_target_type IS NOT NULL AND p_target_type !~ '^[a-z][a-z0-9_]{1,63}$' THEN
        RAISE EXCEPTION 'invalid_audit_target_type' USING ERRCODE = '22023';
    END IF;
    IF jsonb_typeof(v_metadata) <> 'object' THEN
        RAISE EXCEPTION 'invalid_audit_metadata' USING ERRCODE = '22023';
    END IF;
    IF EXISTS (
        SELECT 1
        FROM jsonb_each(v_metadata) AS entry(key, value)
        WHERE NOT (entry.key = ANY (v_allowed_keys))
           OR jsonb_typeof(entry.value) NOT IN ('string', 'number', 'boolean')
           OR char_length(COALESCE(entry.value #>> '{}', '')) > 256
    ) THEN
        RAISE EXCEPTION 'invalid_audit_metadata' USING ERRCODE = '22023';
    END IF;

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
        v_actor,
        p_organization_id,
        p_action,
        p_target_type,
        p_target_id,
        p_outcome,
        v_metadata
    );

    RETURN v_id;
END;
$$;

CREATE OR REPLACE FUNCTION prevent_audit_event_mutation()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SET search_path = pg_catalog, public
AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only' USING ERRCODE = '42501';
END;
$$;

CREATE TRIGGER audit_events_no_update_delete
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW
    EXECUTE FUNCTION prevent_audit_event_mutation();

CREATE TRIGGER audit_events_no_truncate
    BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT
    EXECUTE FUNCTION prevent_audit_event_mutation();

-- ---------------------------------------------------------------------------
-- Credential lookup separation
-- ---------------------------------------------------------------------------

DROP FUNCTION auth_find_account_by_email(TEXT);

-- Non-credential account lookup used by verification resend and password
-- recovery. It never selects or returns password_hash.
CREATE OR REPLACE FUNCTION auth_find_account_by_email(p_normalized_email TEXT)
RETURNS TABLE (
    user_account_id UUID,
    email TEXT,
    email_verified_at TIMESTAMPTZ
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT account.id, account.email, account.email_verified_at
    FROM user_accounts account
    WHERE account.normalized_email = p_normalized_email
    LIMIT 1
$$;

-- Login-only credential lookup. This is the only runtime-callable SQL function
-- that returns a password hash. The hash never crosses into API responses.
CREATE OR REPLACE FUNCTION auth_find_login_account_by_email(p_normalized_email TEXT)
RETURNS TABLE (
    user_account_id UUID,
    email TEXT,
    password_hash TEXT,
    email_verified_at TIMESTAMPTZ,
    membership_state TEXT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        account.id,
        account.email,
        account.password_hash,
        account.email_verified_at,
        membership.state
    FROM user_accounts account
    LEFT JOIN organization_memberships membership
      ON membership.user_account_id = account.id
     AND membership.state IN ('active', 'suspended')
    WHERE account.normalized_email = p_normalized_email
    LIMIT 1
$$;

-- ---------------------------------------------------------------------------
-- Authentication functions with transactional audit writes
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION auth_revoke_session(p_token_hash TEXT)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_session_id UUID;
    v_user_account_id UUID;
BEGIN
    SELECT id, user_account_id
      INTO v_session_id, v_user_account_id
      FROM sessions
     WHERE token_hash = p_token_hash
       AND revoked_at IS NULL
     FOR UPDATE;

    IF v_session_id IS NULL THEN
        RETURN FALSE;
    END IF;

    UPDATE sessions
       SET revoked_at = NOW()
     WHERE id = v_session_id;

    INSERT INTO audit_events (
        actor_user_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata
    )
    VALUES (
        v_user_account_id,
        'logout',
        'session',
        v_session_id,
        'success',
        '{}'::jsonb
    );

    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION auth_consume_email_verification(p_token_hash TEXT)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_account_id UUID;
BEGIN
    UPDATE auth_tokens
       SET consumed_at = NOW()
     WHERE token_hash = p_token_hash
       AND purpose = 'email_verification'
       AND consumed_at IS NULL
       AND expires_at > NOW()
    RETURNING user_account_id INTO v_user_account_id;

    IF v_user_account_id IS NULL THEN
        RETURN FALSE;
    END IF;

    UPDATE user_accounts
       SET email_verified_at = COALESCE(email_verified_at, NOW()),
           updated_at = NOW()
     WHERE id = v_user_account_id;

    INSERT INTO audit_events (
        actor_user_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata
    )
    VALUES (
        v_user_account_id,
        'email_verification_completed',
        'user_account',
        v_user_account_id,
        'success',
        '{}'::jsonb
    );

    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION auth_reset_password(p_token_hash TEXT, p_password_hash TEXT)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_account_id UUID;
    v_sessions_revoked INTEGER := 0;
BEGIN
    UPDATE auth_tokens
       SET consumed_at = NOW()
     WHERE token_hash = p_token_hash
       AND purpose = 'password_reset'
       AND consumed_at IS NULL
       AND expires_at > NOW()
    RETURNING user_account_id INTO v_user_account_id;

    IF v_user_account_id IS NULL THEN
        RETURN FALSE;
    END IF;

    UPDATE user_accounts
       SET password_hash = p_password_hash,
           updated_at = NOW()
     WHERE id = v_user_account_id;

    UPDATE sessions
       SET revoked_at = NOW()
     WHERE user_account_id = v_user_account_id
       AND revoked_at IS NULL;
    GET DIAGNOSTICS v_sessions_revoked = ROW_COUNT;

    INSERT INTO audit_events (
        actor_user_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata
    )
    VALUES (
        v_user_account_id,
        'password_reset_completed',
        'user_account',
        v_user_account_id,
        'success',
        jsonb_build_object('sessions_revoked_count', v_sessions_revoked)
    );

    IF v_sessions_revoked > 0 THEN
        INSERT INTO audit_events (
            actor_user_id,
            action,
            target_type,
            target_id,
            outcome,
            metadata
        )
        VALUES (
            v_user_account_id,
            'session_revoked',
            'user_account',
            v_user_account_id,
            'success',
            jsonb_build_object('reason_code', 'password_reset', 'sessions_revoked_count', v_sessions_revoked)
        );
    END IF;

    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION create_organization_with_owner(p_name TEXT)
RETURNS TABLE (
    organization_id UUID,
    membership_id UUID,
    organization_name TEXT,
    membership_role TEXT,
    membership_state TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_account_id UUID := app_current_user_id();
    v_name TEXT := btrim(p_name);
    v_organization_id UUID := gen_random_uuid();
    v_membership_id UUID := gen_random_uuid();
BEGIN
    IF v_user_account_id IS NULL THEN
        RAISE EXCEPTION 'authentication_required' USING ERRCODE = '28000';
    END IF;

    IF v_name IS NULL
       OR char_length(v_name) < 2
       OR char_length(v_name) > 120
       OR v_name ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_organization_name' USING ERRCODE = '22023';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM user_accounts
        WHERE id = v_user_account_id
          AND email_verified_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'email_not_verified' USING ERRCODE = '42501';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM organization_memberships
        WHERE user_account_id = v_user_account_id
          AND state IN ('active', 'suspended')
    ) THEN
        RAISE EXCEPTION 'membership_exists' USING ERRCODE = '23505';
    END IF;

    INSERT INTO organizations (id, name)
    VALUES (v_organization_id, v_name);

    INSERT INTO organization_memberships (
        id,
        organization_id,
        user_account_id,
        role,
        state
    )
    VALUES (
        v_membership_id,
        v_organization_id,
        v_user_account_id,
        'owner',
        'active'
    );

    INSERT INTO audit_events (
        actor_user_id,
        organization_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata
    )
    VALUES (
        v_user_account_id,
        v_organization_id,
        'organization_created',
        'organization',
        v_organization_id,
        'success',
        jsonb_build_object('role', 'owner')
    );

    RETURN QUERY
    SELECT
        v_organization_id,
        v_membership_id,
        v_name,
        'owner'::TEXT,
        'active'::TEXT;
END;
$$;

-- ---------------------------------------------------------------------------
-- Narrow runtime grants
-- ---------------------------------------------------------------------------

GRANT EXECUTE ON FUNCTION email_outbox_enqueue(TEXT, UUID, UUID, UUID, BYTEA, BYTEA, TEXT, INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION email_outbox_claim(TEXT, INTEGER, INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION email_outbox_mark_delivered(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION email_outbox_mark_failed(UUID, TEXT, TEXT, INTEGER, BOOLEAN) TO omicx_app;
GRANT EXECUTE ON FUNCTION email_outbox_cleanup(INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION email_outbox_stats() TO omicx_app;

GRANT EXECUTE ON FUNCTION audit_record_event(UUID, TEXT, TEXT, UUID, TEXT, JSONB) TO omicx_app;

GRANT EXECUTE ON FUNCTION auth_find_account_by_email(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_find_login_account_by_email(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_validate_session(TEXT, INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_revoke_session(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_consume_email_verification(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_reset_password(TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION create_organization_with_owner(TEXT) TO omicx_app;

REVOKE ALL ON FUNCTION email_outbox_enqueue(TEXT, UUID, UUID, UUID, BYTEA, BYTEA, TEXT, INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION email_outbox_claim(TEXT, INTEGER, INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION email_outbox_mark_delivered(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION email_outbox_mark_failed(UUID, TEXT, TEXT, INTEGER, BOOLEAN) FROM PUBLIC;
REVOKE ALL ON FUNCTION email_outbox_cleanup(INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION email_outbox_stats() FROM PUBLIC;
REVOKE ALL ON FUNCTION audit_record_event(UUID, TEXT, TEXT, UUID, TEXT, JSONB) FROM PUBLIC;
REVOKE ALL ON FUNCTION prevent_audit_event_mutation() FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_find_account_by_email(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_find_login_account_by_email(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_validate_session(TEXT, INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_revoke_session(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_consume_email_verification(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_reset_password(TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION create_organization_with_owner(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_current_user_id() FROM PUBLIC;

REVOKE CREATE ON SCHEMA public FROM PUBLIC;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM pg_roles
        WHERE rolname = 'omicx_app'
          AND (
              rolsuper
              OR rolcreaterole
              OR rolcreatedb
              OR rolbypassrls
              OR rolcanlogin = FALSE
          )
    ) THEN
        RAISE EXCEPTION 'omicx_app privileges are not least-privilege';
    END IF;
END;
$$;
