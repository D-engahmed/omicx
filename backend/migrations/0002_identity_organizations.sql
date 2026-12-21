-- Step 02 identity, authentication, and BPO Organization bootstrap.
--
-- The migration role owns the schema and security-definer functions. The
-- runtime role (omicx_app) is NOBYPASSRLS and only receives narrow table and
-- function privileges. Tenant context is established transaction-locally by
-- the application with set_config('app.user_account_id', ..., true).

CREATE TABLE user_accounts (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL,
    normalized_email TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    email_verified_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT user_accounts_email_not_blank CHECK (btrim(email) <> ''),
    CONSTRAINT user_accounts_normalized_email_not_blank CHECK (btrim(normalized_email) <> ''),
    CONSTRAINT user_accounts_normalized_email_lowercase CHECK (normalized_email = lower(normalized_email))
);

CREATE UNIQUE INDEX user_accounts_normalized_email_key
    ON user_accounts (normalized_email);

CREATE TABLE auth_tokens (
    id UUID PRIMARY KEY,
    user_account_id UUID NOT NULL REFERENCES user_accounts(id) ON DELETE CASCADE,
    purpose TEXT NOT NULL,
    token_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    CONSTRAINT auth_tokens_purpose_valid CHECK (purpose IN ('email_verification', 'password_reset')),
    CONSTRAINT auth_tokens_hash_not_blank CHECK (btrim(token_hash) <> ''),
    CONSTRAINT auth_tokens_expiry_after_creation CHECK (expires_at > created_at),
    CONSTRAINT auth_tokens_hash_unique UNIQUE (token_hash)
);

CREATE INDEX auth_tokens_user_purpose_idx
    ON auth_tokens (user_account_id, purpose, consumed_at);

-- At most one unconsumed token may exist per account and purpose. Resending
-- and password recovery replace the prior active token atomically.
CREATE UNIQUE INDEX auth_tokens_one_active_per_user_purpose
    ON auth_tokens (user_account_id, purpose)
    WHERE consumed_at IS NULL;

CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    user_account_id UUID NOT NULL REFERENCES user_accounts(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_activity_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    CONSTRAINT sessions_hash_not_blank CHECK (btrim(token_hash) <> ''),
    CONSTRAINT sessions_expiry_after_creation CHECK (expires_at > created_at),
    CONSTRAINT sessions_hash_unique UNIQUE (token_hash)
);

CREATE INDEX sessions_user_idx ON sessions (user_account_id);
CREATE INDEX sessions_active_idx ON sessions (user_account_id) WHERE revoked_at IS NULL;

CREATE TABLE organizations (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT organizations_name_trimmed CHECK (name = btrim(name)),
    CONSTRAINT organizations_name_length CHECK (char_length(name) BETWEEN 2 AND 120),
    CONSTRAINT organizations_name_no_control CHECK (name !~ '[[:cntrl:]]')
);

CREATE TABLE organization_memberships (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    user_account_id UUID NOT NULL REFERENCES user_accounts(id) ON DELETE RESTRICT,
    role TEXT NOT NULL,
    state TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT organization_memberships_role_valid
        CHECK (role IN ('owner', 'administrator', 'supervisor', 'support_agent')),
    CONSTRAINT organization_memberships_state_valid
        CHECK (state IN ('active', 'suspended', 'removed'))
);

CREATE INDEX organization_memberships_organization_idx
    ON organization_memberships (organization_id);
CREATE INDEX organization_memberships_user_idx
    ON organization_memberships (user_account_id);

-- One occupying membership slot per User Account. Removed historical
-- memberships are deliberately outside this partial unique index.
CREATE UNIQUE INDEX organization_memberships_one_occupying_slot
    ON organization_memberships (user_account_id)
    WHERE state IN ('active', 'suspended');

-- Narrow tenant context helper. Returns NULL when no context is set. The
-- application sets this transaction-locally, so pooled connections cannot
-- retain a previous request's tenant.
CREATE OR REPLACE FUNCTION app_current_user_id()
RETURNS UUID
LANGUAGE SQL
STABLE
SET search_path = pg_catalog, public
AS $$
    SELECT NULLIF(current_setting('app.user_account_id', true), '')::UUID
$$;

ALTER TABLE user_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE auth_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE organizations ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization_memberships ENABLE ROW LEVEL SECURITY;

CREATE POLICY user_accounts_self_select ON user_accounts
    FOR SELECT USING (id = app_current_user_id());
CREATE POLICY user_accounts_self_insert ON user_accounts
    FOR INSERT WITH CHECK (id = app_current_user_id());

CREATE POLICY auth_tokens_self_select ON auth_tokens
    FOR SELECT USING (user_account_id = app_current_user_id());
CREATE POLICY auth_tokens_self_insert ON auth_tokens
    FOR INSERT WITH CHECK (user_account_id = app_current_user_id());
CREATE POLICY auth_tokens_self_delete ON auth_tokens
    FOR DELETE USING (user_account_id = app_current_user_id());

CREATE POLICY sessions_self_select ON sessions
    FOR SELECT USING (user_account_id = app_current_user_id());
CREATE POLICY sessions_self_insert ON sessions
    FOR INSERT WITH CHECK (user_account_id = app_current_user_id());

CREATE POLICY organizations_member_select ON organizations
    FOR SELECT USING (
        EXISTS (
            SELECT 1
            FROM organization_memberships membership
            WHERE membership.organization_id = organizations.id
              AND membership.user_account_id = app_current_user_id()
              AND membership.state IN ('active', 'suspended')
        )
    );

CREATE POLICY organization_memberships_self_select ON organization_memberships
    FOR SELECT USING (user_account_id = app_current_user_id());

-- Suspension or removal revokes every active session for the affected User
-- Account immediately, even if a future administration flow forgets to do it.
CREATE OR REPLACE FUNCTION revoke_sessions_on_membership_state_change()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF NEW.state IN ('suspended', 'removed')
       AND OLD.state IS DISTINCT FROM NEW.state THEN
        UPDATE sessions
           SET revoked_at = COALESCE(revoked_at, NOW())
         WHERE user_account_id = NEW.user_account_id
           AND revoked_at IS NULL;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER organization_memberships_revoke_sessions
    AFTER UPDATE OF state ON organization_memberships
    FOR EACH ROW
    EXECUTE FUNCTION revoke_sessions_on_membership_state_change();

-- Pre-authentication account lookup. This is intentionally narrow: it is the
-- only path that returns a password hash, and it is used by login only.
CREATE OR REPLACE FUNCTION auth_find_account_by_email(p_normalized_email TEXT)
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

-- Session validation atomically enforces idle and absolute expiry and updates
-- last activity only for a live session.
CREATE OR REPLACE FUNCTION auth_validate_session(p_token_hash TEXT, p_idle_seconds INTEGER)
RETURNS TABLE (session_id UUID, user_account_id UUID)
LANGUAGE SQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    UPDATE sessions
       SET last_activity_at = NOW()
     WHERE token_hash = p_token_hash
       AND revoked_at IS NULL
       AND expires_at > NOW()
       AND last_activity_at > NOW() - make_interval(secs => p_idle_seconds)
       AND EXISTS (
           SELECT 1
           FROM user_accounts account
           WHERE account.id = sessions.user_account_id
             AND account.email_verified_at IS NOT NULL
       )
       AND NOT EXISTS (
           SELECT 1
           FROM organization_memberships membership
           WHERE membership.user_account_id = sessions.user_account_id
             AND membership.state = 'suspended'
       )
    RETURNING sessions.id, sessions.user_account_id
$$;

CREATE OR REPLACE FUNCTION auth_revoke_session(p_token_hash TEXT)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    UPDATE sessions
       SET revoked_at = NOW()
     WHERE token_hash = p_token_hash
       AND revoked_at IS NULL;
    RETURN FOUND;
END;
$$;

-- Verification token consumption and account verification commit together.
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

    RETURN TRUE;
END;
$$;

-- Password reset consumption, credential replacement, and session revocation
-- are one transaction. A failed or expired token changes nothing.
CREATE OR REPLACE FUNCTION auth_reset_password(p_token_hash TEXT, p_password_hash TEXT)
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

    RETURN TRUE;
END;
$$;

-- Atomic initial BPO Organization + Owner bootstrap. The owner is derived from
-- transaction-local server-side context, never from the request body. The
-- partial unique index is the final authority for concurrent attempts.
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

    RETURN QUERY
    SELECT
        v_organization_id,
        v_membership_id,
        v_name,
        'owner'::TEXT,
        'active'::TEXT;
END;
$$;

-- Runtime role: login-capable, never superuser, never BYPASSRLS. Role creation
-- is idempotent so migrations can be re-run after provisioning.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'omicx_app') THEN
        CREATE ROLE omicx_app LOGIN NOBYPASSRLS;
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_roles
        WHERE rolname = 'omicx_app'
          AND (rolsuper OR rolbypassrls)
    ) THEN
        RAISE EXCEPTION 'omicx_app must not be superuser or have BYPASSRLS';
    END IF;
END;
$$;

GRANT USAGE ON SCHEMA public TO omicx_app;

GRANT SELECT (id, email, normalized_email, email_verified_at, created_at, updated_at)
    ON user_accounts TO omicx_app;
GRANT INSERT (id, email, normalized_email, password_hash)
    ON user_accounts TO omicx_app;

GRANT SELECT (id, user_account_id, purpose, created_at, expires_at, consumed_at)
    ON auth_tokens TO omicx_app;
GRANT INSERT ON auth_tokens TO omicx_app;
GRANT DELETE ON auth_tokens TO omicx_app;

GRANT SELECT (id, user_account_id, created_at, last_activity_at, expires_at, revoked_at)
    ON sessions TO omicx_app;
GRANT INSERT ON sessions TO omicx_app;

GRANT SELECT (id, name, created_at, updated_at)
    ON organizations TO omicx_app;
GRANT SELECT (id, organization_id, user_account_id, role, state, created_at, updated_at)
    ON organization_memberships TO omicx_app;

REVOKE ALL ON FUNCTION app_current_user_id() FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_find_account_by_email(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_validate_session(TEXT, INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_revoke_session(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_consume_email_verification(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION auth_reset_password(TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION create_organization_with_owner(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION revoke_sessions_on_membership_state_change() FROM PUBLIC;

GRANT EXECUTE ON FUNCTION app_current_user_id() TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_find_account_by_email(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_validate_session(TEXT, INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_revoke_session(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_consume_email_verification(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION auth_reset_password(TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION create_organization_with_owner(TEXT) TO omicx_app;
