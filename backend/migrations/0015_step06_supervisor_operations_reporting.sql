-- Step 06: Supervisor operations and operational reporting.
--
-- Forward-only migration. Adds assignment-return tracking, reporting indexes,
-- and narrowly scoped security-definer functions. Every reporting function
-- derives the authenticated actor from app_current_user_id(), restricts rows
-- to active Owner/Administrator memberships or Supervisor-assigned Client
-- Businesses, and keeps Support Agents outside the reporting surface.

-- ---------------------------------------------------------------------------
-- Assignment-return tracking and reporting indexes
-- ---------------------------------------------------------------------------

ALTER TABLE conversations
    ADD COLUMN unassigned_since TIMESTAMPTZ;

-- Existing open/pending unassigned Conversations have no historical return
-- timestamp; their creation timestamp is the only safe lower-bound clock.
UPDATE conversations
   SET unassigned_since = created_at
 WHERE status <> 'resolved'
   AND assigned_membership_id IS NULL;

ALTER TABLE conversations
    ADD CONSTRAINT conversations_unassigned_since_consistent CHECK (
        (unassigned_since IS NOT NULL) = (
            status <> 'resolved' AND assigned_membership_id IS NULL
        )
    );

CREATE OR REPLACE FUNCTION app_track_conversation_unassigned_since()
RETURNS TRIGGER
LANGUAGE PLPGSQL
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'resolved' AND NEW.assigned_membership_id IS NULL THEN
            NEW.unassigned_since := COALESCE(NEW.unassigned_since, NEW.created_at, NOW());
        ELSE
            NEW.unassigned_since := NULL;
        END IF;
        RETURN NEW;
    END IF;

    IF NEW.status = 'resolved' OR NEW.assigned_membership_id IS NOT NULL THEN
        NEW.unassigned_since := NULL;
    ELSIF OLD.assigned_membership_id IS NOT NULL
       OR OLD.status = 'resolved'
       OR (OLD.status = 'pending' AND NEW.status = 'open')
       OR OLD.team_id IS DISTINCT FROM NEW.team_id
       OR OLD.unassigned_since IS NULL THEN
        -- A newly unassigned Conversation, a Conversation returned to the
        -- queue, a Pending Conversation reopened by a qualifying inbound, or a
        -- Conversation moved to another Team starts a fresh queue clock.
        -- Other in-place updates preserve an explicitly supplied clock value.
        NEW.unassigned_since := NOW();
    ELSE
        NEW.unassigned_since := NEW.unassigned_since;
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER conversations_step06_track_unassigned_since
    BEFORE INSERT OR UPDATE ON conversations
    FOR EACH ROW
    EXECUTE FUNCTION app_track_conversation_unassigned_since();

CREATE INDEX conversations_reporting_live_idx
    ON conversations (
        organization_id,
        client_business_id,
        team_id,
        assigned_membership_id,
        unassigned_since
    )
    WHERE is_activation_test = FALSE AND status = 'open';

CREATE INDEX conversations_reporting_workload_idx
    ON conversations (
        organization_id,
        client_business_id,
        assigned_membership_id,
        status
    )
    WHERE is_activation_test = FALSE
      AND assigned_membership_id IS NOT NULL
      AND status IN ('open', 'pending');

CREATE INDEX messages_reporting_inbound_idx
    ON messages (
        organization_id,
        client_business_id,
        conversation_id,
        created_at DESC,
        id DESC
    )
    WHERE direction = 'inbound' AND author_type IN ('customer', 'visitor');

CREATE INDEX messages_reporting_outbound_idx
    ON messages (
        organization_id,
        client_business_id,
        conversation_id,
        created_at,
        id
    )
    WHERE direction = 'outbound' AND author_type = 'agent';

-- ---------------------------------------------------------------------------
-- Server-side scope and shared open-conversation metric evaluation
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app_operations_authorized_businesses()
RETURNS TABLE (
    organization_id UUID,
    membership_id UUID,
    membership_role TEXT,
    client_business_id UUID,
    client_business_name TEXT,
    client_business_timezone TEXT,
    lifecycle_state TEXT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT membership.organization_id,
           membership.id,
           membership.role,
           business.id,
           business.name,
           business.timezone,
           business.lifecycle_state
    FROM organization_memberships membership
    JOIN client_businesses business
      ON business.organization_id = membership.organization_id
    WHERE membership.user_account_id = app_current_user_id()
      AND membership.state = 'active'
      AND membership.role IN ('owner', 'administrator', 'supervisor')
      AND (
          membership.role IN ('owner', 'administrator')
          OR EXISTS (
              SELECT 1
              FROM supervisor_client_business_assignments assignment
              WHERE assignment.organization_id = membership.organization_id
                AND assignment.membership_id = membership.id
                AND assignment.client_business_id = business.id
                AND assignment.removed_at IS NULL
          )
      )
$$;

-- Evaluates every Open, non-Test Conversation in active Client Businesses and
-- Teams authorized for the current actor. Delayed thresholds are strict:
-- unassigned > 15 minutes or latest qualifying inbound unanswered > 60 minutes.
-- Only customer/visitor inbound Messages are qualifying; only Agent outbound
-- Messages with channel-appropriate success are replies. Timestamps are
-- durable message timestamps from this database.
CREATE OR REPLACE FUNCTION app_operations_open_conversation_metrics(
    p_as_of TIMESTAMPTZ
)
RETURNS TABLE (
    organization_id UUID,
    client_business_id UUID,
    client_business_name TEXT,
    client_business_timezone TEXT,
    team_id UUID,
    team_name TEXT,
    conversation_id UUID,
    channel_type TEXT,
    assigned_membership_id UUID,
    assigned_to_email TEXT,
    created_at TIMESTAMPTZ,
    unassigned_since TIMESTAMPTZ,
    latest_qualifying_inbound_at TIMESTAMPTZ,
    is_unassigned BOOLEAN,
    delayed_unassigned BOOLEAN,
    delayed_unanswered BOOLEAN,
    is_delayed BOOLEAN
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH authorized AS (
        SELECT business.*
        FROM app_operations_authorized_businesses() business
        WHERE business.lifecycle_state = 'active'
    ),
    open_conversations AS (
        SELECT conversation.id AS conversation_id,
               conversation.organization_id,
               conversation.client_business_id,
               business.client_business_name,
               business.client_business_timezone,
               conversation.team_id,
               team.name AS team_name,
               channel.channel_type,
               conversation.assigned_membership_id,
               account.email AS assigned_to_email,
               conversation.created_at,
               conversation.unassigned_since
        FROM conversations conversation
        JOIN authorized business
          ON business.organization_id = conversation.organization_id
         AND business.client_business_id = conversation.client_business_id
        JOIN teams team
          ON team.organization_id = conversation.organization_id
         AND team.client_business_id = conversation.client_business_id
         AND team.id = conversation.team_id
         AND team.lifecycle_state = 'active'
        JOIN channel_connections channel
          ON channel.organization_id = conversation.organization_id
         AND channel.client_business_id = conversation.client_business_id
         AND channel.id = conversation.channel_connection_id
        LEFT JOIN organization_memberships assigned_membership
          ON assigned_membership.organization_id = conversation.organization_id
         AND assigned_membership.id = conversation.assigned_membership_id
        LEFT JOIN user_accounts account
          ON account.id = assigned_membership.user_account_id
        WHERE conversation.is_activation_test = FALSE
          AND conversation.status = 'open'
    ),
    latest_inbound AS (
        SELECT DISTINCT ON (message.conversation_id)
               message.conversation_id,
               message.created_at AS inbound_created_at,
               message.id AS inbound_message_id
        FROM open_conversations conversation
        JOIN messages message
          ON message.organization_id = conversation.organization_id
         AND message.client_business_id = conversation.client_business_id
         AND message.conversation_id = conversation.conversation_id
        WHERE message.direction = 'inbound'
          AND message.author_type IN ('customer', 'visitor')
        ORDER BY message.conversation_id, message.created_at DESC, message.id DESC
    ),
    answered_latest AS (
        SELECT DISTINCT inbound.conversation_id
        FROM latest_inbound inbound
        JOIN open_conversations conversation
          ON conversation.conversation_id = inbound.conversation_id
        WHERE EXISTS (
            SELECT 1
            FROM messages reply
            WHERE reply.organization_id = conversation.organization_id
              AND reply.client_business_id = conversation.client_business_id
              AND reply.conversation_id = conversation.conversation_id
              AND reply.direction = 'outbound'
              AND reply.author_type = 'agent'
              AND (reply.created_at, reply.id) >
                  (inbound.inbound_created_at, inbound.inbound_message_id)
              AND (
                  (
                      conversation.channel_type = 'whatsapp'
                      AND reply.delivery_status IN ('sent', 'delivered', 'read')
                  )
                  OR (
                      conversation.channel_type = 'website_chat'
                      AND reply.delivery_status = 'delivered'
                  )
              )
        )
    ),
    evaluated AS (
        SELECT conversation.organization_id,
               conversation.client_business_id,
               conversation.client_business_name,
               conversation.client_business_timezone,
               conversation.team_id,
               conversation.team_name,
               conversation.conversation_id,
               conversation.channel_type,
               conversation.assigned_membership_id,
               conversation.assigned_to_email,
               conversation.created_at,
               conversation.unassigned_since,
               inbound.inbound_created_at,
               (
                   conversation.assigned_membership_id IS NULL
                   AND COALESCE(p_as_of, NOW())
                       - COALESCE(conversation.unassigned_since, conversation.created_at)
                       > INTERVAL '15 minutes'
               ) AS unassigned_delayed,
               (
                   inbound.inbound_created_at IS NOT NULL
                   AND answered.conversation_id IS NULL
                   AND COALESCE(p_as_of, NOW()) - inbound.inbound_created_at
                       > INTERVAL '60 minutes'
               ) AS unanswered_delayed
        FROM open_conversations conversation
        LEFT JOIN latest_inbound inbound
          ON inbound.conversation_id = conversation.conversation_id
        LEFT JOIN answered_latest answered
          ON answered.conversation_id = conversation.conversation_id
    )
    SELECT evaluated.organization_id,
           evaluated.client_business_id,
           evaluated.client_business_name,
           evaluated.client_business_timezone,
           evaluated.team_id,
           evaluated.team_name,
           evaluated.conversation_id,
           evaluated.channel_type,
           evaluated.assigned_membership_id,
           evaluated.assigned_to_email,
           evaluated.created_at,
           evaluated.unassigned_since,
           evaluated.inbound_created_at AS latest_qualifying_inbound_at,
           (evaluated.assigned_membership_id IS NULL) AS is_unassigned,
           evaluated.unassigned_delayed AS delayed_unassigned,
           evaluated.unanswered_delayed AS delayed_unanswered,
           (evaluated.unassigned_delayed OR evaluated.unanswered_delayed) AS is_delayed
    FROM evaluated
$$;

-- ---------------------------------------------------------------------------
-- Live supervisor view
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION operations_live_queues(
    p_as_of TIMESTAMPTZ DEFAULT NOW()
)
RETURNS TABLE (
    client_business_id UUID,
    client_business_name TEXT,
    client_business_timezone TEXT,
    team_id UUID,
    team_name TEXT,
    open_count BIGINT,
    pending_count BIGINT,
    unassigned_open_count BIGINT,
    delayed_open_count BIGINT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH authorized AS (
        SELECT business.*
        FROM app_operations_authorized_businesses() business
        WHERE business.lifecycle_state = 'active'
    ),
    open_rollup AS (
        SELECT metrics.team_id,
               COUNT(*)::BIGINT AS open_count,
               COUNT(*) FILTER (WHERE metrics.is_unassigned)::BIGINT AS unassigned_open_count,
               COUNT(*) FILTER (WHERE metrics.is_delayed)::BIGINT AS delayed_open_count
        FROM app_operations_open_conversation_metrics(p_as_of) metrics
        GROUP BY metrics.team_id
    ),
    pending_rollup AS (
        SELECT conversation.team_id,
               COUNT(*)::BIGINT AS pending_count
        FROM conversations conversation
        JOIN authorized business
          ON business.organization_id = conversation.organization_id
         AND business.client_business_id = conversation.client_business_id
        JOIN teams team
          ON team.organization_id = conversation.organization_id
         AND team.client_business_id = conversation.client_business_id
         AND team.id = conversation.team_id
         AND team.lifecycle_state = 'active'
        WHERE conversation.is_activation_test = FALSE
          AND conversation.status = 'pending'
        GROUP BY conversation.team_id
    )
    SELECT business.client_business_id,
           business.client_business_name,
           business.client_business_timezone,
           team.id AS team_id,
           team.name AS team_name,
           COALESCE(open_counts.open_count, 0)::BIGINT,
           COALESCE(pending_counts.pending_count, 0)::BIGINT,
           COALESCE(open_counts.unassigned_open_count, 0)::BIGINT,
           COALESCE(open_counts.delayed_open_count, 0)::BIGINT
    FROM authorized business
    JOIN teams team
      ON team.organization_id = business.organization_id
     AND team.client_business_id = business.client_business_id
     AND team.lifecycle_state = 'active'
    LEFT JOIN open_rollup open_counts
      ON open_counts.team_id = team.id
    LEFT JOIN pending_rollup pending_counts
      ON pending_counts.team_id = team.id
    ORDER BY business.client_business_name, team.name, team.id
$$;

CREATE OR REPLACE FUNCTION operations_live_conversations(
    p_limit INT DEFAULT 500,
    p_as_of TIMESTAMPTZ DEFAULT NOW()
)
RETURNS TABLE (
    client_business_id UUID,
    client_business_name TEXT,
    client_business_timezone TEXT,
    team_id UUID,
    team_name TEXT,
    conversation_id UUID,
    channel_type TEXT,
    assigned_membership_id UUID,
    assigned_to_email TEXT,
    created_at TIMESTAMPTZ,
    unassigned_since TIMESTAMPTZ,
    latest_qualifying_inbound_at TIMESTAMPTZ,
    is_unassigned BOOLEAN,
    is_delayed BOOLEAN,
    delayed_unassigned BOOLEAN,
    delayed_unanswered BOOLEAN,
    total_matching BIGINT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH matching AS (
        SELECT metrics.*
        FROM app_operations_open_conversation_metrics(p_as_of) metrics
        WHERE metrics.is_unassigned OR metrics.is_delayed
    )
    SELECT matching.client_business_id,
           matching.client_business_name,
           matching.client_business_timezone,
           matching.team_id,
           matching.team_name,
           matching.conversation_id,
           matching.channel_type,
           matching.assigned_membership_id,
           matching.assigned_to_email,
           matching.created_at,
           matching.unassigned_since,
           matching.latest_qualifying_inbound_at,
           matching.is_unassigned,
           matching.is_delayed,
           matching.delayed_unassigned,
           matching.delayed_unanswered,
           COUNT(*) OVER () AS total_matching
    FROM matching
    ORDER BY matching.is_delayed DESC,
             matching.delayed_unanswered DESC,
             matching.created_at,
             matching.conversation_id
    LIMIT LEAST(GREATEST(COALESCE(p_limit, 500), 1), 500)
$$;

CREATE OR REPLACE FUNCTION operations_live_workload()
RETURNS TABLE (
    client_business_id UUID,
    client_business_name TEXT,
    membership_id UUID,
    email TEXT,
    role TEXT,
    open_count BIGINT,
    pending_count BIGINT,
    total_count BIGINT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH authorized AS (
        SELECT business.*
        FROM app_operations_authorized_businesses() business
        WHERE business.lifecycle_state = 'active'
    ),
    scoped_assigned AS (
        SELECT conversation.client_business_id,
               conversation.assigned_membership_id AS membership_id,
               COUNT(*) FILTER (WHERE conversation.status = 'open')::BIGINT AS open_count,
               COUNT(*) FILTER (WHERE conversation.status = 'pending')::BIGINT AS pending_count
        FROM conversations conversation
        JOIN authorized business
          ON business.organization_id = conversation.organization_id
         AND business.client_business_id = conversation.client_business_id
        WHERE conversation.is_activation_test = FALSE
          AND conversation.status IN ('open', 'pending')
          AND conversation.assigned_membership_id IS NOT NULL
        GROUP BY conversation.client_business_id, conversation.assigned_membership_id
    ),
    eligible_agents AS (
        SELECT DISTINCT business.client_business_id, team_membership.membership_id
        FROM authorized business
        JOIN teams team
          ON team.organization_id = business.organization_id
         AND team.client_business_id = business.client_business_id
         AND team.lifecycle_state = 'active'
        JOIN team_memberships team_membership
          ON team_membership.organization_id = team.organization_id
         AND team_membership.team_id = team.id
         AND team_membership.state = 'active'
        JOIN organization_memberships membership
          ON membership.organization_id = team_membership.organization_id
         AND membership.id = team_membership.membership_id
         AND membership.state = 'active'
         AND membership.role IN ('owner', 'administrator', 'support_agent')
    ),
    agent_keys AS (
        SELECT eligible.client_business_id, eligible.membership_id
        FROM eligible_agents eligible
        UNION
        SELECT assigned.client_business_id, assigned.membership_id
        FROM scoped_assigned assigned
    )
    SELECT business.client_business_id,
           business.client_business_name,
           keys.membership_id,
           account.email,
           membership.role,
           COALESCE(workload.open_count, 0)::BIGINT,
           COALESCE(workload.pending_count, 0)::BIGINT,
           (COALESCE(workload.open_count, 0) + COALESCE(workload.pending_count, 0))::BIGINT
    FROM agent_keys keys
    JOIN authorized business
      ON business.client_business_id = keys.client_business_id
    JOIN organization_memberships membership
      ON membership.organization_id = business.organization_id
     AND membership.id = keys.membership_id
    JOIN user_accounts account
      ON account.id = membership.user_account_id
    LEFT JOIN scoped_assigned workload
      ON workload.client_business_id = keys.client_business_id
     AND workload.membership_id = keys.membership_id
    ORDER BY business.client_business_name, account.email, keys.membership_id
$$;

-- ---------------------------------------------------------------------------
-- Standard operational summary
-- ---------------------------------------------------------------------------

-- First Response Time cohort attribution: Conversations whose first
-- qualifying inbound Message falls inside the selected [from, to] period in
-- the Client Business's IANA timezone. Delayed Conversation count is the
-- current open delayed count for the same authorized scope at p_as_of.
CREATE OR REPLACE FUNCTION operations_summary(
    p_from DATE,
    p_to DATE,
    p_as_of TIMESTAMPTZ DEFAULT NOW()
)
RETURNS TABLE (
    client_business_id UUID,
    client_business_name TEXT,
    client_business_timezone TEXT,
    lifecycle_state TEXT,
    period_start TIMESTAMPTZ,
    period_end TIMESTAMPTZ,
    conversation_count BIGINT,
    answered_conversation_count BIGINT,
    unanswered_conversation_count BIGINT,
    average_first_response_time_seconds DOUBLE PRECISION,
    delayed_conversation_count BIGINT
)
LANGUAGE SQL
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH authorized AS (
        SELECT business.organization_id,
               business.client_business_id,
               business.client_business_name,
               business.client_business_timezone,
               business.lifecycle_state,
               (p_from::TIMESTAMP AT TIME ZONE business.client_business_timezone) AS period_start,
               ((p_to + 1)::TIMESTAMP AT TIME ZONE business.client_business_timezone) AS period_end
        FROM app_operations_authorized_businesses() business
        WHERE p_from <= p_to
          AND (p_to - p_from) < 366
    ),
    first_inbound AS (
        SELECT conversation.id AS conversation_id,
               conversation.organization_id,
               conversation.client_business_id,
               MIN(message.created_at) AS first_inbound_at
        FROM conversations conversation
        JOIN authorized business
          ON business.organization_id = conversation.organization_id
         AND business.client_business_id = conversation.client_business_id
        JOIN messages message
          ON message.organization_id = conversation.organization_id
         AND message.client_business_id = conversation.client_business_id
         AND message.conversation_id = conversation.id
        WHERE conversation.is_activation_test = FALSE
          AND message.direction = 'inbound'
          AND message.author_type IN ('customer', 'visitor')
        GROUP BY conversation.id, conversation.organization_id, conversation.client_business_id
    ),
    cohort AS (
        SELECT first_inbound.conversation_id,
               first_inbound.organization_id,
               first_inbound.client_business_id,
               first_inbound.first_inbound_at
        FROM first_inbound
        JOIN authorized business
          ON business.organization_id = first_inbound.organization_id
         AND business.client_business_id = first_inbound.client_business_id
        WHERE first_inbound.first_inbound_at >= business.period_start
          AND first_inbound.first_inbound_at < business.period_end
    ),
    successful_replies AS (
        SELECT cohort.conversation_id,
               MIN(
                   CASE
                       WHEN channel.channel_type = 'whatsapp'
                            AND message.delivery_status IN ('sent', 'delivered', 'read')
                       THEN COALESCE(
                           LEAST(message.sent_at, message.delivered_at, message.read_at),
                           message.updated_at,
                           message.created_at
                       )
                       WHEN channel.channel_type = 'website_chat'
                            AND message.delivery_status = 'delivered'
                       THEN COALESCE(message.delivered_at, message.updated_at, message.created_at)
                       ELSE NULL
                   END
               ) AS first_success_at
        FROM cohort
        JOIN conversations conversation
          ON conversation.id = cohort.conversation_id
         AND conversation.organization_id = cohort.organization_id
         AND conversation.client_business_id = cohort.client_business_id
        JOIN channel_connections channel
          ON channel.organization_id = conversation.organization_id
         AND channel.client_business_id = conversation.client_business_id
         AND channel.id = conversation.channel_connection_id
        JOIN messages message
          ON message.organization_id = conversation.organization_id
         AND message.client_business_id = conversation.client_business_id
         AND message.conversation_id = conversation.id
        WHERE message.direction = 'outbound'
          AND message.author_type = 'agent'
          AND message.created_at >= cohort.first_inbound_at
        GROUP BY cohort.conversation_id
    ),
    cohort_metrics AS (
        SELECT cohort.client_business_id,
               COUNT(*)::BIGINT AS conversation_count,
               COUNT(replies.first_success_at)::BIGINT AS answered_conversation_count,
               AVG(
                   EXTRACT(EPOCH FROM (replies.first_success_at - cohort.first_inbound_at))
               ) FILTER (WHERE replies.first_success_at IS NOT NULL)::DOUBLE PRECISION
                   AS average_first_response_time_seconds
        FROM cohort
        LEFT JOIN successful_replies replies
          ON replies.conversation_id = cohort.conversation_id
        GROUP BY cohort.client_business_id
    ),
    delayed_metrics AS (
        SELECT metrics.client_business_id,
               COUNT(*)::BIGINT AS delayed_conversation_count
        FROM app_operations_open_conversation_metrics(p_as_of) metrics
        WHERE metrics.is_delayed
        GROUP BY metrics.client_business_id
    )
    SELECT business.client_business_id,
           business.client_business_name,
           business.client_business_timezone,
           business.lifecycle_state,
           business.period_start,
           business.period_end,
           COALESCE(cohort_counts.conversation_count, 0)::BIGINT,
           COALESCE(cohort_counts.answered_conversation_count, 0)::BIGINT,
           (
               COALESCE(cohort_counts.conversation_count, 0)
               - COALESCE(cohort_counts.answered_conversation_count, 0)
           )::BIGINT,
           cohort_counts.average_first_response_time_seconds,
           COALESCE(delayed.delayed_conversation_count, 0)::BIGINT
    FROM authorized business
    LEFT JOIN cohort_metrics cohort_counts
      ON cohort_counts.client_business_id = business.client_business_id
    LEFT JOIN delayed_metrics delayed
      ON delayed.client_business_id = business.client_business_id
    ORDER BY business.client_business_name, business.client_business_id
$$;

-- ---------------------------------------------------------------------------
-- Privileges
-- ---------------------------------------------------------------------------

REVOKE ALL ON FUNCTION app_track_conversation_unassigned_since() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_operations_authorized_businesses() FROM PUBLIC, omicx_app;
REVOKE ALL ON FUNCTION app_operations_open_conversation_metrics(TIMESTAMPTZ) FROM PUBLIC, omicx_app;

REVOKE ALL ON FUNCTION operations_live_queues(TIMESTAMPTZ) FROM PUBLIC;
REVOKE ALL ON FUNCTION operations_live_conversations(INT, TIMESTAMPTZ) FROM PUBLIC;
REVOKE ALL ON FUNCTION operations_live_workload() FROM PUBLIC;
REVOKE ALL ON FUNCTION operations_summary(DATE, DATE, TIMESTAMPTZ) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION operations_live_queues(TIMESTAMPTZ) TO omicx_app;
GRANT EXECUTE ON FUNCTION operations_live_conversations(INT, TIMESTAMPTZ) TO omicx_app;
GRANT EXECUTE ON FUNCTION operations_live_workload() TO omicx_app;
GRANT EXECUTE ON FUNCTION operations_summary(DATE, DATE, TIMESTAMPTZ) TO omicx_app;
