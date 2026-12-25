-- Step 04: Channel Connections, Website Chat Visitors, Conversations, Messages,
-- WhatsApp inbound events, Routing Exceptions, and durable outbound attempts.
--
-- Forward-only migration. All tenant records carry Organization and Client
-- Business identity, use composite foreign keys to prevent cross-Client-Business
-- links, and are read through RLS policies. Runtime mutations go through
-- authorized security-definer functions added in subsequent migrations.

-- ---------------------------------------------------------------------------
-- Channel Connections and configuration
-- ---------------------------------------------------------------------------

CREATE TABLE channel_connections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    client_business_id UUID NOT NULL,
    channel_type TEXT NOT NULL,
    display_name TEXT NOT NULL,
    default_team_id UUID NOT NULL,
    lifecycle_state TEXT NOT NULL DEFAULT 'draft',
    public_id UUID NOT NULL DEFAULT gen_random_uuid(),
    whatsapp_phone_number_id TEXT,
    whatsapp_waba_id TEXT,
    widget_display_name TEXT,
    widget_primary_color TEXT,
    widget_welcome_message TEXT,
    widget_logo_url TEXT,
    activated_at TIMESTAMPTZ,
    suspended_at TIMESTAMPTZ,
    disconnected_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT channel_connections_public_id_key UNIQUE (public_id),
    CONSTRAINT channel_connections_org_id_key UNIQUE (organization_id, id),
    CONSTRAINT channel_connections_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT channel_connections_client_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT channel_connections_default_team_fk
        FOREIGN KEY (organization_id, client_business_id, default_team_id)
        REFERENCES teams (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT channel_connections_type_valid CHECK (channel_type IN ('website_chat', 'whatsapp')),
    CONSTRAINT channel_connections_state_valid CHECK (
        lifecycle_state IN ('draft', 'pending_verification', 'active', 'suspended', 'disconnected')
    ),
    CONSTRAINT channel_connections_display_name_valid CHECK (
        btrim(display_name) = display_name
        AND char_length(display_name) BETWEEN 2 AND 120
        AND display_name !~ '[[:cntrl:]]'
    ),
    CONSTRAINT channel_connections_whatsapp_phone_valid CHECK (
        whatsapp_phone_number_id IS NULL OR whatsapp_phone_number_id ~ '^[0-9]{5,32}$'
    ),
    CONSTRAINT channel_connections_whatsapp_waba_valid CHECK (
        whatsapp_waba_id IS NULL OR whatsapp_waba_id ~ '^[0-9]{5,32}$'
    ),
    CONSTRAINT channel_connections_widget_display_name_valid CHECK (
        widget_display_name IS NULL OR (
            btrim(widget_display_name) = widget_display_name
            AND char_length(widget_display_name) BETWEEN 2 AND 80
            AND widget_display_name !~ '[[:cntrl:]]'
        )
    ),
    CONSTRAINT channel_connections_widget_color_valid CHECK (
        widget_primary_color IS NULL OR widget_primary_color ~ '^#[0-9A-F]{6}$'
    ),
    CONSTRAINT channel_connections_widget_welcome_valid CHECK (
        widget_welcome_message IS NULL OR (
            btrim(widget_welcome_message) = widget_welcome_message
            AND char_length(widget_welcome_message) BETWEEN 1 AND 500
            AND widget_welcome_message !~ '[[:cntrl:]]'
        )
    ),
    CONSTRAINT channel_connections_widget_logo_valid CHECK (
        widget_logo_url IS NULL OR (
            widget_logo_url ~ '^https://'
            AND char_length(widget_logo_url) <= 500
            AND widget_logo_url !~ '[[:cntrl:]]'
        )
    ),
    CONSTRAINT channel_connections_config_consistent CHECK (
        (channel_type = 'website_chat' AND whatsapp_phone_number_id IS NULL AND whatsapp_waba_id IS NULL)
        OR (channel_type = 'whatsapp' AND widget_display_name IS NULL
            AND widget_primary_color IS NULL AND widget_welcome_message IS NULL AND widget_logo_url IS NULL)
    )
);

CREATE UNIQUE INDEX channel_connections_one_per_client_type
    ON channel_connections (organization_id, client_business_id, channel_type)
    WHERE lifecycle_state <> 'disconnected';
CREATE UNIQUE INDEX channel_connections_whatsapp_phone_active
    ON channel_connections (whatsapp_phone_number_id)
    WHERE whatsapp_phone_number_id IS NOT NULL AND lifecycle_state <> 'disconnected';
CREATE INDEX channel_connections_org_client_idx
    ON channel_connections (organization_id, client_business_id, created_at, id);
CREATE INDEX channel_connections_default_team_idx
    ON channel_connections (default_team_id);

CREATE TABLE channel_allowed_origins (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    origin TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT channel_allowed_origins_channel_fk
        FOREIGN KEY (organization_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, id) ON DELETE CASCADE,
    CONSTRAINT channel_allowed_origins_unique UNIQUE (channel_connection_id, origin),
    CONSTRAINT channel_allowed_origins_origin_valid CHECK (
        char_length(origin) BETWEEN 8 AND 255
        AND origin ~ '^https://[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?$'
    )
);

CREATE TABLE channel_credentials (
    channel_connection_id UUID PRIMARY KEY,
    organization_id UUID NOT NULL,
    ciphertext BYTEA NOT NULL,
    nonce BYTEA NOT NULL,
    key_id TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT channel_credentials_channel_fk
        FOREIGN KEY (organization_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, id) ON DELETE CASCADE,
    CONSTRAINT channel_credentials_ciphertext_valid CHECK (octet_length(ciphertext) BETWEEN 16 AND 16384),
    CONSTRAINT channel_credentials_nonce_valid CHECK (octet_length(nonce) = 12),
    CONSTRAINT channel_credentials_key_id_valid CHECK (
        key_id ~ '^[A-Za-z0-9._-]{1,64}$'
    )
);

CREATE TABLE channel_activation_tests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    channel_type TEXT NOT NULL,
    test_recipient_phone TEXT,
    code_hash TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    created_by_membership_id UUID NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    code_received_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    failure_code TEXT,
    redacted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT channel_activation_tests_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT channel_activation_tests_creator_fk
        FOREIGN KEY (organization_id, created_by_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT channel_activation_tests_type_valid CHECK (channel_type IN ('website_chat', 'whatsapp')),
    CONSTRAINT channel_activation_tests_status_valid CHECK (
        status IN ('pending', 'code_received', 'succeeded', 'failed', 'expired', 'cancelled')
    ),
    CONSTRAINT channel_activation_tests_shape CHECK (
        (channel_type = 'whatsapp' AND test_recipient_phone ~ '^[0-9]{8,15}$' AND code_hash ~ '^[A-Za-z0-9_-]{43}$')
        OR (channel_type = 'website_chat' AND test_recipient_phone IS NULL AND code_hash IS NULL)
        OR (
            channel_type = 'whatsapp'
            AND status IN ('succeeded', 'failed', 'expired', 'cancelled')
            AND redacted_at IS NOT NULL
            AND test_recipient_phone IS NULL
            AND code_hash IS NULL
        )
    ),
    CONSTRAINT channel_activation_tests_failure_code_valid CHECK (
        failure_code IS NULL OR failure_code ~ '^[a-z][a-z0-9_]{2,63}$'
    ),
    CONSTRAINT channel_activation_tests_scope_id_key UNIQUE (
        organization_id, client_business_id, channel_connection_id, id
    )
);

CREATE UNIQUE INDEX channel_activation_tests_one_active
    ON channel_activation_tests (channel_connection_id)
    WHERE status IN ('pending', 'code_received');
CREATE INDEX channel_activation_tests_channel_idx
    ON channel_activation_tests (channel_connection_id, created_at DESC, id DESC);

-- ---------------------------------------------------------------------------
-- Customers, Visitors, and activation Test Identities
-- ---------------------------------------------------------------------------

CREATE TABLE customers (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    display_name TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT customers_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT customers_client_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT customers_display_name_valid CHECK (
        display_name IS NULL OR (
            btrim(display_name) = display_name
            AND char_length(display_name) BETWEEN 1 AND 120
            AND display_name !~ '[[:cntrl:]]'
        )
    )
);

CREATE TABLE customer_channel_identities (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    customer_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    provider_identity TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT customer_channel_identities_customer_fk
        FOREIGN KEY (organization_id, client_business_id, customer_id)
        REFERENCES customers (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT customer_channel_identities_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT customer_channel_identities_provider_valid CHECK (provider_identity ~ '^[0-9]{5,20}$'),
    CONSTRAINT customer_channel_identities_unique UNIQUE (channel_connection_id, provider_identity)
);

CREATE TABLE visitors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    host_origin TEXT NOT NULL,
    token_hash TEXT NOT NULL,
    is_test BOOLEAN NOT NULL DEFAULT FALSE,
    activation_test_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_meaningful_activity_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    CONSTRAINT visitors_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT visitors_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT visitors_activation_test_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id, activation_test_id)
        REFERENCES channel_activation_tests (organization_id, client_business_id, channel_connection_id, id)
        ON DELETE RESTRICT,
    CONSTRAINT visitors_test_scope_consistent CHECK (
        (is_test AND activation_test_id IS NOT NULL AND channel_connection_id IS NOT NULL)
        OR (NOT is_test AND activation_test_id IS NULL)
    ),
    CONSTRAINT visitors_token_hash_key UNIQUE (token_hash),
    CONSTRAINT visitors_host_origin_valid CHECK (
        char_length(host_origin) BETWEEN 8 AND 255
        AND host_origin ~ '^https://[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?$'
    ),
    CONSTRAINT visitors_token_hash_valid CHECK (token_hash ~ '^[A-Za-z0-9_-]{43}$'),
    CONSTRAINT visitors_expiry_after_activity CHECK (expires_at >= last_meaningful_activity_at)
);

CREATE TABLE test_identities (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    activation_test_id UUID NOT NULL,
    provider_identity TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT test_identities_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT test_identities_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT test_identities_activation_test_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id, activation_test_id)
        REFERENCES channel_activation_tests (organization_id, client_business_id, channel_connection_id, id)
        ON DELETE RESTRICT,
    CONSTRAINT test_identities_activation_unique UNIQUE (activation_test_id),
    CONSTRAINT test_identities_provider_valid CHECK (provider_identity ~ '^[0-9]{8,15}$')
);

-- ---------------------------------------------------------------------------
-- Conversations and Messages
-- ---------------------------------------------------------------------------

CREATE TABLE conversations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    team_id UUID NOT NULL,
    assigned_membership_id UUID,
    customer_id UUID,
    visitor_id UUID,
    test_identity_id UUID,
    status TEXT NOT NULL DEFAULT 'open',
    is_activation_test BOOLEAN NOT NULL DEFAULT FALSE,
    activation_test_id UUID,
    last_inbound_at TIMESTAMPTZ,
    whatsapp_reply_window_expires_at TIMESTAMPTZ,
    resolved_at TIMESTAMPTZ,
    resolved_by_membership_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    version BIGINT NOT NULL DEFAULT 1,
    CONSTRAINT conversations_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT conversations_org_channel_id_key UNIQUE (organization_id, client_business_id, channel_connection_id, id),
    CONSTRAINT conversations_client_business_fk
        FOREIGN KEY (organization_id, client_business_id)
        REFERENCES client_businesses (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_team_fk
        FOREIGN KEY (organization_id, client_business_id, team_id)
        REFERENCES teams (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_assignee_fk
        FOREIGN KEY (organization_id, assigned_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_resolver_fk
        FOREIGN KEY (organization_id, resolved_by_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_customer_fk
        FOREIGN KEY (organization_id, client_business_id, customer_id)
        REFERENCES customers (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_visitor_fk
        FOREIGN KEY (organization_id, client_business_id, visitor_id)
        REFERENCES visitors (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_test_identity_fk
        FOREIGN KEY (organization_id, client_business_id, test_identity_id)
        REFERENCES test_identities (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT conversations_activation_test_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id, activation_test_id)
        REFERENCES channel_activation_tests (organization_id, client_business_id, channel_connection_id, id)
        ON DELETE RESTRICT,
    CONSTRAINT conversations_status_valid CHECK (status IN ('open', 'pending', 'resolved')),
    CONSTRAINT conversations_participant_exact_one CHECK (
        ((customer_id IS NOT NULL)::INT + (visitor_id IS NOT NULL)::INT + (test_identity_id IS NOT NULL)::INT) = 1
    ),
    CONSTRAINT conversations_activation_flag_consistent CHECK (
        (is_activation_test AND activation_test_id IS NOT NULL)
        OR (NOT is_activation_test AND activation_test_id IS NULL)
    ),
    CONSTRAINT conversations_test_identity_flagged CHECK (
        test_identity_id IS NULL OR is_activation_test
    ),
    CONSTRAINT conversations_resolved_consistent CHECK (
        (status = 'resolved') = (resolved_at IS NOT NULL)
        AND (status = 'resolved') = (resolved_by_membership_id IS NOT NULL)
    ),
    CONSTRAINT conversations_version_positive CHECK (version >= 1)
);

CREATE UNIQUE INDEX conversations_one_nonresolved_customer
    ON conversations (channel_connection_id, customer_id)
    WHERE status <> 'resolved' AND customer_id IS NOT NULL;
CREATE UNIQUE INDEX conversations_one_nonresolved_visitor
    ON conversations (channel_connection_id, visitor_id)
    WHERE status <> 'resolved' AND visitor_id IS NOT NULL;
CREATE UNIQUE INDEX conversations_one_nonresolved_test_identity
    ON conversations (channel_connection_id, test_identity_id)
    WHERE status <> 'resolved' AND test_identity_id IS NOT NULL;
CREATE INDEX conversations_queue_idx
    ON conversations (organization_id, client_business_id, team_id, status, created_at, id);
CREATE INDEX conversations_assigned_idx
    ON conversations (organization_id, assigned_membership_id, status, updated_at DESC)
    WHERE assigned_membership_id IS NOT NULL;
CREATE INDEX conversations_channel_idx
    ON conversations (channel_connection_id, updated_at DESC, id);

CREATE TABLE messages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    conversation_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    direction TEXT NOT NULL,
    author_type TEXT NOT NULL,
    author_membership_id UUID,
    body TEXT NOT NULL,
    provider_message_id TEXT,
    delivery_status TEXT,
    attempt_count INT NOT NULL DEFAULT 0,
    queue_released_at TIMESTAMPTZ,
    queue_release_reason TEXT,
    lease_owner TEXT,
    lease_expires_at TIMESTAMPTZ,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_error_code TEXT,
    queued_at TIMESTAMPTZ,
    accepted_at TIMESTAMPTZ,
    sent_at TIMESTAMPTZ,
    delivered_at TIMESTAMPTZ,
    read_at TIMESTAMPTZ,
    failed_at TIMESTAMPTZ,
    delivery_unknown_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT messages_org_client_id_key UNIQUE (organization_id, client_business_id, id),
    CONSTRAINT messages_conversation_scope_key UNIQUE (organization_id, client_business_id, conversation_id, id),
    CONSTRAINT messages_conversation_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id, conversation_id)
        REFERENCES conversations (organization_id, client_business_id, channel_connection_id, id) ON DELETE RESTRICT,
    CONSTRAINT messages_author_membership_fk
        FOREIGN KEY (organization_id, author_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE RESTRICT,
    CONSTRAINT messages_direction_valid CHECK (direction IN ('inbound', 'outbound')),
    CONSTRAINT messages_author_type_valid CHECK (
        author_type IN ('customer', 'visitor', 'test_identity', 'agent', 'system')
    ),
    CONSTRAINT messages_body_valid CHECK (
        btrim(body) <> ''
        AND char_length(body) <= 4096
        AND translate(body, E'\n\t', '') !~ '[[:cntrl:]]'
    ),
    CONSTRAINT messages_provider_id_valid CHECK (
        provider_message_id IS NULL OR (
            char_length(provider_message_id) BETWEEN 1 AND 256
            AND provider_message_id !~ '[[:cntrl:]]'
        )
    ),
    CONSTRAINT messages_error_code_valid CHECK (
        last_error_code IS NULL OR last_error_code ~ '^[a-z][a-z0-9_]{2,63}$'
    ),
    CONSTRAINT messages_delivery_state_valid CHECK (delivery_status IS NULL OR delivery_status IN (
        'queued', 'sending', 'accepted', 'sent', 'delivered', 'read',
        'failed', 'delivery_unknown'
    )),
    CONSTRAINT messages_direction_consistent CHECK (
        (direction = 'inbound' AND author_type IN ('customer', 'visitor', 'test_identity')
            AND author_membership_id IS NULL AND delivery_status IS NULL)
        OR (direction = 'outbound' AND author_type = 'agent' AND author_membership_id IS NOT NULL
            AND delivery_status IS NOT NULL)
    ),
    CONSTRAINT messages_release_consistent CHECK (
        (queue_released_at IS NULL AND queue_release_reason IS NULL)
        OR (queue_released_at IS NOT NULL AND queue_release_reason = 'skip_and_continue')
    ),
    CONSTRAINT messages_attempt_count_nonnegative CHECK (attempt_count >= 0)
);

CREATE UNIQUE INDEX messages_provider_message_unique
    ON messages (channel_connection_id, provider_message_id)
    WHERE provider_message_id IS NOT NULL;
CREATE INDEX messages_timeline_idx
    ON messages (conversation_id, created_at, id);
CREATE INDEX messages_outbound_queue_idx
    ON messages (conversation_id, created_at, id)
    WHERE direction = 'outbound';
CREATE INDEX messages_whatsapp_provider_idx
    ON messages (channel_connection_id, provider_message_id)
    WHERE provider_message_id IS NOT NULL;

CREATE TABLE outbound_attempts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    conversation_id UUID NOT NULL,
    message_id UUID NOT NULL,
    attempt_no INT NOT NULL,
    state TEXT NOT NULL,
    provider_message_id TEXT,
    error_code TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    provider_accepted_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT outbound_attempts_message_fk
        FOREIGN KEY (organization_id, client_business_id, conversation_id, message_id)
        REFERENCES messages (organization_id, client_business_id, conversation_id, id) ON DELETE RESTRICT,
    CONSTRAINT outbound_attempts_no_positive CHECK (attempt_no >= 1),
    CONSTRAINT outbound_attempts_state_valid CHECK (state IN (
        'sending', 'accepted', 'sent', 'delivered', 'read', 'failed',
        'delivery_unknown', 'failed_retryable'
    )),
    CONSTRAINT outbound_attempts_error_code_valid CHECK (
        error_code IS NULL OR error_code ~ '^[a-z][a-z0-9_]{2,63}$'
    ),
    CONSTRAINT outbound_attempts_unique_attempt UNIQUE (message_id, attempt_no)
);

CREATE UNIQUE INDEX outbound_attempts_one_active_per_conversation
    ON outbound_attempts (conversation_id)
    WHERE state IN ('sending', 'accepted');
CREATE INDEX outbound_attempts_message_idx
    ON outbound_attempts (message_id, attempt_no DESC);

-- ---------------------------------------------------------------------------
-- Durable WhatsApp inbound events and terminal Routing Exceptions
-- ---------------------------------------------------------------------------

CREATE TABLE whatsapp_webhook_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID,
    client_business_id UUID,
    channel_connection_id UUID,
    event_key TEXT NOT NULL,
    event_type TEXT NOT NULL,
    provider_message_id TEXT,
    occurred_at TIMESTAMPTZ,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    outcome TEXT NOT NULL DEFAULT 'received',
    error_code TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    processed_at TIMESTAMPTZ,
    payload_purge_after TIMESTAMPTZ NOT NULL DEFAULT NOW() + INTERVAL '30 days',
    CONSTRAINT whatsapp_webhook_events_event_key_key UNIQUE (event_key),
    CONSTRAINT whatsapp_webhook_events_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT whatsapp_webhook_events_type_valid CHECK (event_type IN ('message', 'status', 'unknown')),
    CONSTRAINT whatsapp_webhook_events_scope_consistent CHECK (
        (organization_id IS NULL AND client_business_id IS NULL AND channel_connection_id IS NULL)
        OR (organization_id IS NOT NULL AND client_business_id IS NOT NULL AND channel_connection_id IS NOT NULL)
    ),
    CONSTRAINT whatsapp_webhook_events_error_code_valid CHECK (
        error_code IS NULL OR error_code ~ '^[a-z][a-z0-9_]{2,63}$'
    ),
    CONSTRAINT whatsapp_webhook_events_payload_object CHECK (jsonb_typeof(payload) = 'object')
);

CREATE INDEX whatsapp_webhook_events_scope_idx
    ON whatsapp_webhook_events (organization_id, created_at DESC)
    WHERE organization_id IS NOT NULL;

CREATE TABLE routing_exceptions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID,
    client_business_id UUID,
    channel_connection_id UUID,
    event_id UUID REFERENCES whatsapp_webhook_events (id) ON DELETE SET NULL,
    reason_code TEXT NOT NULL,
    diagnostic TEXT NOT NULL,
    payload JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    payload_purge_after TIMESTAMPTZ NOT NULL DEFAULT NOW() + INTERVAL '30 days',
    CONSTRAINT routing_exceptions_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE RESTRICT,
    CONSTRAINT routing_exceptions_scope_consistent CHECK (
        (organization_id IS NULL AND client_business_id IS NULL AND channel_connection_id IS NULL)
        OR (organization_id IS NOT NULL AND client_business_id IS NOT NULL AND channel_connection_id IS NOT NULL)
    ),
    CONSTRAINT routing_exceptions_reason_valid CHECK (reason_code ~ '^[a-z][a-z0-9_]{2,63}$'),
    CONSTRAINT routing_exceptions_diagnostic_valid CHECK (
        char_length(diagnostic) BETWEEN 1 AND 512
        AND diagnostic !~ '[[:cntrl:]]'
    )
);

CREATE INDEX routing_exceptions_org_idx
    ON routing_exceptions (organization_id, created_at DESC, id DESC)
    WHERE organization_id IS NOT NULL;

-- ---------------------------------------------------------------------------
-- Invariant triggers
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION enforce_channel_allowed_origin_limit()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_count INT;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('channel_origin:' || NEW.channel_connection_id::TEXT, 0));
    SELECT COUNT(*) INTO v_count
      FROM channel_allowed_origins
     WHERE channel_connection_id = NEW.channel_connection_id;
    IF v_count >= 10 THEN
        RAISE EXCEPTION 'channel_origin_limit' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER channel_allowed_origins_limit
    BEFORE INSERT ON channel_allowed_origins
    FOR EACH ROW
    EXECUTE FUNCTION enforce_channel_allowed_origin_limit();

CREATE OR REPLACE FUNCTION validate_conversation_row()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_membership RECORD;
    v_team RECORD;
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;

    IF TG_OP = 'INSERT' AND NEW.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;

    IF NEW.assigned_membership_id IS NOT NULL THEN
        SELECT membership.role, membership.state
          INTO v_membership
          FROM organization_memberships membership
         WHERE membership.id = NEW.assigned_membership_id
           AND membership.organization_id = NEW.organization_id
         FOR SHARE;
        IF v_membership.state IS DISTINCT FROM 'active'
           OR v_membership.role NOT IN ('owner', 'administrator', 'support_agent') THEN
            RAISE EXCEPTION 'invalid_conversation_handler' USING ERRCODE = '23514';
        END IF;

        SELECT team.lifecycle_state AS team_state,
               business.lifecycle_state AS business_state
          INTO v_team
          FROM teams team
          JOIN client_businesses business
            ON business.organization_id = team.organization_id
           AND business.id = team.client_business_id
         WHERE team.id = NEW.team_id
           AND team.organization_id = NEW.organization_id
           AND team.client_business_id = NEW.client_business_id
         FOR SHARE;
        IF v_team.team_state IS DISTINCT FROM 'active' OR v_team.business_state IS DISTINCT FROM 'active' THEN
            RAISE EXCEPTION 'team_inactive' USING ERRCODE = '23514';
        END IF;

        IF NOT EXISTS (
            SELECT 1
            FROM team_memberships team_membership
            WHERE team_membership.organization_id = NEW.organization_id
              AND team_membership.team_id = NEW.team_id
              AND team_membership.membership_id = NEW.assigned_membership_id
              AND team_membership.state = 'active'
        ) THEN
            RAISE EXCEPTION 'invalid_conversation_handler' USING ERRCODE = '23514';
        END IF;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER conversations_validate_row
    BEFORE INSERT OR UPDATE ON conversations
    FOR EACH ROW
    EXECUTE FUNCTION validate_conversation_row();

CREATE OR REPLACE FUNCTION guard_assigned_membership_scope()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF OLD.state = 'active'
       AND (NEW.state <> 'active' OR NEW.role <> OLD.role)
       AND EXISTS (
           SELECT 1
           FROM conversations conversation
           WHERE conversation.organization_id = OLD.organization_id
             AND conversation.assigned_membership_id = OLD.id
             AND conversation.status <> 'resolved'
       ) THEN
        RAISE EXCEPTION 'conversation_assignment_scope_conflict' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER organization_memberships_guard_conversations
    BEFORE UPDATE ON organization_memberships
    FOR EACH ROW
    EXECUTE FUNCTION guard_assigned_membership_scope();

CREATE OR REPLACE FUNCTION guard_assigned_team_membership_scope()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF OLD.state = 'active'
       AND (
           NEW.state <> 'active'
           OR NEW.team_id <> OLD.team_id
           OR NEW.membership_id <> OLD.membership_id
       )
       AND EXISTS (
           SELECT 1
           FROM conversations conversation
           WHERE conversation.organization_id = OLD.organization_id
             AND conversation.team_id = OLD.team_id
             AND conversation.assigned_membership_id = OLD.membership_id
             AND conversation.status <> 'resolved'
       ) THEN
        RAISE EXCEPTION 'conversation_assignment_scope_conflict' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER team_memberships_guard_conversations
    BEFORE UPDATE ON team_memberships
    FOR EACH ROW
    EXECUTE FUNCTION guard_assigned_team_membership_scope();

-- ---------------------------------------------------------------------------
-- RLS helper functions and read policies
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_can_read_channel_connection(p_channel_connection_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM channel_connections channel
        JOIN organization_memberships actor
          ON actor.organization_id = channel.organization_id
         AND actor.user_account_id = app_current_user_id()
         AND actor.state = 'active'
        WHERE channel.id = p_channel_connection_id
          AND (
              actor.role IN ('owner', 'administrator')
              OR app_can_read_client_business(channel.client_business_id)
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_conversation(p_conversation_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM conversations conversation
        JOIN organization_memberships actor
          ON actor.organization_id = conversation.organization_id
         AND actor.user_account_id = app_current_user_id()
         AND actor.state = 'active'
        WHERE conversation.id = p_conversation_id
          AND (
              actor.role IN ('owner', 'administrator')
              OR (
                  actor.role = 'supervisor'
                  AND EXISTS (
                      SELECT 1
                      FROM supervisor_client_business_assignments assignment
                      WHERE assignment.organization_id = conversation.organization_id
                        AND assignment.membership_id = actor.id
                        AND assignment.client_business_id = conversation.client_business_id
                        AND assignment.removed_at IS NULL
                  )
              )
              OR (
                  actor.role = 'support_agent'
                  AND EXISTS (
                      SELECT 1
                      FROM team_memberships team_membership
                      JOIN teams team
                        ON team.organization_id = team_membership.organization_id
                       AND team.id = team_membership.team_id
                       AND team.lifecycle_state = 'active'
                      WHERE team_membership.organization_id = conversation.organization_id
                        AND team_membership.team_id = conversation.team_id
                        AND team_membership.membership_id = actor.id
                        AND team_membership.state = 'active'
                  )
                  AND (
                      (conversation.status <> 'resolved' AND conversation.assigned_membership_id IS NULL)
                      OR conversation.assigned_membership_id = actor.id
                  )
              )
          )
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_routing_exception(p_exception_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM routing_exceptions exception
        JOIN organization_memberships actor
          ON actor.organization_id = exception.organization_id
         AND actor.user_account_id = app_current_user_id()
         AND actor.state = 'active'
         AND actor.role IN ('owner', 'administrator')
        WHERE exception.id = p_exception_id
          AND exception.organization_id IS NOT NULL
    )
$$;

ALTER TABLE channel_connections ENABLE ROW LEVEL SECURITY;
CREATE POLICY channel_connections_reader_select ON channel_connections
    FOR SELECT USING (app_can_read_channel_connection(id));

ALTER TABLE channel_allowed_origins ENABLE ROW LEVEL SECURITY;
CREATE POLICY channel_allowed_origins_reader_select ON channel_allowed_origins
    FOR SELECT USING (app_can_read_channel_connection(channel_connection_id));

ALTER TABLE channel_credentials ENABLE ROW LEVEL SECURITY;

ALTER TABLE channel_activation_tests ENABLE ROW LEVEL SECURITY;
CREATE POLICY channel_activation_tests_admin_select ON channel_activation_tests
    FOR SELECT USING (app_has_org_role(organization_id, ARRAY['owner', 'administrator']));

ALTER TABLE customers ENABLE ROW LEVEL SECURITY;
ALTER TABLE customer_channel_identities ENABLE ROW LEVEL SECURITY;
ALTER TABLE visitors ENABLE ROW LEVEL SECURITY;
ALTER TABLE test_identities ENABLE ROW LEVEL SECURITY;

ALTER TABLE conversations ENABLE ROW LEVEL SECURITY;
CREATE POLICY conversations_reader_select ON conversations
    FOR SELECT USING (app_can_read_conversation(id));

ALTER TABLE messages ENABLE ROW LEVEL SECURITY;
CREATE POLICY messages_reader_select ON messages
    FOR SELECT USING (app_can_read_conversation(conversation_id));

ALTER TABLE outbound_attempts ENABLE ROW LEVEL SECURITY;
CREATE POLICY outbound_attempts_reader_select ON outbound_attempts
    FOR SELECT USING (app_can_read_conversation(conversation_id));

ALTER TABLE whatsapp_webhook_events ENABLE ROW LEVEL SECURITY;

ALTER TABLE routing_exceptions ENABLE ROW LEVEL SECURITY;
CREATE POLICY routing_exceptions_admin_select ON routing_exceptions
    FOR SELECT USING (app_can_read_routing_exception(id));

-- ---------------------------------------------------------------------------
-- Narrow runtime privileges. No INSERT/UPDATE/DELETE grants are added here;
-- all mutations are exposed through security-definer functions.
-- ---------------------------------------------------------------------------

GRANT SELECT ON channel_connections TO omicx_app;
GRANT SELECT ON channel_allowed_origins TO omicx_app;
GRANT SELECT (
    id, organization_id, client_business_id, channel_connection_id, channel_type,
    test_recipient_phone, status, created_by_membership_id, expires_at,
    code_received_at, completed_at, failure_code, created_at, updated_at
) ON channel_activation_tests TO omicx_app;
GRANT SELECT ON conversations TO omicx_app;
GRANT SELECT ON messages TO omicx_app;
GRANT SELECT ON outbound_attempts TO omicx_app;
GRANT SELECT (
    id, organization_id, client_business_id, channel_connection_id, event_id,
    reason_code, diagnostic, created_at, payload_purge_after
) ON routing_exceptions TO omicx_app;

GRANT EXECUTE ON FUNCTION app_can_read_channel_connection(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_conversation(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_routing_exception(UUID) TO omicx_app;

REVOKE ALL ON FUNCTION enforce_channel_allowed_origin_limit() FROM PUBLIC;
REVOKE ALL ON FUNCTION validate_conversation_row() FROM PUBLIC;
REVOKE ALL ON FUNCTION guard_assigned_membership_scope() FROM PUBLIC;
REVOKE ALL ON FUNCTION guard_assigned_team_membership_scope() FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_channel_connection(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_conversation(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_routing_exception(UUID) FROM PUBLIC;

REVOKE ALL ON TABLE channel_connections, channel_allowed_origins, channel_credentials,
    channel_activation_tests, customers, customer_channel_identities, visitors,
    test_identities, conversations, messages, outbound_attempts,
    whatsapp_webhook_events, routing_exceptions FROM PUBLIC;
REVOKE ALL ON TABLE channel_credentials, customers, customer_channel_identities,
    visitors, test_identities, whatsapp_webhook_events FROM omicx_app;
