-- Step 04 concurrency fix: lock the candidate message row as part of the
-- claim query so READ COMMITTED EvalPlanQual rechecks reject a queued row that
-- another worker committed as `sending` after this statement took its snapshot.
-- Previously only the conversation row was locked; a stale snapshot could pick
-- an already-claimed message as the sole LIMIT candidate and return no rows,
-- leaving the next eligible conversation unclaimed for that worker cycle.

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
            message.id AS message_id,
            message.created_at AS queued_at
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
        JOIN messages message
          ON message.organization_id = conversation.organization_id
         AND message.client_business_id = conversation.client_business_id
         AND message.conversation_id = conversation.id
         AND message.direction = 'outbound'
         AND message.delivery_status = 'queued'
         AND message.queue_released_at IS NULL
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
          AND message.next_attempt_at <= NOW()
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
          AND NOT EXISTS (
              SELECT 1
              FROM messages earlier
              WHERE earlier.organization_id = conversation.organization_id
                AND earlier.client_business_id = conversation.client_business_id
                AND earlier.conversation_id = conversation.id
                AND earlier.direction = 'outbound'
                AND earlier.delivery_status = 'queued'
                AND earlier.queue_released_at IS NULL
                AND (earlier.created_at, earlier.id) < (message.created_at, message.id)
          )
        ORDER BY message.created_at, message.id
        LIMIT v_limit
        FOR UPDATE OF conversation, message SKIP LOCKED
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

REVOKE ALL ON FUNCTION outbound_claim_next(TEXT, INT, INT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION outbound_claim_next(TEXT, INT, INT) TO omicx_app;
