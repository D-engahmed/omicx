-- Step 05: durable per-membership Notification inbox and realtime event stream.
--
-- PostgreSQL is authoritative. Every domain trigger below writes the
-- Notification and/or member event in the same transaction as the business
-- change. Redis is only a wake-up transport. No event or Notification contains
-- message bodies, credentials, or customer/visitor PII.

-- ---------------------------------------------------------------------------
-- Tables
-- ---------------------------------------------------------------------------

CREATE TABLE notifications (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    recipient_membership_id UUID NOT NULL,
    notification_type TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id UUID NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    dedupe_key TEXT NOT NULL,
    read_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT notifications_membership_fk
        FOREIGN KEY (organization_id, recipient_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE CASCADE,
    CONSTRAINT notifications_type_valid
        CHECK (notification_type ~ '^[a-z][a-z0-9_]{2,63}$'),
    CONSTRAINT notifications_entity_type_valid
        CHECK (entity_type IN ('conversation', 'message', 'channel_connection', 'membership', 'notification')),
    CONSTRAINT notifications_metadata_object
        CHECK (jsonb_typeof(metadata) = 'object'),
    CONSTRAINT notifications_dedupe_key_valid
        CHECK (char_length(dedupe_key) BETWEEN 1 AND 256 AND dedupe_key !~ '[[:cntrl:]]'),
    CONSTRAINT notifications_dedupe_unique
        UNIQUE (organization_id, recipient_membership_id, dedupe_key)
);

CREATE INDEX notifications_inbox_idx
    ON notifications (organization_id, recipient_membership_id, created_at DESC, id DESC);
CREATE INDEX notifications_unread_idx
    ON notifications (organization_id, recipient_membership_id, created_at DESC, id DESC)
    WHERE read_at IS NULL;
CREATE INDEX notifications_retention_idx
    ON notifications (created_at, id);

CREATE TABLE member_event_counters (
    membership_id UUID PRIMARY KEY,
    organization_id UUID NOT NULL,
    last_sequence BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT member_event_counters_membership_fk
        FOREIGN KEY (organization_id, membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE CASCADE,
    CONSTRAINT member_event_counters_nonnegative CHECK (last_sequence >= 0)
);

CREATE TABLE member_realtime_events (
    event_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    recipient_membership_id UUID NOT NULL,
    sequence BIGINT NOT NULL,
    event_type TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id UUID NOT NULL,
    entity_version BIGINT,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    dedupe_key TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    notified_at TIMESTAMPTZ,
    CONSTRAINT member_realtime_events_membership_fk
        FOREIGN KEY (organization_id, recipient_membership_id)
        REFERENCES organization_memberships (organization_id, id) ON DELETE CASCADE,
    CONSTRAINT member_realtime_events_sequence_unique
        UNIQUE (recipient_membership_id, sequence),
    CONSTRAINT member_realtime_events_dedupe_unique
        UNIQUE (organization_id, recipient_membership_id, dedupe_key),
    CONSTRAINT member_realtime_events_sequence_positive CHECK (sequence > 0),
    CONSTRAINT member_realtime_events_type_valid
        CHECK (event_type ~ '^[a-z][a-z0-9_]{2,63}$'),
    CONSTRAINT member_realtime_events_entity_type_valid
        CHECK (entity_type IN ('conversation', 'message', 'channel_connection', 'membership', 'notification')),
    CONSTRAINT member_realtime_events_payload_object
        CHECK (jsonb_typeof(payload) = 'object'),
    CONSTRAINT member_realtime_events_dedupe_key_valid
        CHECK (char_length(dedupe_key) BETWEEN 1 AND 256 AND dedupe_key !~ '[[:cntrl:]]')
);

CREATE INDEX member_realtime_events_replay_idx
    ON member_realtime_events (recipient_membership_id, sequence);
CREATE INDEX member_realtime_events_pending_wakeup_idx
    ON member_realtime_events (created_at, sequence)
    WHERE notified_at IS NULL;
CREATE INDEX member_realtime_events_retention_idx
    ON member_realtime_events (created_at, event_id);

-- Short-lived, single-use, narrowly scoped Visitor WebSocket tickets. Only the
-- SHA-256 hash is stored; the raw ticket never appears in the database or logs.
CREATE TABLE visitor_realtime_tickets (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL,
    client_business_id UUID NOT NULL,
    channel_connection_id UUID NOT NULL,
    visitor_id UUID NOT NULL,
    host_origin TEXT NOT NULL,
    ticket_hash TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    CONSTRAINT visitor_realtime_tickets_visitor_fk
        FOREIGN KEY (organization_id, client_business_id, visitor_id)
        REFERENCES visitors (organization_id, client_business_id, id) ON DELETE CASCADE,
    CONSTRAINT visitor_realtime_tickets_channel_fk
        FOREIGN KEY (organization_id, client_business_id, channel_connection_id)
        REFERENCES channel_connections (organization_id, client_business_id, id) ON DELETE CASCADE,
    CONSTRAINT visitor_realtime_tickets_hash_unique UNIQUE (ticket_hash),
    CONSTRAINT visitor_realtime_tickets_hash_valid CHECK (ticket_hash ~ '^[A-Za-z0-9_-]{43}$'),
    CONSTRAINT visitor_realtime_tickets_expiry CHECK (expires_at > created_at)
);

CREATE INDEX visitor_realtime_tickets_expiry_idx
    ON visitor_realtime_tickets (expires_at);

-- ---------------------------------------------------------------------------
-- RLS helpers
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_can_read_notification(p_notification_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM notifications notification
        JOIN organization_memberships membership
          ON membership.organization_id = notification.organization_id
         AND membership.id = notification.recipient_membership_id
         AND membership.user_account_id = app_current_user_id()
         AND membership.state = 'active'
        WHERE notification.id = p_notification_id
    )
$$;

CREATE OR REPLACE FUNCTION app_can_read_member_event(p_event_id UUID)
RETURNS BOOLEAN
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM member_realtime_events event
        JOIN organization_memberships membership
          ON membership.organization_id = event.organization_id
         AND membership.id = event.recipient_membership_id
         AND membership.user_account_id = app_current_user_id()
         AND membership.state = 'active'
        WHERE event.event_id = p_event_id
    )
$$;

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
CREATE POLICY notifications_self_select ON notifications
    FOR SELECT USING (app_can_read_notification(id));

ALTER TABLE member_event_counters ENABLE ROW LEVEL SECURITY;
ALTER TABLE member_realtime_events ENABLE ROW LEVEL SECURITY;
CREATE POLICY member_realtime_events_self_select ON member_realtime_events
    FOR SELECT USING (app_can_read_member_event(event_id));

ALTER TABLE visitor_realtime_tickets ENABLE ROW LEVEL SECURITY;

-- ---------------------------------------------------------------------------
-- Recipient resolution
-- ---------------------------------------------------------------------------

-- Active Support Agents/Owners/Administrators who have an active Team
-- Membership in the Team. Optionally includes active Supervisors assigned to
-- the Client Business.
CREATE OR REPLACE FUNCTION app_team_event_recipients(
    p_organization_id UUID,
    p_client_business_id UUID,
    p_team_id UUID,
    p_include_supervisors BOOLEAN
)
RETURNS TABLE (membership_id UUID)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT candidate.membership_id
    FROM (
        SELECT team_membership.membership_id
        FROM team_memberships team_membership
        JOIN teams team
          ON team.organization_id = team_membership.organization_id
         AND team.id = team_membership.team_id
         AND team.client_business_id = p_client_business_id
         AND team.lifecycle_state = 'active'
        JOIN organization_memberships membership
          ON membership.organization_id = team_membership.organization_id
         AND membership.id = team_membership.membership_id
         AND membership.state = 'active'
         AND membership.role IN ('owner', 'administrator', 'support_agent')
        WHERE team_membership.organization_id = p_organization_id
          AND team_membership.team_id = p_team_id
          AND team_membership.state = 'active'

        UNION ALL

        SELECT assignment.membership_id
        FROM supervisor_client_business_assignments assignment
        JOIN organization_memberships membership
          ON membership.organization_id = assignment.organization_id
         AND membership.id = assignment.membership_id
         AND membership.state = 'active'
         AND membership.role = 'supervisor'
        WHERE p_include_supervisors
          AND assignment.organization_id = p_organization_id
          AND assignment.client_business_id = p_client_business_id
          AND assignment.removed_at IS NULL
    ) candidate
    ORDER BY candidate.membership_id
$$;

-- Members currently authorized to read a Conversation for non-notification
-- state-change events. This intentionally avoids fan-out to every manager in
-- the Organization.
CREATE OR REPLACE FUNCTION app_conversation_event_audience(p_conversation_id UUID)
RETURNS TABLE (membership_id UUID)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT candidate.membership_id
    FROM (
        SELECT conversation.assigned_membership_id AS membership_id
        FROM conversations conversation
        JOIN organization_memberships membership
          ON membership.organization_id = conversation.organization_id
         AND membership.id = conversation.assigned_membership_id
         AND membership.state = 'active'
        WHERE conversation.id = p_conversation_id
          AND conversation.assigned_membership_id IS NOT NULL

        UNION ALL

        SELECT team_recipient.membership_id
        FROM conversations conversation
        CROSS JOIN LATERAL app_team_event_recipients(
            conversation.organization_id,
            conversation.client_business_id,
            conversation.team_id,
            TRUE
        ) team_recipient
        WHERE conversation.id = p_conversation_id
          AND conversation.assigned_membership_id IS NULL
          AND conversation.status <> 'resolved'
    ) candidate
    ORDER BY candidate.membership_id
$$;

CREATE OR REPLACE FUNCTION app_conversation_website_visitor(p_conversation_id UUID)
RETURNS UUID
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT conversation.visitor_id
    FROM conversations conversation
    JOIN channel_connections channel
      ON channel.organization_id = conversation.organization_id
     AND channel.client_business_id = conversation.client_business_id
     AND channel.id = conversation.channel_connection_id
    WHERE conversation.id = p_conversation_id
      AND channel.channel_type = 'website_chat'
      AND conversation.visitor_id IS NOT NULL
$$;

CREATE OR REPLACE FUNCTION app_conversation_visitor_latest_message_id(p_conversation_id UUID)
RETURNS UUID
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT message.id
    FROM messages message
    WHERE message.conversation_id = p_conversation_id
    ORDER BY message.created_at DESC, message.id DESC
    LIMIT 1
$$;

-- ---------------------------------------------------------------------------
-- Event and Notification emission
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_emit_member_event(
    p_organization_id UUID,
    p_recipient_membership_id UUID,
    p_event_type TEXT,
    p_entity_type TEXT,
    p_entity_id UUID,
    p_entity_version BIGINT,
    p_payload JSONB,
    p_dedupe_key TEXT
)
RETURNS UUID
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_sequence BIGINT;
    v_event_id UUID;
BEGIN
    IF p_organization_id IS NULL OR p_recipient_membership_id IS NULL THEN
        RETURN NULL;
    END IF;
    IF p_entity_type NOT IN ('conversation', 'message', 'channel_connection', 'membership', 'notification') THEN
        RAISE EXCEPTION 'invalid_realtime_entity_type' USING ERRCODE = '22023';
    END IF;
    IF p_payload IS NULL OR jsonb_typeof(p_payload) <> 'object' THEN
        p_payload := '{}'::jsonb;
    END IF;

    -- Serialize sequence allocation and dedupe per Membership. Callers iterate
    -- recipient IDs in ascending order to keep lock acquisition deterministic.
    INSERT INTO member_event_counters (membership_id, organization_id)
    VALUES (p_recipient_membership_id, p_organization_id)
    ON CONFLICT (membership_id) DO NOTHING;

    SELECT counter.last_sequence
      INTO v_sequence
      FROM member_event_counters counter
     WHERE counter.membership_id = p_recipient_membership_id
       FOR UPDATE;

    IF NOT EXISTS (
        SELECT 1
        FROM organization_memberships membership
        WHERE membership.organization_id = p_organization_id
          AND membership.id = p_recipient_membership_id
          AND membership.state = 'active'
    ) THEN
        RETURN NULL;
    END IF;

    SELECT event.event_id
      INTO v_event_id
      FROM member_realtime_events event
     WHERE event.organization_id = p_organization_id
       AND event.recipient_membership_id = p_recipient_membership_id
       AND event.dedupe_key = p_dedupe_key;
    IF v_event_id IS NOT NULL THEN
        RETURN v_event_id;
    END IF;

    v_sequence := v_sequence + 1;
    UPDATE member_event_counters
       SET last_sequence = v_sequence,
           updated_at = NOW()
     WHERE membership_id = p_recipient_membership_id;

    INSERT INTO member_realtime_events (
        organization_id,
        recipient_membership_id,
        sequence,
        event_type,
        entity_type,
        entity_id,
        entity_version,
        payload,
        dedupe_key
    )
    VALUES (
        p_organization_id,
        p_recipient_membership_id,
        v_sequence,
        p_event_type,
        p_entity_type,
        p_entity_id,
        p_entity_version,
        p_payload,
        p_dedupe_key
    )
    RETURNING event_id INTO v_event_id;

    RETURN v_event_id;
END;
$$;

CREATE OR REPLACE FUNCTION app_create_notification_and_event(
    p_organization_id UUID,
    p_recipient_membership_id UUID,
    p_notification_type TEXT,
    p_entity_type TEXT,
    p_entity_id UUID,
    p_metadata JSONB,
    p_dedupe_key TEXT,
    p_event_type TEXT,
    p_entity_version BIGINT
)
RETURNS BOOLEAN
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_notification_id UUID;
    v_existing UUID;
    v_payload JSONB;
BEGIN
    IF p_metadata IS NULL OR jsonb_typeof(p_metadata) <> 'object' THEN
        v_payload := '{}'::jsonb;
    ELSE
        v_payload := p_metadata;
    END IF;

    -- Lock the Membership counter first so duplicate logical Notifications from
    -- concurrent transactions are serialized without creating sequence gaps.
    INSERT INTO member_event_counters (membership_id, organization_id)
    VALUES (p_recipient_membership_id, p_organization_id)
    ON CONFLICT (membership_id) DO NOTHING;
    PERFORM 1
      FROM member_event_counters
     WHERE membership_id = p_recipient_membership_id
       FOR UPDATE;

    IF NOT EXISTS (
        SELECT 1
        FROM organization_memberships membership
        WHERE membership.organization_id = p_organization_id
          AND membership.id = p_recipient_membership_id
          AND membership.state = 'active'
    ) THEN
        RETURN FALSE;
    END IF;

    SELECT notification.id
      INTO v_existing
      FROM notifications notification
     WHERE notification.organization_id = p_organization_id
       AND notification.recipient_membership_id = p_recipient_membership_id
       AND notification.dedupe_key = p_dedupe_key;
    IF v_existing IS NOT NULL THEN
        RETURN FALSE;
    END IF;

    INSERT INTO notifications (
        organization_id,
        recipient_membership_id,
        notification_type,
        entity_type,
        entity_id,
        metadata,
        dedupe_key
    )
    VALUES (
        p_organization_id,
        p_recipient_membership_id,
        p_notification_type,
        p_entity_type,
        p_entity_id,
        v_payload,
        p_dedupe_key
    )
    ON CONFLICT (organization_id, recipient_membership_id, dedupe_key) DO NOTHING
    RETURNING id INTO v_notification_id;

    IF v_notification_id IS NULL THEN
        RETURN FALSE;
    END IF;

    PERFORM app_emit_member_event(
        p_organization_id,
        p_recipient_membership_id,
        p_event_type,
        p_entity_type,
        p_entity_id,
        p_entity_version,
        v_payload || jsonb_build_object('notification_id', v_notification_id),
        p_dedupe_key
    );
    RETURN TRUE;
END;
$$;

-- ---------------------------------------------------------------------------
-- Domain triggers (atomic business change + Notification/event persistence)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_conversation_after_insert()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_recipient RECORD;
    v_payload JSONB := jsonb_build_object(
        'conversation_id', NEW.id,
        'client_business_id', NEW.client_business_id,
        'team_id', NEW.team_id
    );
BEGIN
    FOR v_recipient IN
        SELECT recipient.membership_id
        FROM app_team_event_recipients(
            NEW.organization_id, NEW.client_business_id, NEW.team_id, TRUE
        ) recipient
        ORDER BY recipient.membership_id
    LOOP
        PERFORM app_create_notification_and_event(
            NEW.organization_id,
            v_recipient.membership_id,
            'conversation_queue',
            'conversation',
            NEW.id,
            v_payload,
            'conversation_queue:' || NEW.id::TEXT,
            'conversation_created',
            NEW.version
        );
    END LOOP;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION app_conversation_after_update()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_recipient RECORD;
    v_payload JSONB := jsonb_build_object(
        'conversation_id', NEW.id,
        'client_business_id', NEW.client_business_id,
        'team_id', NEW.team_id
    );
BEGIN
    IF NEW.assigned_membership_id IS NOT NULL
       AND NEW.assigned_membership_id IS DISTINCT FROM OLD.assigned_membership_id THEN
        PERFORM app_create_notification_and_event(
            NEW.organization_id,
            NEW.assigned_membership_id,
            'conversation_assigned',
            'conversation',
            NEW.id,
            v_payload || jsonb_build_object('assigned_membership_id', NEW.assigned_membership_id),
            'conversation_assigned:' || NEW.id::TEXT || ':v' || NEW.version::TEXT,
            'conversation_assigned',
            NEW.version
        );
    END IF;

    IF NEW.team_id IS DISTINCT FROM OLD.team_id THEN
        FOR v_recipient IN
            SELECT recipient.membership_id
            FROM app_team_event_recipients(
                NEW.organization_id, NEW.client_business_id, NEW.team_id, FALSE
            ) recipient
            ORDER BY recipient.membership_id
        LOOP
            PERFORM app_create_notification_and_event(
                NEW.organization_id,
                v_recipient.membership_id,
                'conversation_transferred',
                'conversation',
                NEW.id,
                v_payload,
                'conversation_transferred:' || NEW.id::TEXT || ':v' || NEW.version::TEXT,
                'conversation_transferred',
                NEW.version
            );
        END LOOP;
    END IF;

    IF NEW.assigned_membership_id IS NULL
       AND OLD.assigned_membership_id IS NOT NULL
       AND NEW.team_id = OLD.team_id THEN
        FOR v_recipient IN
            SELECT recipient.membership_id
            FROM app_conversation_event_audience(NEW.id) recipient
            ORDER BY recipient.membership_id
        LOOP
            PERFORM app_emit_member_event(
                NEW.organization_id,
                v_recipient.membership_id,
                'conversation_queue_updated',
                'conversation',
                NEW.id,
                NEW.version,
                v_payload,
                'conversation_queue_updated:' || NEW.id::TEXT || ':v' || NEW.version::TEXT
            );
        END LOOP;
    END IF;

    IF NEW.status IS DISTINCT FROM OLD.status THEN
        FOR v_recipient IN
            SELECT recipient.membership_id
            FROM app_conversation_event_audience(NEW.id) recipient
            ORDER BY recipient.membership_id
        LOOP
            PERFORM app_emit_member_event(
                NEW.organization_id,
                v_recipient.membership_id,
                'conversation_status_changed',
                'conversation',
                NEW.id,
                NEW.version,
                v_payload || jsonb_build_object('status', NEW.status),
                'conversation_status:' || NEW.id::TEXT || ':v' || NEW.version::TEXT
            );
        END LOOP;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER conversations_step05_notify_insert
    AFTER INSERT ON conversations
    FOR EACH ROW
    EXECUTE FUNCTION app_conversation_after_insert();

CREATE TRIGGER conversations_step05_notify_update
    AFTER UPDATE OF assigned_membership_id, team_id, status ON conversations
    FOR EACH ROW
    EXECUTE FUNCTION app_conversation_after_update();

CREATE OR REPLACE FUNCTION app_message_after_insert()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_recipient RECORD;
    v_payload JSONB;
BEGIN
    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.id = NEW.conversation_id;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;

    v_payload := jsonb_build_object(
        'conversation_id', NEW.conversation_id,
        'message_id', NEW.id,
        'client_business_id', NEW.client_business_id,
        'team_id', v_conversation.team_id,
        'direction', NEW.direction
    );

    IF NEW.direction = 'inbound' THEN
        IF v_conversation.assigned_membership_id IS NOT NULL THEN
            PERFORM app_create_notification_and_event(
                NEW.organization_id,
                v_conversation.assigned_membership_id,
                'inbound_message',
                'message',
                NEW.id,
                v_payload,
                'inbound_message:' || NEW.id::TEXT,
                'message_received',
                v_conversation.version
            );
        ELSE
            FOR v_recipient IN
                SELECT recipient.membership_id
                FROM app_conversation_event_audience(NEW.conversation_id) recipient
                ORDER BY recipient.membership_id
            LOOP
                PERFORM app_emit_member_event(
                    NEW.organization_id,
                    v_recipient.membership_id,
                    'message_received',
                    'message',
                    NEW.id,
                    v_conversation.version,
                    v_payload,
                    'message_received:' || NEW.id::TEXT
                );
            END LOOP;
        END IF;
    ELSE
        IF v_conversation.assigned_membership_id IS NOT NULL THEN
            PERFORM app_emit_member_event(
                NEW.organization_id,
                v_conversation.assigned_membership_id,
                'message_created',
                'message',
                NEW.id,
                v_conversation.version,
                v_payload,
                'message_created:' || NEW.id::TEXT
            );
        ELSIF NEW.author_membership_id IS NOT NULL THEN
            PERFORM app_emit_member_event(
                NEW.organization_id,
                NEW.author_membership_id,
                'message_created',
                'message',
                NEW.id,
                v_conversation.version,
                v_payload,
                'message_created:' || NEW.id::TEXT
            );
        END IF;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER messages_step05_notify_insert
    AFTER INSERT ON messages
    FOR EACH ROW
    EXECUTE FUNCTION app_message_after_insert();

CREATE OR REPLACE FUNCTION app_message_after_update()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_conversation conversations;
    v_recipient RECORD;
    v_payload JSONB;
    v_event_dedupe TEXT;
    v_notification_dedupe TEXT;
BEGIN
    IF NEW.direction <> 'outbound' THEN
        RETURN NEW;
    END IF;
    IF NEW.delivery_status IS NOT DISTINCT FROM OLD.delivery_status
       AND NEW.queue_released_at IS NOT DISTINCT FROM OLD.queue_released_at THEN
        RETURN NEW;
    END IF;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.id = NEW.conversation_id;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;

    v_payload := jsonb_build_object(
        'conversation_id', NEW.conversation_id,
        'message_id', NEW.id,
        'client_business_id', NEW.client_business_id,
        'team_id', v_conversation.team_id,
        'delivery_status', NEW.delivery_status,
        'queue_released', NEW.queue_released_at IS NOT NULL
    );
    v_event_dedupe := 'message_status:' || NEW.id::TEXT || ':' ||
        COALESCE(NEW.delivery_status, '') || ':' || NEW.attempt_count::TEXT || ':' ||
        COALESCE(NEW.queue_release_reason, '');

    FOR v_recipient IN
        SELECT audience.membership_id
        FROM app_conversation_event_audience(NEW.conversation_id) audience
        ORDER BY audience.membership_id
    LOOP
        PERFORM app_emit_member_event(
            NEW.organization_id,
            v_recipient.membership_id,
            'message_status_changed',
            'message',
            NEW.id,
            NEW.attempt_count::BIGINT,
            v_payload,
            v_event_dedupe
        );
    END LOOP;

    IF NEW.delivery_status IN ('failed', 'delivery_unknown')
       AND NEW.delivery_status IS DISTINCT FROM OLD.delivery_status THEN
        v_notification_dedupe := 'outbound_intervention:' || NEW.id::TEXT || ':' || NEW.attempt_count::TEXT;
        IF v_conversation.assigned_membership_id IS NOT NULL THEN
            PERFORM app_create_notification_and_event(
                NEW.organization_id,
                v_conversation.assigned_membership_id,
                'outbound_intervention',
                'message',
                NEW.id,
                v_payload,
                v_notification_dedupe,
                'outbound_intervention',
                NEW.attempt_count::BIGINT
            );
        ELSE
            FOR v_recipient IN
                SELECT recipient.membership_id
                FROM app_team_event_recipients(
                    NEW.organization_id,
                    NEW.client_business_id,
                    v_conversation.team_id,
                    FALSE
                ) recipient
                ORDER BY recipient.membership_id
            LOOP
                PERFORM app_create_notification_and_event(
                    NEW.organization_id,
                    v_recipient.membership_id,
                    'outbound_intervention',
                    'message',
                    NEW.id,
                    v_payload,
                    v_notification_dedupe,
                    'outbound_intervention',
                    NEW.attempt_count::BIGINT
                );
            END LOOP;
        END IF;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER messages_step05_notify_update
    AFTER UPDATE OF delivery_status, queue_released_at ON messages
    FOR EACH ROW
    EXECUTE FUNCTION app_message_after_update();

CREATE OR REPLACE FUNCTION app_channel_after_update()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_recipient RECORD;
    v_payload JSONB := jsonb_build_object(
        'channel_connection_id', NEW.id,
        'client_business_id', NEW.client_business_id,
        'channel_type', NEW.channel_type
    );
BEGIN
    IF OLD.lifecycle_state = 'active'
       AND NEW.lifecycle_state = 'suspended' THEN
        FOR v_recipient IN
            SELECT membership.id AS membership_id
            FROM organization_memberships membership
            WHERE membership.organization_id = NEW.organization_id
              AND membership.state = 'active'
              AND membership.role IN ('owner', 'administrator')
            ORDER BY membership.id
        LOOP
            PERFORM app_create_notification_and_event(
                NEW.organization_id,
                v_recipient.membership_id,
                'channel_health_failure',
                'channel_connection',
                NEW.id,
                v_payload,
                'channel_health_failure:' || NEW.id::TEXT || ':' || COALESCE(NEW.suspended_at::TEXT, NEW.updated_at::TEXT),
                'channel_health_failure',
                NULL
            );
        END LOOP;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER channel_connections_step05_notify_update
    AFTER UPDATE OF lifecycle_state ON channel_connections
    FOR EACH ROW
    EXECUTE FUNCTION app_channel_after_update();

-- ---------------------------------------------------------------------------
-- Staff Notification API functions
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION notification_mark_read(p_notification_id UUID)
RETURNS notifications
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_require_user_id();
    v_notification notifications;
    v_was_unread BOOLEAN;
BEGIN
    SELECT notification.*
      INTO v_notification
      FROM notifications notification
      JOIN organization_memberships membership
        ON membership.organization_id = notification.organization_id
       AND membership.id = notification.recipient_membership_id
       AND membership.user_account_id = v_user_id
       AND membership.state = 'active'
     WHERE notification.id = p_notification_id
       FOR UPDATE OF notification;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'notification_not_found' USING ERRCODE = 'P0002';
    END IF;

    v_was_unread := v_notification.read_at IS NULL;
    IF v_was_unread THEN
        UPDATE notifications
           SET read_at = NOW()
         WHERE id = v_notification.id
         RETURNING * INTO v_notification;

        PERFORM app_emit_member_event(
            v_notification.organization_id,
            v_notification.recipient_membership_id,
            'notifications_updated',
            'notification',
            v_notification.id,
            NULL,
            jsonb_build_object('notification_id', v_notification.id),
            'notification_read:' || v_notification.id::TEXT
        );
    END IF;
    RETURN v_notification;
END;
$$;

CREATE OR REPLACE FUNCTION notification_mark_all_read()
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_user_id UUID := app_require_user_id();
    v_membership organization_memberships;
    v_count INT := 0;
BEGIN
    SELECT membership.*
      INTO v_membership
      FROM organization_memberships membership
     WHERE membership.user_account_id = v_user_id
       AND membership.state = 'active'
     LIMIT 1
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'active_membership_required' USING ERRCODE = '42501';
    END IF;

    UPDATE notifications
       SET read_at = NOW()
     WHERE organization_id = v_membership.organization_id
       AND recipient_membership_id = v_membership.id
       AND read_at IS NULL;
    GET DIAGNOSTICS v_count = ROW_COUNT;

    IF v_count > 0 THEN
        PERFORM app_emit_member_event(
            v_membership.organization_id,
            v_membership.id,
            'notifications_read_all',
            'membership',
            v_membership.id,
            NULL,
            jsonb_build_object('updated_count', v_count),
            'notifications_read_all:' || gen_random_uuid()::TEXT
        );
    END IF;
    RETURN v_count;
END;
$$;

-- ---------------------------------------------------------------------------
-- Realtime replay, wake-up, and session revalidation functions
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_realtime_head(p_membership_id UUID)
RETURNS BIGINT
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT COALESCE(counter.last_sequence, 0)
    FROM organization_memberships membership
    LEFT JOIN member_event_counters counter
      ON counter.membership_id = membership.id
    WHERE membership.id = p_membership_id
      AND membership.user_account_id = app_current_user_id()
      AND membership.state = 'active'
$$;

CREATE OR REPLACE FUNCTION realtime_pending_wakeups(p_limit INT DEFAULT 200)
RETURNS TABLE (recipient_membership_id UUID, max_sequence BIGINT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT pending.recipient_membership_id, MAX(pending.sequence) AS max_sequence
    FROM (
        SELECT event.recipient_membership_id, event.sequence
        FROM member_realtime_events event
        WHERE event.notified_at IS NULL
        ORDER BY event.created_at, event.sequence
        LIMIT LEAST(GREATEST(COALESCE(p_limit, 200), 1), 1000) * 8
    ) pending
    GROUP BY pending.recipient_membership_id
    ORDER BY MIN(pending.sequence)
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 200), 1), 500)
$$;

CREATE OR REPLACE FUNCTION realtime_mark_notified(
    p_recipient_membership_id UUID,
    p_through_sequence BIGINT
)
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_count INT;
BEGIN
    UPDATE member_realtime_events
       SET notified_at = NOW()
     WHERE recipient_membership_id = p_recipient_membership_id
       AND sequence <= p_through_sequence
       AND notified_at IS NULL;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION realtime_telemetry()
RETURNS TABLE (pending_wakeups BIGINT, oldest_pending_seconds BIGINT)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT
        COUNT(*)::BIGINT AS pending_wakeups,
        COALESCE(
            GREATEST(0, EXTRACT(EPOCH FROM (NOW() - MIN(event.created_at))))::BIGINT,
            0
        ) AS oldest_pending_seconds
    FROM member_realtime_events event
    WHERE event.notified_at IS NULL
$$;

CREATE OR REPLACE FUNCTION realtime_staff_authorization_key(p_membership_id UUID)
RETURNS TEXT
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT membership.organization_id::TEXT || ':' || membership.role || ':' ||
        COALESCE((
            SELECT string_agg(
                team.id::TEXT || '@' || team.client_business_id::TEXT,
                ',' ORDER BY team.id
            )
            FROM team_memberships team_membership
            JOIN teams team
              ON team.organization_id = team_membership.organization_id
             AND team.id = team_membership.team_id
             AND team.lifecycle_state = 'active'
            WHERE team_membership.organization_id = membership.organization_id
              AND team_membership.membership_id = membership.id
              AND team_membership.state = 'active'
        ), '') || ':' ||
        COALESCE((
            SELECT string_agg(assignment.client_business_id::TEXT, ',' ORDER BY assignment.client_business_id)
            FROM supervisor_client_business_assignments assignment
            JOIN client_businesses business
              ON business.organization_id = assignment.organization_id
             AND business.id = assignment.client_business_id
             AND business.lifecycle_state = 'active'
            WHERE assignment.organization_id = membership.organization_id
              AND assignment.membership_id = membership.id
              AND assignment.removed_at IS NULL
        ), '') || ':' ||
        COALESCE((
            SELECT string_agg(business.id::TEXT, ',' ORDER BY business.id)
            FROM client_businesses business
            WHERE membership.role IN ('owner', 'administrator')
              AND business.organization_id = membership.organization_id
              AND business.lifecycle_state = 'active'
        ), '')
    FROM organization_memberships membership
    WHERE membership.id = p_membership_id
      AND membership.state = 'active'
$$;

CREATE OR REPLACE FUNCTION realtime_revalidate_staff_session(
    p_token_hash TEXT,
    p_idle_seconds INTEGER
)
RETURNS TABLE (
    session_id UUID,
    user_account_id UUID,
    membership_id UUID,
    organization_id UUID,
    role TEXT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT session.id, session.user_account_id,
           membership.id, membership.organization_id, membership.role
    FROM sessions session
    JOIN organization_memberships membership
      ON membership.user_account_id = session.user_account_id
     AND membership.state = 'active'
    JOIN user_accounts account
      ON account.id = session.user_account_id
     AND account.email_verified_at IS NOT NULL
    WHERE session.token_hash = p_token_hash
      AND session.revoked_at IS NULL
      AND session.expires_at > NOW()
      AND session.last_activity_at > NOW() - make_interval(secs => p_idle_seconds)
      AND NOT EXISTS (
          SELECT 1
          FROM organization_memberships suspended
          WHERE suspended.user_account_id = session.user_account_id
            AND suspended.state = 'suspended'
      )
    LIMIT 1
$$;

-- ---------------------------------------------------------------------------
-- Website Chat Visitor realtime tickets and scope lookup
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION website_chat_issue_realtime_ticket(
    p_public_id UUID,
    p_host_origin TEXT,
    p_token_hash TEXT,
    p_ticket_hash TEXT
)
RETURNS TABLE (ticket_id UUID, expires_at TIMESTAMPTZ)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_scope RECORD;
    v_ticket visitor_realtime_tickets;
    v_recent_count INT;
BEGIN
    IF p_ticket_hash IS NULL OR p_ticket_hash !~ '^[A-Za-z0-9_-]{43}$' THEN
        RAISE EXCEPTION 'invalid_realtime_ticket' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_scope
      FROM app_website_chat_validate_visitor(p_public_id, p_host_origin, p_token_hash);
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    -- Bounded per-Visitor issuance stored in PostgreSQL so ticket issuance does
    -- not depend on Redis availability.
    SELECT COUNT(*) INTO v_recent_count
      FROM visitor_realtime_tickets ticket
     WHERE ticket.visitor_id = (v_scope.visitor_row).id
       AND ticket.created_at > NOW() - INTERVAL '1 minute';
    IF v_recent_count >= 30 THEN
        RAISE EXCEPTION 'realtime_ticket_rate_limited' USING ERRCODE = '54000';
    END IF;

    INSERT INTO visitor_realtime_tickets (
        organization_id,
        client_business_id,
        channel_connection_id,
        visitor_id,
        host_origin,
        ticket_hash,
        expires_at
    )
    VALUES (
        v_scope.organization_id,
        v_scope.client_business_id,
        v_scope.channel_connection_id,
        (v_scope.visitor_row).id,
        p_host_origin,
        p_ticket_hash,
        NOW() + INTERVAL '60 seconds'
    )
    RETURNING * INTO v_ticket;

    RETURN QUERY SELECT v_ticket.id, v_ticket.expires_at;
END;
$$;

CREATE OR REPLACE FUNCTION website_chat_consume_realtime_ticket(p_ticket_hash TEXT)
RETURNS TABLE (
    channel_connection_id UUID,
    organization_id UUID,
    client_business_id UUID,
    visitor_id UUID,
    host_origin TEXT,
    public_id UUID
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_ticket visitor_realtime_tickets;
    v_scope RECORD;
BEGIN
    IF p_ticket_hash IS NULL OR p_ticket_hash !~ '^[A-Za-z0-9_-]{43}$' THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    UPDATE visitor_realtime_tickets ticket
       SET consumed_at = NOW()
     WHERE ticket.ticket_hash = p_ticket_hash
       AND ticket.consumed_at IS NULL
       AND ticket.expires_at > NOW()
    RETURNING ticket.* INTO v_ticket;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    SELECT channel.public_id,
           channel.id AS channel_connection_id,
           channel.organization_id,
           channel.client_business_id,
           channel.lifecycle_state,
           business.lifecycle_state AS client_business_state,
           team.lifecycle_state AS default_team_state
      INTO v_scope
      FROM channel_connections channel
      JOIN client_businesses business
        ON business.organization_id = channel.organization_id
       AND business.id = channel.client_business_id
      JOIN teams team
        ON team.organization_id = channel.organization_id
       AND team.client_business_id = channel.client_business_id
       AND team.id = channel.default_team_id
     WHERE channel.id = v_ticket.channel_connection_id;
    IF NOT FOUND
       OR v_scope.channel_connection_id <> v_ticket.channel_connection_id
       OR v_scope.organization_id <> v_ticket.organization_id
       OR v_scope.client_business_id <> v_ticket.client_business_id
       OR v_scope.lifecycle_state NOT IN ('active', 'pending_verification')
       OR v_scope.default_team_state <> 'active'
       OR v_scope.client_business_state <> 'active'
       OR NOT EXISTS (
           SELECT 1
           FROM visitors visitor
           WHERE visitor.id = v_ticket.visitor_id
             AND visitor.organization_id = v_ticket.organization_id
             AND visitor.client_business_id = v_ticket.client_business_id
             AND visitor.channel_connection_id = v_ticket.channel_connection_id
             AND visitor.host_origin = v_ticket.host_origin
             AND visitor.revoked_at IS NULL
             AND visitor.expires_at > NOW()
             AND (
                 (v_scope.lifecycle_state = 'pending_verification' AND visitor.is_test)
                 OR (v_scope.lifecycle_state = 'active' AND NOT visitor.is_test)
             )
       ) THEN
        RAISE EXCEPTION 'visitor_session_invalid' USING ERRCODE = '28000';
    END IF;

    RETURN QUERY SELECT
        v_ticket.channel_connection_id,
        v_ticket.organization_id,
        v_ticket.client_business_id,
        v_ticket.visitor_id,
        v_ticket.host_origin,
        v_scope.public_id;
END;
$$;

CREATE OR REPLACE FUNCTION website_chat_visitor_realtime_state(
    p_visitor_id UUID,
    p_channel_connection_id UUID
)
RETURNS TABLE (
    conversation_id UUID,
    conversation_status TEXT,
    latest_message_id UUID,
    latest_message_created_at TIMESTAMPTZ
)
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_channel channel_connections;
    v_visitor visitors;
    v_conversation conversations;
    v_message messages;
BEGIN
    SELECT * INTO v_channel
      FROM channel_connections channel
     WHERE channel.id = p_channel_connection_id;
    IF NOT FOUND OR v_channel.lifecycle_state NOT IN ('active', 'pending_verification') THEN
        RETURN;
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM client_businesses business
        WHERE business.organization_id = v_channel.organization_id
          AND business.id = v_channel.client_business_id
          AND business.lifecycle_state = 'active'
    ) OR NOT EXISTS (
        SELECT 1
        FROM teams team
        WHERE team.organization_id = v_channel.organization_id
          AND team.client_business_id = v_channel.client_business_id
          AND team.id = v_channel.default_team_id
          AND team.lifecycle_state = 'active'
    ) THEN
        RETURN;
    END IF;

    SELECT * INTO v_visitor
      FROM visitors visitor
     WHERE visitor.id = p_visitor_id
       AND visitor.organization_id = v_channel.organization_id
       AND visitor.client_business_id = v_channel.client_business_id
       AND visitor.channel_connection_id = v_channel.id
       AND visitor.revoked_at IS NULL
       AND visitor.expires_at > NOW()
       AND (
           (v_channel.lifecycle_state = 'pending_verification' AND visitor.is_test)
           OR (v_channel.lifecycle_state = 'active' AND NOT visitor.is_test)
       );
    IF NOT FOUND THEN
        RETURN;
    END IF;

    SELECT * INTO v_conversation
      FROM conversations conversation
     WHERE conversation.organization_id = v_channel.organization_id
       AND conversation.client_business_id = v_channel.client_business_id
       AND conversation.channel_connection_id = v_channel.id
       AND conversation.visitor_id = v_visitor.id
       AND conversation.status <> 'resolved'
     ORDER BY conversation.created_at DESC, conversation.id DESC
     LIMIT 1;
    IF NOT FOUND THEN
        -- The Visitor/session/channel scope is valid, but there is no active
        -- (non-resolved) Conversation yet; return one empty scope row so the
        -- caller can distinguish this from an invalid/revoked Visitor session.
        RETURN QUERY SELECT
            NULL::UUID,
            NULL::TEXT,
            NULL::UUID,
            NULL::TIMESTAMPTZ;
        RETURN;
    END IF;

    SELECT * INTO v_message
      FROM messages message
     WHERE message.organization_id = v_conversation.organization_id
       AND message.client_business_id = v_conversation.client_business_id
       AND message.conversation_id = v_conversation.id
     ORDER BY message.created_at DESC, message.id DESC
     LIMIT 1;

    RETURN QUERY SELECT
        v_conversation.id,
        v_conversation.status,
        v_message.id,
        v_message.created_at;
END;
$$;

-- ---------------------------------------------------------------------------
-- Bounded retention (database time; deletes only expired realtime data)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION retention_purge_notifications(p_batch_limit INT DEFAULT 1000)
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_limit INT := LEAST(GREATEST(COALESCE(p_batch_limit, 1000), 1), 5000);
    v_count INT;
BEGIN
    WITH expired AS (
        SELECT notification.id
        FROM notifications notification
        WHERE notification.created_at < NOW() - INTERVAL '90 days'
        ORDER BY notification.created_at, notification.id
        LIMIT v_limit
        FOR UPDATE SKIP LOCKED
    )
    DELETE FROM notifications notification
     USING expired
     WHERE notification.id = expired.id;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION retention_purge_member_realtime_events(p_batch_limit INT DEFAULT 1000)
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_limit INT := LEAST(GREATEST(COALESCE(p_batch_limit, 1000), 1), 5000);
    v_count INT;
BEGIN
    WITH expired AS (
        SELECT event.event_id
        FROM member_realtime_events event
        WHERE event.created_at < NOW() - INTERVAL '7 days'
        ORDER BY event.created_at, event.event_id
        LIMIT v_limit
        FOR UPDATE SKIP LOCKED
    )
    DELETE FROM member_realtime_events event
     USING expired
     WHERE event.event_id = expired.event_id;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END;
$$;

CREATE OR REPLACE FUNCTION retention_purge_expired_visitor_tickets(p_batch_limit INT DEFAULT 1000)
RETURNS INT
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_limit INT := LEAST(GREATEST(COALESCE(p_batch_limit, 1000), 1), 5000);
    v_count INT;
BEGIN
    WITH expired AS (
        SELECT ticket.id
        FROM visitor_realtime_tickets ticket
        WHERE ticket.expires_at <= NOW()
        ORDER BY ticket.expires_at, ticket.id
        LIMIT v_limit
        FOR UPDATE SKIP LOCKED
    )
    DELETE FROM visitor_realtime_tickets ticket
     USING expired
     WHERE ticket.id = expired.id;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END;
$$;

-- ---------------------------------------------------------------------------
-- Narrow runtime privileges
-- ---------------------------------------------------------------------------

GRANT SELECT ON notifications TO omicx_app;
GRANT SELECT ON member_realtime_events TO omicx_app;

GRANT EXECUTE ON FUNCTION app_can_read_notification(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_can_read_member_event(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION notification_mark_read(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION notification_mark_all_read() TO omicx_app;
GRANT EXECUTE ON FUNCTION app_realtime_head(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION realtime_pending_wakeups(INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION realtime_mark_notified(UUID, BIGINT) TO omicx_app;
GRANT EXECUTE ON FUNCTION realtime_telemetry() TO omicx_app;
GRANT EXECUTE ON FUNCTION realtime_staff_authorization_key(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION realtime_revalidate_staff_session(TEXT, INTEGER) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_issue_realtime_ticket(UUID, TEXT, TEXT, TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_consume_realtime_ticket(TEXT) TO omicx_app;
GRANT EXECUTE ON FUNCTION website_chat_visitor_realtime_state(UUID, UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION retention_purge_notifications(INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION retention_purge_member_realtime_events(INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION retention_purge_expired_visitor_tickets(INT) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_conversation_website_visitor(UUID) TO omicx_app;
GRANT EXECUTE ON FUNCTION app_conversation_visitor_latest_message_id(UUID) TO omicx_app;

REVOKE ALL ON TABLE notifications, member_event_counters, member_realtime_events,
    visitor_realtime_tickets FROM PUBLIC;
REVOKE ALL ON TABLE member_event_counters, visitor_realtime_tickets FROM omicx_app;

REVOKE ALL ON FUNCTION app_can_read_notification(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_can_read_member_event(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_team_event_recipients(UUID, UUID, UUID, BOOLEAN) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_conversation_event_audience(UUID) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_emit_member_event(UUID, UUID, TEXT, TEXT, UUID, BIGINT, JSONB, TEXT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_create_notification_and_event(UUID, UUID, TEXT, TEXT, UUID, JSONB, TEXT, TEXT, BIGINT) FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_conversation_after_insert() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_conversation_after_update() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_message_after_insert() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_message_after_update() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_channel_after_update() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_conversation_website_visitor(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_conversation_visitor_latest_message_id(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION notification_mark_read(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION notification_mark_all_read() FROM PUBLIC;
REVOKE ALL ON FUNCTION app_realtime_head(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION realtime_pending_wakeups(INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION realtime_mark_notified(UUID, BIGINT) FROM PUBLIC;
REVOKE ALL ON FUNCTION realtime_telemetry() FROM PUBLIC;
REVOKE ALL ON FUNCTION realtime_staff_authorization_key(UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION realtime_revalidate_staff_session(TEXT, INTEGER) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_issue_realtime_ticket(UUID, TEXT, TEXT, TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_consume_realtime_ticket(TEXT) FROM PUBLIC;
REVOKE ALL ON FUNCTION website_chat_visitor_realtime_state(UUID, UUID) FROM PUBLIC;
REVOKE ALL ON FUNCTION retention_purge_notifications(INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION retention_purge_member_realtime_events(INT) FROM PUBLIC;
REVOKE ALL ON FUNCTION retention_purge_expired_visitor_tickets(INT) FROM PUBLIC;
