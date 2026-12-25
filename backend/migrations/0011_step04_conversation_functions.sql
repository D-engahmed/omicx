-- Step 04: Staff conversation lifecycle, assignment, replies, recovery
-- decisions, and read helpers. Every mutation is server-authorized inside a
-- security-definer function and records an audit event.

CREATE OR REPLACE FUNCTION app_current_membership(p_organization_id UUID)
RETURNS TABLE (
    membership_id UUID,
    user_account_id UUID,
    role TEXT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT membership.id, membership.user_account_id, membership.role
    FROM organization_memberships membership
    WHERE membership.organization_id = p_organization_id
      AND membership.user_account_id = app_current_user_id()
      AND membership.state = 'active'
$$;

CREATE OR REPLACE FUNCTION app_actor_can_manage_conversation(
    p_conversation conversations,
    p_membership_id UUID,
    p_role TEXT
)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT p_membership_id IS NOT NULL AND (
        p_role IN ('owner', 'administrator')
        OR (
            p_role = 'supervisor'
            AND EXISTS (
                SELECT 1
                FROM supervisor_client_business_assignments assignment
                WHERE assignment.organization_id = p_conversation.organization_id
                  AND assignment.membership_id = p_membership_id
                  AND assignment.client_business_id = p_conversation.client_business_id
                  AND assignment.removed_at IS NULL
            )
        )
        OR p_conversation.assigned_membership_id = p_membership_id
    )
$$;

CREATE OR REPLACE FUNCTION conversation_assign_self(p_conversation_id UUID)
RETURNS conversations
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF v_actor.role = 'supervisor' THEN
        RAISE EXCEPTION 'conversation_claim_forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.assigned_membership_id IS NOT NULL THEN
        RAISE EXCEPTION 'conversation_already_assigned' USING ERRCODE = '55000';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM team_memberships team_membership
        JOIN teams team
          ON team.organization_id = team_membership.organization_id
         AND team.id = team_membership.team_id
         AND team.lifecycle_state = 'active'
        JOIN client_businesses business
          ON business.organization_id = team.organization_id
         AND business.id = team.client_business_id
         AND business.lifecycle_state = 'active'
        WHERE team_membership.organization_id = v_conversation.organization_id
          AND team_membership.team_id = v_conversation.team_id
          AND team_membership.membership_id = v_actor.membership_id
          AND team_membership.state = 'active'
    ) THEN
        RAISE EXCEPTION 'conversation_claim_forbidden' USING ERRCODE = '42501';
    END IF;

    UPDATE conversations
       SET assigned_membership_id = v_actor.membership_id,
           updated_at = NOW(),
           version = version + 1
     WHERE id = v_conversation.id
     RETURNING * INTO v_conversation;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'conversation_claimed',
        'conversation',
        v_conversation.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'team_id', v_conversation.team_id,
            'membership_id', v_actor.membership_id
        )
    );
    RETURN v_conversation;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_assign(
    p_conversation_id UUID,
    p_target_membership_id UUID
)
RETURNS conversations
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_target RECORD;
    v_previous UUID;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.assigned_membership_id = p_target_membership_id THEN
        RAISE EXCEPTION 'conversation_already_assigned' USING ERRCODE = '55000';
    END IF;

    SELECT membership.role, membership.state
      INTO v_target
      FROM organization_memberships membership
     WHERE membership.organization_id = v_conversation.organization_id
       AND membership.id = p_target_membership_id
     FOR SHARE;
    IF v_target.role IS NULL THEN
        RAISE EXCEPTION 'membership_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_target.state <> 'active'
       OR v_target.role NOT IN ('owner', 'administrator', 'support_agent')
       OR NOT EXISTS (
           SELECT 1
           FROM team_memberships team_membership
           JOIN teams team
             ON team.organization_id = team_membership.organization_id
            AND team.id = team_membership.team_id
            AND team.lifecycle_state = 'active'
           JOIN client_businesses business
             ON business.organization_id = team.organization_id
            AND business.id = team.client_business_id
            AND business.lifecycle_state = 'active'
           WHERE team_membership.organization_id = v_conversation.organization_id
             AND team_membership.team_id = v_conversation.team_id
             AND team_membership.membership_id = p_target_membership_id
             AND team_membership.state = 'active'
       ) THEN
        RAISE EXCEPTION 'invalid_conversation_handler' USING ERRCODE = '22023';
    END IF;

    v_previous := v_conversation.assigned_membership_id;
    UPDATE conversations
       SET assigned_membership_id = p_target_membership_id,
           updated_at = NOW(),
           version = version + 1
     WHERE id = v_conversation.id
     RETURNING * INTO v_conversation;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        CASE WHEN v_previous IS NULL THEN 'conversation_assigned'
             ELSE 'conversation_reassigned' END,
        'conversation',
        v_conversation.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'team_id', v_conversation.team_id,
            'membership_id', p_target_membership_id,
            'previous_membership_id', v_previous
        )
    );
    RETURN v_conversation;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_return_to_queue(p_conversation_id UUID)
RETURNS conversations
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_previous UUID;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.assigned_membership_id IS NULL THEN
        RAISE EXCEPTION 'conversation_already_unassigned' USING ERRCODE = '55000';
    END IF;

    v_previous := v_conversation.assigned_membership_id;
    UPDATE conversations
       SET assigned_membership_id = NULL,
           updated_at = NOW(),
           version = version + 1
     WHERE id = v_conversation.id
     RETURNING * INTO v_conversation;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'conversation_returned_to_queue',
        'conversation',
        v_conversation.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'team_id', v_conversation.team_id,
            'membership_id', v_previous
        )
    );
    RETURN v_conversation;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_transfer_team(
    p_conversation_id UUID,
    p_team_id UUID
)
RETURNS conversations
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_team RECORD;
    v_previous_team UUID;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;

    SELECT team.lifecycle_state INTO v_team
      FROM teams team
     WHERE team.id = p_team_id
       AND team.organization_id = v_conversation.organization_id
       AND team.client_business_id = v_conversation.client_business_id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'team_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_team.lifecycle_state <> 'active' THEN
        RAISE EXCEPTION 'team_inactive' USING ERRCODE = '22023';
    END IF;
    IF v_conversation.team_id = p_team_id THEN
        RAISE EXCEPTION 'conversation_already_in_team' USING ERRCODE = '55000';
    END IF;

    v_previous_team := v_conversation.team_id;
    UPDATE conversations
       SET team_id = p_team_id,
           assigned_membership_id = NULL,
           updated_at = NOW(),
           version = version + 1
     WHERE id = v_conversation.id
     RETURNING * INTO v_conversation;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'conversation_transferred',
        'conversation',
        v_conversation.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'team_id', p_team_id,
            'previous_team_id', v_previous_team
        )
    );
    RETURN v_conversation;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_set_status(
    p_conversation_id UUID,
    p_status TEXT
)
RETURNS conversations
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_channel channel_connections;
    v_test channel_activation_tests;
    v_has_reply BOOLEAN;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;
    IF p_status NOT IN ('pending', 'resolved') THEN
        RAISE EXCEPTION 'invalid_conversation_status' USING ERRCODE = '22023';
    END IF;

    IF p_status = 'pending' THEN
        IF v_conversation.status = 'pending' THEN
            RETURN v_conversation;
        END IF;
        UPDATE conversations
           SET status = 'pending',
               updated_at = NOW(),
               version = version + 1
         WHERE id = v_conversation.id
         RETURNING * INTO v_conversation;

        PERFORM app_write_audit(
            v_conversation.organization_id,
            'conversation_marked_pending',
            'conversation',
            v_conversation.id,
            jsonb_build_object(
                'client_business_id', v_conversation.client_business_id,
                'team_id', v_conversation.team_id
            )
        );
        RETURN v_conversation;
    END IF;

    UPDATE conversations
       SET status = 'resolved',
           resolved_at = NOW(),
           resolved_by_membership_id = v_actor.membership_id,
           updated_at = NOW(),
           version = version + 1
     WHERE id = v_conversation.id
     RETURNING * INTO v_conversation;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'conversation_resolved',
        'conversation',
        v_conversation.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'team_id', v_conversation.team_id,
            'membership_id', v_actor.membership_id
        )
    );

    IF v_conversation.is_activation_test AND v_conversation.activation_test_id IS NOT NULL THEN
        SELECT * INTO v_channel
          FROM channel_connections
         WHERE id = v_conversation.channel_connection_id
         FOR UPDATE;
        IF v_channel.channel_type = 'website_chat'
           AND v_channel.lifecycle_state = 'pending_verification' THEN
            SELECT * INTO v_test
              FROM channel_activation_tests
             WHERE id = v_conversation.activation_test_id
               AND channel_connection_id = v_conversation.channel_connection_id
             FOR UPDATE;
            IF v_test.status IN ('pending', 'code_received') AND v_test.expires_at > NOW() THEN
                SELECT EXISTS (
                    SELECT 1
                    FROM messages message
                    WHERE message.organization_id = v_conversation.organization_id
                      AND message.client_business_id = v_conversation.client_business_id
                      AND message.conversation_id = v_conversation.id
                      AND message.direction = 'outbound'
                      AND message.author_type = 'agent'
                ) INTO v_has_reply;
                IF NOT v_has_reply THEN
                    RAISE EXCEPTION 'activation_test_reply_required' USING ERRCODE = '55000';
                END IF;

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

                UPDATE visitors
                   SET revoked_at = COALESCE(revoked_at, NOW())
                 WHERE organization_id = v_channel.organization_id
                   AND client_business_id = v_channel.client_business_id
                   AND channel_connection_id = v_channel.id
                   AND is_test;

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

    RETURN v_conversation;
END;
$$;

CREATE OR REPLACE FUNCTION app_validate_message_body(p_body TEXT)
RETURNS TEXT
LANGUAGE PLPGSQL
IMMUTABLE
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF p_body IS NULL
       OR btrim(p_body) = ''
       OR char_length(p_body) > 4096
       OR translate(p_body, E'\n\t', '') ~ '[[:cntrl:]]' THEN
        RAISE EXCEPTION 'invalid_message_body' USING ERRCODE = '22023';
    END IF;
    RETURN p_body;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_send_reply(
    p_conversation_id UUID,
    p_body TEXT
)
RETURNS messages
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_channel channel_connections;
    v_team_state TEXT;
    v_business_state TEXT;
    v_message messages;
    v_body TEXT := app_validate_message_body(p_body);
    v_test channel_activation_tests;
    v_delivery_status TEXT;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF v_conversation.assigned_membership_id IS DISTINCT FROM v_actor.membership_id THEN
        RAISE EXCEPTION 'assignment_required' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = v_conversation.channel_connection_id
       AND organization_id = v_conversation.organization_id
       AND client_business_id = v_conversation.client_business_id
     FOR SHARE;
    IF v_channel.id IS NULL THEN
        RAISE EXCEPTION 'channel_not_found' USING ERRCODE = 'P0002';
    END IF;

    IF v_channel.lifecycle_state <> 'active' THEN
        IF v_conversation.is_activation_test
           AND v_channel.lifecycle_state = 'pending_verification'
           AND v_conversation.activation_test_id IS NOT NULL THEN
            SELECT * INTO v_test
              FROM channel_activation_tests test
             WHERE test.id = v_conversation.activation_test_id
               AND test.channel_connection_id = v_channel.id
               AND test.status IN ('pending', 'code_received')
               AND test.expires_at > NOW();
            IF NOT FOUND THEN
                RAISE EXCEPTION 'channel_not_active' USING ERRCODE = '55000';
            END IF;
        ELSE
            RAISE EXCEPTION 'channel_not_active' USING ERRCODE = '55000';
        END IF;
    END IF;

    SELECT team.lifecycle_state, business.lifecycle_state
      INTO v_team_state, v_business_state
      FROM teams team
      JOIN client_businesses business
        ON business.organization_id = team.organization_id
       AND business.id = team.client_business_id
     WHERE team.organization_id = v_conversation.organization_id
       AND team.client_business_id = v_conversation.client_business_id
       AND team.id = v_conversation.team_id;
    IF v_team_state IS DISTINCT FROM 'active' OR v_business_state IS DISTINCT FROM 'active' THEN
        RAISE EXCEPTION 'channel_not_active' USING ERRCODE = '55000';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM team_memberships team_membership
        JOIN teams team
          ON team.organization_id = team_membership.organization_id
         AND team.id = team_membership.team_id
         AND team.lifecycle_state = 'active'
        WHERE team_membership.organization_id = v_conversation.organization_id
          AND team_membership.team_id = v_conversation.team_id
          AND team_membership.membership_id = v_actor.membership_id
          AND team_membership.state = 'active'
    ) THEN
        RAISE EXCEPTION 'conversation_reply_forbidden' USING ERRCODE = '42501';
    END IF;

    IF v_channel.channel_type = 'website_chat' THEN
        INSERT INTO messages (
            organization_id,
            client_business_id,
            conversation_id,
            channel_connection_id,
            direction,
            author_type,
            author_membership_id,
            body,
            delivery_status,
            delivered_at
        )
        VALUES (
            v_conversation.organization_id,
            v_conversation.client_business_id,
            v_conversation.id,
            v_conversation.channel_connection_id,
            'outbound',
            'agent',
            v_actor.membership_id,
            v_body,
            'delivered',
            NOW()
        )
        RETURNING * INTO v_message;
    ELSE
        IF v_conversation.whatsapp_reply_window_expires_at IS NULL
           OR v_conversation.whatsapp_reply_window_expires_at <= NOW() THEN
            RAISE EXCEPTION 'reply_window_closed' USING ERRCODE = '55000';
        END IF;
        INSERT INTO messages (
            organization_id,
            client_business_id,
            conversation_id,
            channel_connection_id,
            direction,
            author_type,
            author_membership_id,
            body,
            delivery_status,
            queued_at,
            next_attempt_at
        )
        VALUES (
            v_conversation.organization_id,
            v_conversation.client_business_id,
            v_conversation.id,
            v_conversation.channel_connection_id,
            'outbound',
            'agent',
            v_actor.membership_id,
            v_body,
            'queued',
            NOW(),
            NOW()
        )
        RETURNING * INTO v_message;
    END IF;

    UPDATE conversations
       SET updated_at = NOW()
     WHERE id = v_conversation.id;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        CASE WHEN v_channel.channel_type = 'website_chat'
             THEN 'agent_message_created' ELSE 'outbound_message_queued' END,
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'conversation_id', v_conversation.id,
            'team_id', v_conversation.team_id,
            'membership_id', v_actor.membership_id
        )
    );

    RETURN v_message;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_retry_message(
    p_conversation_id UUID,
    p_message_id UUID
)
RETURNS messages
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_channel channel_connections;
    v_message messages;
    v_previous_state TEXT;
    v_test channel_activation_tests;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.assigned_membership_id IS DISTINCT FROM v_actor.membership_id THEN
        RAISE EXCEPTION 'assignment_required' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_channel
      FROM channel_connections
     WHERE id = v_conversation.channel_connection_id
     FOR SHARE;
    IF v_channel.channel_type <> 'whatsapp' THEN
        RAISE EXCEPTION 'message_not_retryable' USING ERRCODE = '55000';
    END IF;
    IF v_channel.lifecycle_state <> 'active' THEN
        IF v_conversation.is_activation_test
           AND v_channel.lifecycle_state = 'pending_verification'
           AND v_conversation.activation_test_id IS NOT NULL THEN
            SELECT * INTO v_test
              FROM channel_activation_tests test
             WHERE test.id = v_conversation.activation_test_id
               AND test.channel_connection_id = v_channel.id
               AND test.status IN ('pending', 'code_received')
               AND test.expires_at > NOW();
            IF NOT FOUND THEN
                RAISE EXCEPTION 'channel_not_active' USING ERRCODE = '55000';
            END IF;
        ELSE
            RAISE EXCEPTION 'channel_not_active' USING ERRCODE = '55000';
        END IF;
    END IF;
    IF v_conversation.whatsapp_reply_window_expires_at IS NULL
       OR v_conversation.whatsapp_reply_window_expires_at <= NOW() THEN
        RAISE EXCEPTION 'reply_window_closed' USING ERRCODE = '55000';
    END IF;

    SELECT * INTO v_message
      FROM messages message
     WHERE message.id = p_message_id
       AND message.conversation_id = v_conversation.id
       AND message.organization_id = v_conversation.organization_id
       AND message.client_business_id = v_conversation.client_business_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_message.direction <> 'outbound'
       OR v_message.delivery_status NOT IN ('failed', 'delivery_unknown') THEN
        RAISE EXCEPTION 'message_not_retryable' USING ERRCODE = '55000';
    END IF;
    IF v_message.queue_released_at IS NOT NULL THEN
        RAISE EXCEPTION 'message_recovery_decision_recorded' USING ERRCODE = '55000';
    END IF;

    v_previous_state := v_message.delivery_status;
    UPDATE messages
       SET delivery_status = 'queued',
           provider_message_id = NULL,
           accepted_at = NULL,
           sent_at = NULL,
           delivered_at = NULL,
           read_at = NULL,
           failed_at = NULL,
           delivery_unknown_at = NULL,
           last_error_code = NULL,
           lease_owner = NULL,
           lease_expires_at = NULL,
           queue_released_at = NULL,
           queue_release_reason = NULL,
           queued_at = NOW(),
           next_attempt_at = NOW(),
           updated_at = NOW()
     WHERE id = v_message.id
     RETURNING * INTO v_message;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'message_retry_requested',
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'conversation_id', v_conversation.id,
            'team_id', v_conversation.team_id,
            'membership_id', v_actor.membership_id,
            'previous_state', v_previous_state,
            'reason_code', 'operator_retry'
        )
    );

    RETURN v_message;
END;
$$;

CREATE OR REPLACE FUNCTION conversation_skip_message(
    p_conversation_id UUID,
    p_message_id UUID
)
RETURNS messages
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_actor RECORD;
    v_message messages;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations
     WHERE id = p_conversation_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'conversation_not_found' USING ERRCODE = 'P0002';
    END IF;
    SELECT * INTO v_actor
      FROM app_current_membership(v_conversation.organization_id);
    IF v_actor.membership_id IS NULL THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.status = 'resolved' THEN
        RAISE EXCEPTION 'conversation_resolved' USING ERRCODE = '55000';
    END IF;
    IF NOT app_actor_can_manage_conversation(
        v_conversation, v_actor.membership_id, v_actor.role
    ) THEN
        RAISE EXCEPTION 'conversation_management_forbidden' USING ERRCODE = '42501';
    END IF;
    IF v_conversation.assigned_membership_id IS DISTINCT FROM v_actor.membership_id THEN
        RAISE EXCEPTION 'assignment_required' USING ERRCODE = '42501';
    END IF;

    SELECT * INTO v_message
      FROM messages message
     WHERE message.id = p_message_id
       AND message.conversation_id = v_conversation.id
       AND message.organization_id = v_conversation.organization_id
       AND message.client_business_id = v_conversation.client_business_id
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'message_not_found' USING ERRCODE = 'P0002';
    END IF;
    IF v_message.direction <> 'outbound'
       OR v_message.delivery_status NOT IN ('failed', 'delivery_unknown') THEN
        RAISE EXCEPTION 'message_not_skippable' USING ERRCODE = '55000';
    END IF;
    IF v_message.queue_released_at IS NOT NULL THEN
        RETURN v_message;
    END IF;

    UPDATE messages
       SET queue_released_at = NOW(),
           queue_release_reason = 'skip_and_continue',
           updated_at = NOW()
     WHERE id = v_message.id
     RETURNING * INTO v_message;

    PERFORM app_write_audit(
        v_conversation.organization_id,
        'message_skipped',
        'message',
        v_message.id,
        jsonb_build_object(
            'client_business_id', v_conversation.client_business_id,
            'conversation_id', v_conversation.id,
            'team_id', v_conversation.team_id,
            'membership_id', v_actor.membership_id,
            'previous_state', v_message.delivery_status,
            'reason_code', 'skip_and_continue'
        )
    );

    RETURN v_message;
END;
$$;

-- ---------------------------------------------------------------------------
-- Read helpers that expose narrowly scoped labels/emails without widening RLS
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION conversation_participant(p_conversation_id UUID)
RETURNS TABLE (participant_type TEXT, participant_detail TEXT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        CASE
            WHEN conversation.customer_id IS NOT NULL THEN 'customer'
            WHEN conversation.test_identity_id IS NOT NULL THEN 'test_identity'
            ELSE 'visitor'
        END AS participant_type,
        CASE
            WHEN conversation.customer_id IS NOT NULL THEN (
                SELECT identity.provider_identity
                FROM customer_channel_identities identity
                WHERE identity.organization_id = conversation.organization_id
                  AND identity.client_business_id = conversation.client_business_id
                  AND identity.customer_id = conversation.customer_id
                  AND identity.channel_connection_id = conversation.channel_connection_id
                ORDER BY identity.created_at
                LIMIT 1
            )
            WHEN conversation.test_identity_id IS NOT NULL THEN (
                SELECT test_identity.provider_identity
                FROM test_identities test_identity
                WHERE test_identity.organization_id = conversation.organization_id
                  AND test_identity.client_business_id = conversation.client_business_id
                  AND test_identity.id = conversation.test_identity_id
            )
            ELSE (
                SELECT visitor.host_origin
                FROM visitors visitor
                WHERE visitor.organization_id = conversation.organization_id
                  AND visitor.client_business_id = conversation.client_business_id
                  AND visitor.id = conversation.visitor_id
            )
        END AS participant_detail
    FROM conversations conversation
    WHERE conversation.id = p_conversation_id
      AND app_can_read_conversation(conversation.id)
$$;

CREATE OR REPLACE FUNCTION conversation_assigned_email(p_conversation_id UUID)
RETURNS TEXT
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT account.email
    FROM conversations conversation
    JOIN organization_memberships membership
      ON membership.organization_id = conversation.organization_id
     AND membership.id = conversation.assigned_membership_id
    JOIN user_accounts account
      ON account.id = membership.user_account_id
    WHERE conversation.id = p_conversation_id
      AND app_can_read_conversation(conversation.id)
$$;

CREATE OR REPLACE FUNCTION message_author_email(p_message_id UUID)
RETURNS TEXT
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT account.email
    FROM messages message
    JOIN organization_memberships membership
      ON membership.organization_id = message.organization_id
     AND membership.id = message.author_membership_id
    JOIN user_accounts account
      ON account.id = membership.user_account_id
    WHERE message.id = p_message_id
      AND app_can_read_conversation(message.conversation_id)
$$;

CREATE OR REPLACE FUNCTION conversation_eligible_handlers(p_conversation_id UUID)
RETURNS TABLE (membership_id UUID, email TEXT, role TEXT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT membership.id, account.email, membership.role
    FROM conversations conversation
    JOIN team_memberships team_membership
      ON team_membership.organization_id = conversation.organization_id
     AND team_membership.team_id = conversation.team_id
     AND team_membership.state = 'active'
    JOIN organization_memberships membership
      ON membership.organization_id = team_membership.organization_id
     AND membership.id = team_membership.membership_id
     AND membership.state = 'active'
     AND membership.role IN ('owner', 'administrator', 'support_agent')
    JOIN user_accounts account
      ON account.id = membership.user_account_id
    WHERE conversation.id = p_conversation_id
      AND app_can_read_conversation(conversation.id)
    ORDER BY account.email, membership.id
$$;

CREATE OR REPLACE FUNCTION conversation_transferable_teams(p_conversation_id UUID)
RETURNS TABLE (id UUID, name TEXT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT team.id, team.name
    FROM conversations conversation
    JOIN teams team
      ON team.organization_id = conversation.organization_id
     AND team.client_business_id = conversation.client_business_id
     AND team.id <> conversation.team_id
     AND team.lifecycle_state = 'active'
    WHERE conversation.id = p_conversation_id
      AND app_can_read_conversation(conversation.id)
    ORDER BY team.name, team.id
$$;

GRANT EXECUTE ON FUNCTION app_current_membership(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_assign_self(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_assign(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_return_to_queue(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_transfer_team(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_set_status(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_send_reply(UUID, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_retry_message(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_skip_message(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_participant(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_assigned_email(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION message_author_email(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_eligible_handlers(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION conversation_transferable_teams(UUID) TO omicx_app;

REVOKE ALL ON FUNCTION app_current_membership(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_actor_can_manage_conversation(conversations, UUID, TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION conversation_assign_self(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_assign(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_return_to_queue(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_transfer_team(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_set_status(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_validate_message_body(TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION conversation_send_reply(UUID, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_retry_message(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_skip_message(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_participant(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_assigned_email(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION message_author_email(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_eligible_handlers(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION conversation_transferable_teams(UUID) FROM PUBLIC;
