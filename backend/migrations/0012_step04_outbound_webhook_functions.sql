-- Step 04: Durable outbound claim/attempt functions, WhatsApp webhook
-- deduplication/ingestion/routing, and test-data maintenance.

-- ---------------------------------------------------------------------------
-- Outbound worker functions
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION outbound_reap_expired_leases()
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_message messages;
    v_count INT := 0;
BEGIN
    FOR v_message IN
        SELECT message.*
        FROM messages message
        WHERE message.direction = 'outbound'
          AND message.delivery_status = 'sending'
          AND message.lease_expires_at IS NOT NULL
          AND message.lease_expires_at <= NOW()
        ORDER BY message.lease_expires_at, message.id
        FOR UPDATE SKIP LOCKED
    LOOP
        UPDATE messages
           SET delivery_status = 'delivery_unknown',
               delivery_unknown_at = NOW(),
               lease_owner = NULL,
               lease_expires_at = NULL,
               last_error_code = 'lease_expired_ambiguous',
               updated_at = NOW()
         WHERE id = v_message.id;

        UPDATE outbound_attempts
           SET state = 'delivery_unknown',
               error_code = 'lease_expired_ambiguous',
               finished_at = NOW(),
               updated_at = NOW()
         WHERE message_id = v_message.id
           AND state = 'sending';

        PERFORM app_write_audit(
            v_message.organization_id,
            'outbound_attempt_ambiguous',
            'message',
            v_message.id,
            jsonb_build_object(
                'client_business_id', v_message.client_business_id,
                'conversation_id', v_message.conversation_id,
                'attempt_no', v_message.attempt_count,
                'reason_code', 'lease_expired_ambiguous'
            )
        );
        v_count := v_count + 1;
    END LOOP;
    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_fail_ineligible_queued()
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_row RECORD;
    v_count INT := 0;
BEGIN
    FOR v_row IN
        SELECT
            message.id AS message_id,
            message.organization_id,
            message.client_business_id,
            message.conversation_id,
            message.attempt_count,
            CASE
                WHEN channel.lifecycle_state = 'disconnected' THEN 'channel_disconnected'
                WHEN business.lifecycle_state <> 'active' THEN 'client_business_inactive'
                WHEN team.lifecycle_state <> 'active' THEN 'team_inactive'
                ELSE 'reply_window_closed'
            END AS reason_code
        FROM messages message
        JOIN conversations conversation
          ON conversation.organization_id = message.organization_id
         AND conversation.client_business_id = message.client_business_id
         AND conversation.id = message.conversation_id
        JOIN channel_connections channel
          ON channel.organization_id = conversation.organization_id
         AND channel.client_business_id = conversation.client_business_id
         AND channel.id = conversation.channel_connection_id
        JOIN client_businesses business
          ON business.organization_id = conversation.organization_id
         AND business.id = conversation.client_business_id
        JOIN teams team
          ON team.organization_id = conversation.organization_id
         AND team.client_business_id = conversation.client_business_id
         AND team.id = conversation.team_id
        WHERE message.direction = 'outbound'
          AND message.delivery_status = 'queued'
          AND (
              channel.lifecycle_state = 'disconnected'
              OR (
                  channel.lifecycle_state IN ('active', 'pending_verification')
                  AND (
                      business.lifecycle_state <> 'active'
                      OR team.lifecycle_state <> 'active'
                      OR conversation.whatsapp_reply_window_expires_at IS NULL
                      OR conversation.whatsapp_reply_window_expires_at <= NOW()
                  )
              )
          )
        ORDER BY message.created_at, message.id
        FOR UPDATE OF message SKIP LOCKED
    LOOP
        UPDATE messages
           SET delivery_status = 'failed',
               failed_at = NOW(),
               last_error_code = v_row.reason_code,
               lease_owner = NULL,
               lease_expires_at = NULL,
               updated_at = NOW()
         WHERE id = v_row.message_id;

        PERFORM app_write_audit(
            v_row.organization_id,
            'outbound_message_failed',
            'message',
            v_row.message_id,
            jsonb_build_object(
                'client_business_id', v_row.client_business_id,
                'conversation_id', v_row.conversation_id,
                'attempt_no', v_row.attempt_count,
                'reason_code', v_row.reason_code
            )
        );
        v_count := v_count + 1;
    END LOOP;
    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_claim_next(
    p_worker_id TEXT,
    p_lease_seconds INT DEFAULT 30,
    p_limit INT DEFAULT 10
)
RETURNS TABLE (
    message_id UUID,
    attempt_id UUID,
    attempt_no INT,
    organization_id UUID,
    client_business_id UUID,
    channel_connection_id UUID,
    conversation_id UUID,
    team_id UUID,
    body TEXT,
    recipient_phone TEXT,
    phone_number_id TEXT,
    credential_ciphertext BYTEA,
    credential_nonce BYTEA,
    credential_key_id TEXT
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_worker TEXT := btrim(COALESCE(p_worker_id, ''));
    v_lease INT := COALESCE(p_lease_seconds, 30);
    v_limit INT := LEAST(GREATEST(COALESCE(p_limit, 10), 1), 50);
    v_candidate RECORD;
    v_conversation conversations;
    v_message messages;
    v_attempt_no INT;
    v_attempt_id UUID;
    v_recipient TEXT;
    v_credential channel_credentials;
BEGIN
    IF v_worker = '' OR char_length(v_worker) > 128 OR v_worker ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_worker_id' USING ERRCODE = '22023';
    END IF;
    IF v_lease < 1 OR v_lease > 600 THEN
        RAISE EXCEPTION 'invalid_lease_seconds' USING ERRCODE = '22023';
    END IF;

    FOR v_candidate IN
        SELECT
            conversation.id AS conversation_id,
            head.message_id AS message_id,
            head.created_at AS queued_at
        FROM conversations conversation
        JOIN channel_connections channel
          ON channel.organization_id = conversation.organization_id
         AND channel.client_business_id = conversation.client_business_id
         AND channel.id = conversation.channel_connection_id
        JOIN client_businesses business
          ON business.organization_id = conversation.organization_id
         AND business.id = conversation.client_business_id
        JOIN teams team
          ON team.organization_id = conversation.organization_id
         AND team.client_business_id = conversation.client_business_id
         AND team.id = conversation.team_id
        JOIN LATERAL (
            SELECT message.id AS message_id, message.created_at, message.next_attempt_at
            FROM messages message
            WHERE message.organization_id = conversation.organization_id
              AND message.client_business_id = conversation.client_business_id
              AND message.conversation_id = conversation.id
              AND message.direction = 'outbound'
              AND message.delivery_status = 'queued'
              AND message.queue_released_at IS NULL
            ORDER BY message.created_at, message.id
            LIMIT 1
        ) head ON TRUE
        WHERE conversation.status <> 'resolved'
          AND channel.channel_type = 'whatsapp'
          AND (
              channel.lifecycle_state = 'active'
              OR (
                  channel.lifecycle_state = 'pending_verification'
                  AND conversation.is_activation_test
                  AND conversation.activation_test_id IS NOT NULL
                  AND EXISTS (
                      SELECT 1
                      FROM channel_activation_tests test
                      WHERE test.id = conversation.activation_test_id
                        AND test.channel_connection_id = channel.id
                        AND test.status IN ('pending', 'code_received')
                        AND test.expires_at > NOW()
                  )
              )
          )
          AND business.lifecycle_state = 'active'
          AND team.lifecycle_state = 'active'
          AND conversation.whatsapp_reply_window_expires_at IS NOT NULL
          AND conversation.whatsapp_reply_window_expires_at > NOW()
          AND head.next_attempt_at <= NOW()
          AND EXISTS (
              SELECT 1
              FROM channel_credentials credential
              WHERE credential.channel_connection_id = channel.id
          )
          AND NOT EXISTS (
              SELECT 1
              FROM messages blocking
              WHERE blocking.organization_id = conversation.organization_id
                AND blocking.client_business_id = conversation.client_business_id
                AND blocking.conversation_id = conversation.id
                AND blocking.direction = 'outbound'
                AND blocking.delivery_status IN ('sending', 'accepted', 'delivery_unknown', 'failed')
                AND blocking.queue_released_at IS NULL
          )
        ORDER BY head.created_at, head.message_id
        LIMIT v_limit
        FOR UPDATE OF conversation SKIP LOCKED
    LOOP
        SELECT * INTO v_conversation
          FROM conversations conversation
         WHERE conversation.id = v_candidate.conversation_id;
        SELECT * INTO v_message
          FROM messages message
         WHERE message.id = v_candidate.message_id
           AND message.conversation_id = v_conversation.id
           AND message.direction = 'outbound'
           AND message.delivery_status = 'queued'
           AND message.queue_released_at IS NULL
           AND message.next_attempt_at <= NOW()
         FOR UPDATE;
        IF NOT FOUND THEN
            CONTINUE;
        END IF;
        IF EXISTS (
            SELECT 1
            FROM messages blocking
            WHERE blocking.organization_id = v_conversation.organization_id
              AND blocking.client_business_id = v_conversation.client_business_id
              AND blocking.conversation_id = v_conversation.id
              AND blocking.id <> v_message.id
              AND blocking.direction = 'outbound'
              AND blocking.delivery_status IN ('sending', 'accepted', 'delivery_unknown', 'failed')
              AND blocking.queue_released_at IS NULL
        ) THEN
            CONTINUE;
        END IF;

        IF v_conversation.test_identity_id IS NOT NULL THEN
            SELECT test_identity.provider_identity INTO v_recipient
              FROM test_identities test_identity
             WHERE test_identity.organization_id = v_conversation.organization_id
               AND test_identity.client_business_id = v_conversation.client_business_id
               AND test_identity.id = v_conversation.test_identity_id;
        ELSIF v_conversation.customer_id IS NOT NULL THEN
            SELECT identity.provider_identity INTO v_recipient
              FROM customer_channel_identities identity
             WHERE identity.organization_id = v_conversation.organization_id
               AND identity.client_business_id = v_conversation.client_business_id
               AND identity.channel_connection_id = v_conversation.channel_connection_id
               AND identity.customer_id = v_conversation.customer_id
             ORDER BY identity.created_at
             LIMIT 1;
        END IF;
        IF v_recipient IS NULL THEN
            CONTINUE;
        END IF;

        SELECT * INTO v_credential
          FROM channel_credentials credential
         WHERE credential.channel_connection_id = v_conversation.channel_connection_id
           AND credential.organization_id = v_conversation.organization_id;
        IF v_credential.channel_connection_id IS NULL THEN
            CONTINUE;
        END IF;

        v_attempt_no := v_message.attempt_count + 1;
        v_attempt_id := gen_random_uuid();
        UPDATE messages
           SET delivery_status = 'sending',
               attempt_count = v_attempt_no,
               lease_owner = v_worker,
               lease_expires_at = NOW() + make_interval(secs => v_lease),
               next_attempt_at = NOW(),
               updated_at = NOW()
         WHERE id = v_message.id
         RETURNING * INTO v_message;

        INSERT INTO outbound_attempts (
            id,
            organization_id,
            client_business_id,
            conversation_id,
            message_id,
            attempt_no,
            state,
            started_at
        )
        VALUES (
            v_attempt_id,
            v_conversation.organization_id,
            v_conversation.client_business_id,
            v_conversation.id,
            v_message.id,
            v_attempt_no,
            'sending',
            NOW()
        );

        RETURN QUERY SELECT
            v_message.id,
            v_attempt_id,
            v_attempt_no,
            v_conversation.organization_id,
            v_conversation.client_business_id,
            v_conversation.channel_connection_id,
            v_conversation.id,
            v_conversation.team_id,
            v_message.body,
            v_recipient,
            channel.phone_number_id,
            v_credential.ciphertext,
            v_credential.nonce,
            v_credential.key_id
        FROM (
            SELECT connection.whatsapp_phone_number_id AS phone_number_id
            FROM channel_connections connection
            WHERE connection.id = v_conversation.channel_connection_id
        ) channel;
    END LOOP;
END;
$$;

CREATE OR REPLACE FUNCTION app_validate_provider_error_code(p_error_code TEXT)
RETURNS TEXT
LANGUAGE PLPGSQL
IMMUTABLE
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF p_error_code IS NULL OR p_error_code !~ '^[a-z][a-z0-9_]{2,63}$' THEN
        RAISE EXCEPTION 'invalid_error_code' USING ERRCODE = '22023';
    END IF;
    RETURN p_error_code;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_mark_accepted(
    p_message_id UUID,
    p_attempt_id UUID,
    p_provider_message_id TEXT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_message messages;
    v_attempt outbound_attempts;
BEGIN
    IF p_provider_message_id IS NULL
       OR char_length(p_provider_message_id) NOT BETWEEN 1 AND 256
       OR p_provider_message_id ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_provider_message_id' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_message
      FROM messages
     WHERE id = p_message_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_attempt
      FROM outbound_attempts
     WHERE id = p_attempt_id
       AND message_id = p_message_id
       AND organization_id = v_message.organization_id
       AND client_business_id = v_message.client_business_id
       AND conversation_id = v_message.conversation_id
     FOR UPDATE;
    IF NOT FOUND OR v_attempt.state <> 'sending' OR v_message.delivery_status <> 'sending' THEN
        RAISE EXCEPTION 'outbound_state_conflict' USING ERRCODE = '55000';
    END IF;

    BEGIN
        UPDATE messages
           SET delivery_status = 'accepted',
               provider_message_id = p_provider_message_id,
               accepted_at = NOW(),
               lease_owner = NULL,
               lease_expires_at = NULL,
               last_error_code = NULL,
               updated_at = NOW()
         WHERE id = v_message.id;
    EXCEPTION WHEN unique_violation THEN
        RAISE EXCEPTION 'provider_message_id_conflict' USING ERRCODE = '23505';
    END;

    UPDATE outbound_attempts
       SET state = 'accepted',
           provider_message_id = p_provider_message_id,
           provider_accepted_at = NOW(),
           updated_at = NOW()
     WHERE id = p_attempt_id;

    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_mark_retry_scheduled(
    p_message_id UUID,
    p_attempt_id UUID,
    p_error_code TEXT,
    p_delay_seconds INT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_message messages;
    v_attempt outbound_attempts;
    v_error TEXT := app_validate_provider_error_code(p_error_code);
    v_delay INT := COALESCE(p_delay_seconds, 30);
BEGIN
    IF v_delay < 1 OR v_delay > 3600 THEN
        RAISE EXCEPTION 'invalid_retry_delay' USING ERRCODE = '22023';
    END IF;
    SELECT * INTO v_message
      FROM messages
     WHERE id = p_message_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_attempt
      FROM outbound_attempts
     WHERE id = p_attempt_id
       AND message_id = p_message_id
       AND organization_id = v_message.organization_id
       AND client_business_id = v_message.client_business_id
       AND conversation_id = v_message.conversation_id
     FOR UPDATE;
    IF NOT FOUND OR v_attempt.state <> 'sending' OR v_message.delivery_status <> 'sending' THEN
        RAISE EXCEPTION 'outbound_state_conflict' USING ERRCODE = '55000';
    END IF;

    UPDATE messages
       SET delivery_status = 'queued',
           last_error_code = v_error,
           next_attempt_at = NOW() + make_interval(secs => v_delay),
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE id = v_message.id;

    UPDATE outbound_attempts
       SET state = 'failed_retryable',
           error_code = v_error,
           finished_at = NOW(),
           updated_at = NOW()
     WHERE id = p_attempt_id;

    PERFORM app_write_audit(
        v_message.organization_id,
        'outbound_retry_scheduled',
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_message.client_business_id,
            'conversation_id', v_message.conversation_id,
            'attempt_no', v_attempt.attempt_no,
            'reason_code', v_error
        )
    );
    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_mark_failed(
    p_message_id UUID,
    p_attempt_id UUID,
    p_error_code TEXT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_message messages;
    v_attempt outbound_attempts;
    v_error TEXT := app_validate_provider_error_code(p_error_code);
BEGIN
    SELECT * INTO v_message
      FROM messages
     WHERE id = p_message_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_attempt
      FROM outbound_attempts
     WHERE id = p_attempt_id
       AND message_id = p_message_id
       AND organization_id = v_message.organization_id
       AND client_business_id = v_message.client_business_id
       AND conversation_id = v_message.conversation_id
     FOR UPDATE;
    IF NOT FOUND OR v_attempt.state <> 'sending' OR v_message.delivery_status <> 'sending' THEN
        RAISE EXCEPTION 'outbound_state_conflict' USING ERRCODE = '55000';
    END IF;

    UPDATE messages
       SET delivery_status = 'failed',
           failed_at = NOW(),
           last_error_code = v_error,
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE id = v_message.id;

    UPDATE outbound_attempts
       SET state = 'failed',
           error_code = v_error,
           finished_at = NOW(),
           updated_at = NOW()
     WHERE id = p_attempt_id;

    PERFORM app_write_audit(
        v_message.organization_id,
        'outbound_message_failed',
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_message.client_business_id,
            'conversation_id', v_message.conversation_id,
            'attempt_no', v_attempt.attempt_no,
            'reason_code', v_error
        )
    );
    RETURN TRUE;
END;
$$;

CREATE OR REPLACE FUNCTION outbound_mark_unknown(
    p_message_id UUID,
    p_attempt_id UUID,
    p_error_code TEXT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_message messages;
    v_attempt outbound_attempts;
    v_error TEXT := app_validate_provider_error_code(p_error_code);
BEGIN
    SELECT * INTO v_message
      FROM messages
     WHERE id = p_message_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_attempt
      FROM outbound_attempts
     WHERE id = p_attempt_id
       AND message_id = p_message_id
       AND organization_id = v_message.organization_id
       AND client_business_id = v_message.client_business_id
       AND conversation_id = v_message.conversation_id
     FOR UPDATE;
    IF NOT FOUND OR v_attempt.state <> 'sending' OR v_message.delivery_status <> 'sending' THEN
        RAISE EXCEPTION 'outbound_state_conflict' USING ERRCODE = '55000';
    END IF;

    UPDATE messages
       SET delivery_status = 'delivery_unknown',
           delivery_unknown_at = NOW(),
           last_error_code = v_error,
           lease_owner = NULL,
           lease_expires_at = NULL,
           updated_at = NOW()
     WHERE id = v_message.id;

    UPDATE outbound_attempts
       SET state = 'delivery_unknown',
           error_code = v_error,
           finished_at = NOW(),
           updated_at = NOW()
     WHERE id = p_attempt_id;

    PERFORM app_write_audit(
        v_message.organization_id,
        'outbound_attempt_ambiguous',
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_message.client_business_id,
            'conversation_id', v_message.conversation_id,
            'attempt_no', v_attempt.attempt_no,
            'reason_code', v_error
        )
    );
    RETURN TRUE;
END;
$$;

-- ---------------------------------------------------------------------------
-- WhatsApp lookup, activation matching, routing exceptions, ingestion
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION whatsapp_lookup_connection_by_phone(p_phone_number_id TEXT)
RETURNS TABLE (
    channel_connection_id UUID,
    organization_id UUID,
    client_business_id UUID,
    lifecycle_state TEXT,
    default_team_id UUID
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        channel.id,
        channel.organization_id,
        channel.client_business_id,
        channel.lifecycle_state,
        channel.default_team_id
    FROM channel_connections channel
    WHERE channel.channel_type = 'whatsapp'
      AND channel.whatsapp_phone_number_id = p_phone_number_id
    ORDER BY
        CASE WHEN channel.lifecycle_state <> 'disconnected' THEN 0 ELSE 1 END,
        channel.disconnected_at DESC NULLS LAST,
        channel.created_at DESC,
        channel.id DESC
    LIMIT 1
$$;

CREATE OR REPLACE FUNCTION whatsapp_match_activation_tests(
    p_channel_connection_id UUID,
    p_sender_phone TEXT
)
RETURNS TABLE (test_id UUID, code_hash TEXT, expires_at TIMESTAMPTZ)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT test.id, test.code_hash, test.expires_at
    FROM channel_activation_tests test
    WHERE test.channel_connection_id = p_channel_connection_id
      AND test.channel_type = 'whatsapp'
      AND test.status = 'pending'
      AND test.test_recipient_phone = p_sender_phone
      AND test.expires_at > NOW()
    ORDER BY test.created_at DESC, test.id DESC
$$;

CREATE OR REPLACE FUNCTION app_record_routing_exception(
    p_event_id UUID,
    p_organization_id UUID,
    p_client_business_id UUID,
    p_channel_connection_id UUID,
    p_reason_code TEXT,
    p_diagnostic TEXT,
    p_payload JSONB
)
RETURNS UUID
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_reason TEXT := app_validate_reason_code(p_reason_code);
    v_exception_id UUID;
BEGIN
    INSERT INTO routing_exceptions (
        organization_id,
        client_business_id,
        channel_connection_id,
        event_id,
        reason_code,
        diagnostic,
        payload
    )
    VALUES (
        p_organization_id,
        p_client_business_id,
        p_channel_connection_id,
        p_event_id,
        v_reason,
        p_diagnostic,
        p_payload
    )
    RETURNING id INTO v_exception_id;

    UPDATE whatsapp_webhook_events
       SET outcome = 'routing_exception',
           error_code = v_reason,
           processed_at = NOW()
     WHERE id = p_event_id;

    RETURN v_exception_id;
END;
$$;

CREATE OR REPLACE FUNCTION whatsapp_ingest_unattributed_event(
    p_event_key TEXT,
    p_event_type TEXT,
    p_provider_message_id TEXT,
    p_occurred_at TIMESTAMPTZ,
    p_payload JSONB,
    p_reason_code TEXT,
    p_diagnostic TEXT
)
RETURNS TABLE (
    event_id UUID,
    duplicate BOOLEAN,
    outcome TEXT,
    routing_exception_id UUID
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_event_id UUID;
    v_exception_id UUID;
    v_reason TEXT := app_validate_reason_code(p_reason_code);
    v_payload JSONB := CASE WHEN jsonb_typeof(COALESCE(p_payload, '{}'::jsonb)) = 'object'
                            THEN COALESCE(p_payload, '{}'::jsonb) ELSE '{}'::jsonb END;
BEGIN
    IF p_event_key IS NULL OR char_length(p_event_key) NOT BETWEEN 3 AND 512
       OR p_event_key ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_event_key' USING ERRCODE = '22023';
    END IF;
    IF p_event_type IS NULL OR p_event_type NOT IN ('message', 'status', 'unknown') THEN
        RAISE EXCEPTION 'invalid_event_type' USING ERRCODE = '22023';
    END IF;
    IF p_diagnostic IS NULL OR char_length(p_diagnostic) NOT BETWEEN 1 AND 512
       OR p_diagnostic ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_routing_diagnostic' USING ERRCODE = '22023';
    END IF;

    INSERT INTO whatsapp_webhook_events (
        event_key,
        event_type,
        provider_message_id,
        occurred_at,
        payload,
        outcome,
        processed_at
    )
    VALUES (
        p_event_key,
        p_event_type,
        p_provider_message_id,
        p_occurred_at,
        v_payload,
        'received',
        NOW()
    )
    ON CONFLICT (event_key) DO NOTHING
    RETURNING id INTO v_event_id;

    IF v_event_id IS NULL THEN
        SELECT event.id INTO v_event_id
          FROM whatsapp_webhook_events event
         WHERE event.event_key = p_event_key;
        RETURN QUERY SELECT v_event_id, TRUE, 'duplicate', NULL::UUID;
        RETURN;
    END IF;

    INSERT INTO routing_exceptions (
        event_id, reason_code, diagnostic, payload
    )
    VALUES (
        v_event_id, v_reason, p_diagnostic, v_payload
    )
    RETURNING id INTO v_exception_id;

    UPDATE whatsapp_webhook_events
       SET outcome = 'routing_exception',
           error_code = v_reason
     WHERE id = v_event_id;

    RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', v_exception_id;
END;
$$;

CREATE OR REPLACE FUNCTION whatsapp_ingest_event(
    p_channel_connection_id UUID,
    p_event_key TEXT,
    p_event_type TEXT,
    p_provider_message_id TEXT,
    p_occurred_at TIMESTAMPTZ,
    p_payload JSONB,
    p_sender_phone TEXT,
    p_sender_name TEXT,
    p_body TEXT,
    p_status TEXT,
    p_error_code TEXT,
    p_matched_activation_test_id UUID
)
RETURNS TABLE (
    event_id UUID,
    duplicate BOOLEAN,
    outcome TEXT,
    conversation_id UUID,
    message_id UUID,
    routing_exception_id UUID
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_business RECORD;
    v_team RECORD;
    v_event_id UUID;
    v_exception_id UUID;
    v_conversation conversations;
    v_message messages;
    v_test channel_activation_tests;
    v_test_identity_id UUID;
    v_customer_id UUID;
    v_recipient_name TEXT;
    v_occurred TIMESTAMPTZ := LEAST(COALESCE(p_occurred_at, NOW()), NOW());
    v_window_expires TIMESTAMPTZ;
    v_payload JSONB := CASE WHEN jsonb_typeof(COALESCE(p_payload, '{}'::jsonb)) = 'object'
                            THEN COALESCE(p_payload, '{}'::jsonb) ELSE '{}'::jsonb END;
    v_outcome TEXT;
    v_conversation_id UUID;
    v_message_id UUID;
    v_error TEXT;
    v_current_rank INT;
    v_new_rank INT;
    v_recipient TEXT;
    v_candidate_count INT;
BEGIN
    IF p_event_key IS NULL OR char_length(p_event_key) NOT BETWEEN 3 AND 512
       OR p_event_key ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_event_key' USING ERRCODE = '22023';
    END IF;
    IF p_event_type IS NULL OR p_event_type NOT IN ('message', 'status', 'unknown') THEN
        RAISE EXCEPTION 'invalid_event_type' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_channel
      FROM channel_connections channel
     WHERE channel.id = p_channel_connection_id
     FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;

    INSERT INTO whatsapp_webhook_events (
        organization_id,
        client_business_id,
        channel_connection_id,
        event_key,
        event_type,
        provider_message_id,
        occurred_at,
        payload,
        outcome
    )
    VALUES (
        v_channel.organization_id,
        v_channel.client_business_id,
        v_channel.id,
        p_event_key,
        p_event_type,
        p_provider_message_id,
        p_occurred_at,
        v_payload,
        'received'
    )
    ON CONFLICT (event_key) DO NOTHING
    RETURNING id INTO v_event_id;

    IF v_event_id IS NULL THEN
        SELECT event.id INTO v_event_id
          FROM whatsapp_webhook_events event
         WHERE event.event_key = p_event_key;
        RETURN QUERY SELECT v_event_id, TRUE, 'duplicate', NULL::UUID, NULL::UUID, NULL::UUID;
        RETURN;
    END IF;

    IF p_event_type = 'unknown' THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'unsupported_event', 'Authenticated WhatsApp event type is not supported', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;

    -- Status events correlate to previously accepted provider IDs and may
    -- update delivery state even while a channel is suspended or disconnected.
    IF p_event_type = 'status' THEN
        IF p_provider_message_id IS NULL OR p_status NOT IN ('sent', 'delivered', 'read', 'failed') THEN
            RAISE EXCEPTION 'invalid_status_event' USING ERRCODE = '22023';
        END IF;
        v_error := CASE WHEN p_status = 'failed'
                        THEN app_validate_provider_error_code(COALESCE(p_error_code, 'provider_failed'))
                        ELSE NULL END;

        SELECT * INTO v_message
          FROM messages message
         WHERE message.organization_id = v_channel.organization_id
           AND message.client_business_id = v_channel.client_business_id
           AND message.channel_connection_id = v_channel.id
           AND message.provider_message_id = p_provider_message_id
           AND message.direction = 'outbound'
         FOR UPDATE;
        IF NOT FOUND THEN
            -- An ambiguous send may have reached Meta without returning a
            -- provider message ID to OMICX. Reconcile only when the signed
            -- status callback identifies exactly one Delivery Unknown
            -- outbound message for the recipient on this Channel Connection.
            v_recipient := p_payload->>'recipient';
            IF v_recipient IS NOT NULL AND v_recipient ~ '^[0-9]{5,20}$' THEN
                SELECT COUNT(*)::INT INTO v_candidate_count
                  FROM messages message
                  JOIN conversations conversation
                    ON conversation.organization_id = message.organization_id
                   AND conversation.client_business_id = message.client_business_id
                   AND conversation.id = message.conversation_id
                 WHERE message.organization_id = v_channel.organization_id
                   AND message.client_business_id = v_channel.client_business_id
                   AND message.channel_connection_id = v_channel.id
                   AND message.direction = 'outbound'
                   AND message.delivery_status = 'delivery_unknown'
                   AND message.provider_message_id IS NULL
                   AND (
                       (
                           conversation.customer_id IS NOT NULL
                           AND EXISTS (
                               SELECT 1
                               FROM customer_channel_identities identity
                               WHERE identity.organization_id = v_channel.organization_id
                                 AND identity.client_business_id = v_channel.client_business_id
                                 AND identity.channel_connection_id = v_channel.id
                                 AND identity.customer_id = conversation.customer_id
                                 AND identity.provider_identity = v_recipient
                           )
                       )
                       OR (
                           conversation.test_identity_id IS NOT NULL
                           AND EXISTS (
                               SELECT 1
                               FROM test_identities test_identity
                               WHERE test_identity.organization_id = v_channel.organization_id
                                 AND test_identity.client_business_id = v_channel.client_business_id
                                 AND test_identity.id = conversation.test_identity_id
                                 AND test_identity.provider_identity = v_recipient
                           )
                       )
                   );
                IF v_candidate_count = 1 THEN
                    SELECT message.* INTO v_message
                      FROM messages message
                      JOIN conversations conversation
                        ON conversation.organization_id = message.organization_id
                       AND conversation.client_business_id = message.client_business_id
                       AND conversation.id = message.conversation_id
                     WHERE message.organization_id = v_channel.organization_id
                       AND message.client_business_id = v_channel.client_business_id
                       AND message.channel_connection_id = v_channel.id
                       AND message.direction = 'outbound'
                       AND message.delivery_status = 'delivery_unknown'
                       AND message.provider_message_id IS NULL
                       AND (
                           (
                               conversation.customer_id IS NOT NULL
                               AND EXISTS (
                                   SELECT 1
                                   FROM customer_channel_identities identity
                                   WHERE identity.organization_id = v_channel.organization_id
                                     AND identity.client_business_id = v_channel.client_business_id
                                     AND identity.channel_connection_id = v_channel.id
                                     AND identity.customer_id = conversation.customer_id
                                     AND identity.provider_identity = v_recipient
                               )
                           )
                           OR (
                               conversation.test_identity_id IS NOT NULL
                               AND EXISTS (
                                   SELECT 1
                                   FROM test_identities test_identity
                                   WHERE test_identity.organization_id = v_channel.organization_id
                                     AND test_identity.client_business_id = v_channel.client_business_id
                                     AND test_identity.id = conversation.test_identity_id
                                     AND test_identity.provider_identity = v_recipient
                               )
                           )
                       )
                     FOR UPDATE;
                    BEGIN
                        UPDATE messages
                           SET provider_message_id = p_provider_message_id,
                               updated_at = NOW()
                         WHERE id = v_message.id;
                        UPDATE outbound_attempts attempt
                           SET provider_message_id = p_provider_message_id,
                               updated_at = NOW()
                         WHERE attempt.message_id = v_message.id
                           AND attempt.state = 'delivery_unknown'
                           AND attempt.provider_message_id IS NULL;
                    EXCEPTION WHEN unique_violation THEN
                        v_message := NULL;
                    END;
                END IF;
            END IF;
        END IF;
        IF v_message.id IS NULL THEN
            UPDATE whatsapp_webhook_events
               SET outcome = 'unmatched_status', processed_at = NOW()
             WHERE id = v_event_id;
            RETURN QUERY SELECT v_event_id, FALSE, 'unmatched_status', NULL::UUID, NULL::UUID, NULL::UUID;
            RETURN;
        END IF;

        SELECT * INTO v_conversation
          FROM conversations conversation
         WHERE conversation.id = v_message.conversation_id
         FOR UPDATE;

        IF p_status = 'failed' THEN
            IF v_message.delivery_status IN ('delivered', 'read') THEN
                UPDATE whatsapp_webhook_events
                   SET outcome = 'status_ignored', processed_at = NOW()
                 WHERE id = v_event_id;
                RETURN QUERY SELECT v_event_id, FALSE, 'status_ignored', v_conversation.id, v_message.id, NULL::UUID;
                RETURN;
            END IF;

            UPDATE messages
               SET delivery_status = 'failed',
                   failed_at = NOW(),
                   last_error_code = v_error,
                   updated_at = NOW()
             WHERE id = v_message.id;

            UPDATE outbound_attempts attempt
               SET state = 'failed',
                   error_code = v_error,
                   finished_at = NOW(),
                   updated_at = NOW()
             WHERE attempt.message_id = v_message.id
               AND attempt.provider_message_id = p_provider_message_id;

            IF v_conversation.is_activation_test AND v_conversation.activation_test_id IS NOT NULL THEN
                SELECT * INTO v_channel
                  FROM channel_connections channel
                 WHERE channel.id = v_conversation.channel_connection_id
                 FOR UPDATE;
                IF v_channel.lifecycle_state = 'pending_verification' THEN
                    SELECT * INTO v_test
                      FROM channel_activation_tests test
                     WHERE test.id = v_conversation.activation_test_id
                     FOR UPDATE;
                    IF v_test.status IN ('pending', 'code_received') THEN
                        UPDATE channel_activation_tests
                           SET status = 'failed',
                               failure_code = 'delivery_failed',
                               completed_at = NOW(),
                               updated_at = NOW()
                         WHERE id = v_test.id;
                    END IF;
                END IF;
            END IF;

            UPDATE whatsapp_webhook_events
               SET outcome = 'status_processed', processed_at = NOW()
             WHERE id = v_event_id;
            RETURN QUERY SELECT v_event_id, FALSE, 'status_processed', v_conversation.id, v_message.id, NULL::UUID;
            RETURN;
        END IF;

        v_current_rank := CASE v_message.delivery_status
            WHEN 'accepted' THEN 1
            WHEN 'sent' THEN 2
            WHEN 'delivered' THEN 3
            WHEN 'read' THEN 4
            ELSE 0
        END;
        v_new_rank := CASE p_status
            WHEN 'sent' THEN 2
            WHEN 'delivered' THEN 3
            WHEN 'read' THEN 4
            ELSE 0
        END;

        IF v_message.delivery_status = 'failed' OR v_new_rank <= v_current_rank THEN
            UPDATE whatsapp_webhook_events
               SET outcome = 'status_ignored', processed_at = NOW()
             WHERE id = v_event_id;
            RETURN QUERY SELECT v_event_id, FALSE, 'status_ignored', v_conversation.id, v_message.id, NULL::UUID;
            RETURN;
        END IF;

        UPDATE messages
           SET delivery_status = p_status,
               sent_at = CASE WHEN p_status = 'sent' THEN COALESCE(sent_at, NOW()) ELSE sent_at END,
               delivered_at = CASE WHEN p_status = 'delivered' THEN COALESCE(delivered_at, NOW()) ELSE delivered_at END,
               read_at = CASE WHEN p_status = 'read' THEN COALESCE(read_at, NOW()) ELSE read_at END,
               updated_at = NOW()
         WHERE id = v_message.id;

        UPDATE outbound_attempts attempt
           SET state = p_status,
               finished_at = CASE WHEN p_status IN ('delivered', 'read') THEN NOW() ELSE finished_at END,
               updated_at = NOW()
         WHERE attempt.message_id = v_message.id
           AND attempt.provider_message_id = p_provider_message_id;

        v_outcome := 'status_processed';
        IF p_status IN ('delivered', 'read')
           AND v_conversation.is_activation_test
           AND v_conversation.activation_test_id IS NOT NULL THEN
            SELECT * INTO v_channel
              FROM channel_connections channel
             WHERE channel.id = v_conversation.channel_connection_id
             FOR UPDATE;
            IF v_channel.lifecycle_state = 'pending_verification'
               AND v_channel.channel_type = 'whatsapp' THEN
                SELECT * INTO v_test
                  FROM channel_activation_tests test
                 WHERE test.id = v_conversation.activation_test_id
                   AND test.channel_connection_id = v_channel.id
                 FOR UPDATE;
                IF v_test.status IN ('pending', 'code_received') AND v_test.expires_at > NOW() THEN
                    UPDATE channel_activation_tests
                       SET status = 'succeeded',
                           completed_at = NOW(),
                           updated_at = NOW()
                     WHERE id = v_test.id;
                    UPDATE channel_connections
                       SET lifecycle_state = 'active',
                           activated_at = NOW(),
                           suspended_at = NULL,
                           updated_at = NOW()
                     WHERE id = v_channel.id;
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
                    v_outcome := 'activation_completed';
                ELSIF v_test.status IN ('pending', 'code_received') AND v_test.expires_at <= NOW() THEN
                    UPDATE channel_activation_tests
                       SET status = 'expired',
                           failure_code = 'verification_expired',
                           completed_at = NOW(),
                           updated_at = NOW()
                     WHERE id = v_test.id;
                END IF;
            END IF;
        END IF;

        UPDATE whatsapp_webhook_events
           SET outcome = v_outcome, processed_at = NOW()
         WHERE id = v_event_id;
        RETURN QUERY SELECT v_event_id, FALSE, v_outcome, v_conversation.id, v_message.id, NULL::UUID;
        RETURN;
    END IF;

    -- Inbound message event gates.
    IF v_channel.lifecycle_state = 'suspended' THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'channel_suspended', 'Channel Connection is suspended', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;
    IF v_channel.lifecycle_state = 'disconnected' THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'channel_disconnected', 'Channel Connection is disconnected', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;
    IF v_channel.lifecycle_state NOT IN ('active', 'pending_verification') THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'channel_not_active', 'Channel Connection is not active', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;

    SELECT business.lifecycle_state INTO v_business
      FROM client_businesses business
     WHERE business.organization_id = v_channel.organization_id
       AND business.id = v_channel.client_business_id;
    IF v_business.lifecycle_state IS DISTINCT FROM 'active' THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'client_business_inactive', 'Client Business is not active', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;

    SELECT team.lifecycle_state INTO v_team
      FROM teams team
     WHERE team.organization_id = v_channel.organization_id
       AND team.client_business_id = v_channel.client_business_id
       AND team.id = v_channel.default_team_id;
    IF v_team.lifecycle_state IS DISTINCT FROM 'active' THEN
        v_exception_id := app_record_routing_exception(
            v_event_id, v_channel.organization_id, v_channel.client_business_id,
            v_channel.id, 'default_team_inactive', 'Default receiving Team is not active', v_payload
        );
        RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
        RETURN;
    END IF;

    IF p_provider_message_id IS NULL
       OR char_length(p_provider_message_id) NOT BETWEEN 1 AND 256
       OR p_provider_message_id ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_provider_message_id' USING ERRCODE = '22023';
    END IF;
    IF p_sender_phone IS NULL OR p_sender_phone !~ '^[0-9]{5,20}$' THEN
        RAISE EXCEPTION 'invalid_sender_phone' USING ERRCODE = '22023';
    END IF;
    IF p_body IS NULL
       OR btrim(p_body) = ''
       OR char_length(p_body) > 4096
       OR translate(p_body, E'\n\t', '') ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_message_body' USING ERRCODE = '22023';
    END IF;

    v_window_expires := v_occurred + INTERVAL '24 hours';

    IF v_channel.lifecycle_state = 'pending_verification' THEN
        IF p_matched_activation_test_id IS NULL THEN
            v_exception_id := app_record_routing_exception(
                v_event_id, v_channel.organization_id, v_channel.client_business_id,
                v_channel.id, 'invalid_activation_code', 'Inbound message did not match the pending activation test', v_payload
            );
            RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
            RETURN;
        END IF;

        SELECT * INTO v_test
          FROM channel_activation_tests test
         WHERE test.id = p_matched_activation_test_id
           AND test.organization_id = v_channel.organization_id
           AND test.client_business_id = v_channel.client_business_id
           AND test.channel_connection_id = v_channel.id
           AND test.channel_type = 'whatsapp'
           AND test.test_recipient_phone = p_sender_phone
         FOR UPDATE;
        IF NOT FOUND THEN
            v_exception_id := app_record_routing_exception(
                v_event_id, v_channel.organization_id, v_channel.client_business_id,
                v_channel.id, 'invalid_activation_code', 'Inbound message did not match the pending activation test', v_payload
            );
            RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
            RETURN;
        END IF;
        IF v_test.status <> 'pending' THEN
            v_exception_id := app_record_routing_exception(
                v_event_id, v_channel.organization_id, v_channel.client_business_id,
                v_channel.id, 'invalid_activation_code', 'Activation code is not pending', v_payload
            );
            RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
            RETURN;
        END IF;
        IF v_test.expires_at <= NOW() THEN
            UPDATE channel_activation_tests
               SET status = 'expired',
                   failure_code = 'verification_expired',
                   completed_at = NOW(),
                   updated_at = NOW()
             WHERE id = v_test.id;
            v_exception_id := app_record_routing_exception(
                v_event_id, v_channel.organization_id, v_channel.client_business_id,
                v_channel.id, 'verification_code_expired', 'Activation code has expired', v_payload
            );
            RETURN QUERY SELECT v_event_id, FALSE, 'routing_exception', NULL::UUID, NULL::UUID, v_exception_id;
            RETURN;
        END IF;

        UPDATE channel_activation_tests
           SET status = 'code_received',
               code_received_at = NOW(),
               updated_at = NOW()
         WHERE id = v_test.id;

        INSERT INTO test_identities (
            organization_id,
            client_business_id,
            channel_connection_id,
            activation_test_id,
            provider_identity
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_channel.id,
            v_test.id,
            p_sender_phone
        )
        ON CONFLICT (activation_test_id) DO UPDATE
           SET provider_identity = EXCLUDED.provider_identity
        RETURNING id INTO v_test_identity_id;

        INSERT INTO conversations (
            organization_id,
            client_business_id,
            channel_connection_id,
            team_id,
            test_identity_id,
            status,
            is_activation_test,
            activation_test_id,
            last_inbound_at,
            whatsapp_reply_window_expires_at
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_channel.id,
            v_channel.default_team_id,
            v_test_identity_id,
            'open',
            TRUE,
            v_test.id,
            v_occurred,
            v_window_expires
        )
        RETURNING * INTO v_conversation;

        INSERT INTO messages (
            organization_id,
            client_business_id,
            conversation_id,
            channel_connection_id,
            direction,
            author_type,
            body,
            provider_message_id
        )
        VALUES (
            v_conversation.organization_id,
            v_conversation.client_business_id,
            v_conversation.id,
            v_conversation.channel_connection_id,
            'inbound',
            'test_identity',
            p_body,
            p_provider_message_id
        )
        RETURNING * INTO v_message;

        UPDATE whatsapp_webhook_events
           SET outcome = 'test_message_processed', processed_at = NOW()
         WHERE id = v_event_id;
        RETURN QUERY SELECT v_event_id, FALSE, 'test_message_processed',
            v_conversation.id, v_message.id, NULL::UUID;
        RETURN;
    END IF;

    -- Active channel: resolve/create the Customer and Channel Identity, then
    -- append to or create the single non-resolved Conversation.
    PERFORM pg_advisory_xact_lock(
        hashtextextended('wa_identity:' || v_channel.id::TEXT || ':' || p_sender_phone, 0)
    );

    v_recipient_name := CASE
        WHEN p_sender_name IS NOT NULL
             AND btrim(p_sender_name) <> ''
             AND char_length(btrim(p_sender_name)) <= 120
             AND btrim(p_sender_name) !~ '[[:cntrl:]]'
        THEN btrim(p_sender_name)
        ELSE NULL
    END;

    SELECT identity.customer_id INTO v_customer_id
      FROM customer_channel_identities identity
     WHERE identity.organization_id = v_channel.organization_id
       AND identity.client_business_id = v_channel.client_business_id
       AND identity.channel_connection_id = v_channel.id
       AND identity.provider_identity = p_sender_phone;
    IF v_customer_id IS NULL THEN
        INSERT INTO customers (
            organization_id, client_business_id, display_name
        )
        VALUES (
            v_channel.organization_id, v_channel.client_business_id, v_recipient_name
        )
        RETURNING id INTO v_customer_id;
        INSERT INTO customer_channel_identities (
            organization_id,
            client_business_id,
            customer_id,
            channel_connection_id,
            provider_identity
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_customer_id,
            v_channel.id,
            p_sender_phone
        );
    ELSIF v_recipient_name IS NOT NULL THEN
        UPDATE customers
           SET display_name = v_recipient_name,
               updated_at = NOW()
         WHERE id = v_customer_id
           AND organization_id = v_channel.organization_id
           AND client_business_id = v_channel.client_business_id;
    END IF;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.organization_id = v_channel.organization_id
       AND conversation.client_business_id = v_channel.client_business_id
       AND conversation.channel_connection_id = v_channel.id
       AND conversation.customer_id = v_customer_id
       AND conversation.status <> 'resolved'
     ORDER BY conversation.created_at DESC, conversation.id DESC
     LIMIT 1
     FOR UPDATE;

    IF NOT FOUND THEN
        INSERT INTO conversations (
            organization_id,
            client_business_id,
            channel_connection_id,
            team_id,
            customer_id,
            status,
            is_activation_test,
            last_inbound_at,
            whatsapp_reply_window_expires_at
        )
        VALUES (
            v_channel.organization_id,
            v_channel.client_business_id,
            v_channel.id,
            v_channel.default_team_id,
            v_customer_id,
            'open',
            FALSE,
            v_occurred,
            v_window_expires
        )
        RETURNING * INTO v_conversation;
    ELSE
        UPDATE conversations
           SET status = CASE WHEN status = 'pending' THEN 'open' ELSE status END,
               last_inbound_at = GREATEST(COALESCE(last_inbound_at, v_occurred), v_occurred),
               whatsapp_reply_window_expires_at = GREATEST(
                   COALESCE(whatsapp_reply_window_expires_at, v_window_expires),
                   v_window_expires
               ),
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
        body,
        provider_message_id
    )
    VALUES (
        v_conversation.organization_id,
        v_conversation.client_business_id,
        v_conversation.id,
        v_conversation.channel_connection_id,
        'inbound',
        'customer',
        p_body,
        p_provider_message_id
    )
    RETURNING * INTO v_message;

    UPDATE whatsapp_webhook_events
       SET outcome = 'message_processed', processed_at = NOW()
     WHERE id = v_event_id;

    RETURN QUERY SELECT v_event_id, FALSE, 'message_processed',
        v_conversation.id, v_message.id, NULL::UUID;
END;
$$;

-- ---------------------------------------------------------------------------
-- Test-data and payload retention maintenance
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION channels_purge_expired_test_content()
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_cutoff TIMESTAMPTZ := NOW() - INTERVAL '30 days';
    v_deleted INT := 0;
    v_total INT := 0;
BEGIN
    -- Activation-test content is purged 30 days after the terminal outcome
    -- (succeeded, failed, expired, or cancelled), not 30 days after creation.
    DELETE FROM outbound_attempts attempt
     USING messages message, conversations conversation, channel_activation_tests test
     WHERE attempt.message_id = message.id
       AND message.conversation_id = conversation.id
       AND conversation.is_activation_test
       AND conversation.activation_test_id = test.id
       AND test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff;
    GET DIAGNOSTICS v_deleted = ROW_COUNT;
    v_total := v_total + v_deleted;

    DELETE FROM messages message
     USING conversations conversation, channel_activation_tests test
     WHERE message.conversation_id = conversation.id
       AND conversation.is_activation_test
       AND conversation.activation_test_id = test.id
       AND test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff;
    GET DIAGNOSTICS v_deleted = ROW_COUNT;
    v_total := v_total + v_deleted;

    DELETE FROM conversations conversation
     USING channel_activation_tests test
     WHERE conversation.is_activation_test
       AND conversation.activation_test_id = test.id
       AND test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff;
    GET DIAGNOSTICS v_deleted = ROW_COUNT;
    v_total := v_total + v_deleted;

    DELETE FROM test_identities test_identity
     USING channel_activation_tests test
     WHERE test_identity.activation_test_id = test.id
       AND test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff
       AND NOT EXISTS (
           SELECT 1 FROM conversations conversation
           WHERE conversation.test_identity_id = test_identity.id
       );

    DELETE FROM visitors visitor
     USING channel_activation_tests test
     WHERE visitor.is_test
       AND visitor.activation_test_id = test.id
       AND test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff
       AND NOT EXISTS (
           SELECT 1 FROM conversations conversation
           WHERE conversation.visitor_id = visitor.id
       );

    -- Keep minimized terminal attempt metadata (scope, lifecycle timestamps,
    -- outcome, creator) while removing the recipient phone and code verifier.
    UPDATE channel_activation_tests test
       SET test_recipient_phone = NULL,
           code_hash = NULL,
           redacted_at = NOW(),
           updated_at = NOW()
     WHERE test.status IN ('succeeded', 'failed', 'expired', 'cancelled')
       AND COALESCE(test.completed_at, test.expires_at) < v_cutoff
       AND test.redacted_at IS NULL;

    UPDATE whatsapp_webhook_events
       SET payload = '{}'::jsonb
     WHERE payload_purge_after < NOW()
       AND payload <> '{}'::jsonb;

    UPDATE routing_exceptions
       SET payload = NULL
     WHERE payload_purge_after < NOW()
       AND payload IS NOT NULL;

    RETURN v_total;
END;
$$;

GRANT EXECUTE ON FUNCTION outbound_reap_expired_leases() TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_fail_ineligible_queued() TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_claim_next(TEXT, INT, INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_mark_accepted(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_mark_retry_scheduled(UUID, UUID, TEXT, INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_mark_failed(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION outbound_mark_unknown(UUID, UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION whatsapp_lookup_connection_by_phone(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION whatsapp_match_activation_tests(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION whatsapp_ingest_unattributed_event(TEXT, TEXT, TEXT, TIMESTAMPTZ, JSONB, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION whatsapp_ingest_event(UUID, TEXT, TEXT, TEXT, TIMESTAMPTZ, JSONB, TEXT, TEXT, TEXT, TEXT, TEXT, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION channels_purge_expired_test_content() TO omicx_app;

REVOKE ALL ON FUNCTION outbound_reap_expired_leases() FROM PUBLIC;
REVOKE ALL ON FUNCTION outbound_fail_ineligible_queued() FROM PUBLIC;
REVOKE ALL ON FUNCTION outbound_claim_next(TEXT, INT, INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_validate_provider_error_code(TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION outbound_mark_accepted(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION outbound_mark_retry_scheduled(UUID, UUID, TEXT, INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION outbound_mark_failed(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION outbound_mark_unknown(UUID, UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION whatsapp_lookup_connection_by_phone(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION whatsapp_match_activation_tests(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_record_routing_exception(UUID, UUID, UUID, UUID, TEXT, TEXT, JSONB) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION whatsapp_ingest_unattributed_event(TEXT, TEXT, TEXT, TIMESTAMPTZ, JSONB, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION whatsapp_ingest_event(UUID, TEXT, TEXT, TEXT, TIMESTAMPTZ, JSONB, TEXT, TEXT, TEXT, TEXT, TEXT, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION channels_purge_expired_test_content() FROM PUBLIC;
