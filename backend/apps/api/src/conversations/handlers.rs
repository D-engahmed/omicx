use std::collections::HashMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{Permission, load_actor_context};
use crate::channels::map_channel_error;
use crate::conversations::{
    AssignConversationRequest, ConversationDetailResponse, ConversationResponse,
    EligibleHandlerResponse, MessageResponse, OutboundAttemptResponse, RoutingExceptionResponse,
    SendReplyRequest, SetConversationStatusRequest, TransferConversationRequest,
    TransferableTeamResponse,
};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::realtime::{
    publish_pending_wakeups_best_effort, publish_visitor_wake_best_effort,
    publish_visitor_wake_for_conversation_best_effort,
};

const CONVERSATION_SELECT_LIST_SQL: &str = "SELECT
    c.id,
    c.organization_id,
    c.client_business_id,
    c.channel_connection_id,
    ch.channel_type,
    ch.display_name AS channel_display_name,
    ch.lifecycle_state AS channel_lifecycle_state,
    c.team_id,
    t.name AS team_name,
    c.assigned_membership_id,
    conversation_assigned_email(c.id) AS assigned_to_email,
    COALESCE(p.participant_type, 'unknown') AS participant_type,
    p.participant_detail,
    c.status,
    c.is_activation_test,
    CASE WHEN c.last_inbound_at IS NULL THEN NULL
         ELSE to_char(c.last_inbound_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS last_inbound_at,
    CASE WHEN c.whatsapp_reply_window_expires_at IS NULL THEN NULL
         ELSE to_char(c.whatsapp_reply_window_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS whatsapp_reply_window_expires_at,
    (c.whatsapp_reply_window_expires_at IS NOT NULL AND c.whatsapp_reply_window_expires_at > NOW()) AS whatsapp_window_open,
    CASE WHEN c.resolved_at IS NULL THEN NULL
         ELSE to_char(c.resolved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS resolved_at,
    to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
    c.version,
    lm.body AS last_message_body,
    lm.direction AS last_message_direction,
    lm.created_at_text AS last_message_at
FROM conversations c
JOIN channel_connections ch
  ON ch.organization_id = c.organization_id
 AND ch.client_business_id = c.client_business_id
 AND ch.id = c.channel_connection_id
JOIN teams t
  ON t.organization_id = c.organization_id
 AND t.client_business_id = c.client_business_id
 AND t.id = c.team_id
LEFT JOIN LATERAL conversation_participant(c.id) p ON TRUE
LEFT JOIN LATERAL (
    SELECT message.body,
           message.direction,
           to_char(message.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at_text
    FROM messages message
    WHERE message.organization_id = c.organization_id
      AND message.client_business_id = c.client_business_id
      AND message.conversation_id = c.id
    ORDER BY message.created_at DESC, message.id DESC
    LIMIT 1
) lm ON TRUE
WHERE ($1::TEXT IS NULL OR c.status = $1)
  AND ($2::TEXT IS NULL OR ch.channel_type = $2)
  AND ($3::UUID IS NULL OR c.channel_connection_id = $3)
  AND ($4::UUID IS NULL OR c.team_id = $4)
  AND ($5::UUID IS NULL OR c.client_business_id = $5)
  AND (
      $6::TEXT IS NULL
      OR ($6 = 'assigned' AND c.assigned_membership_id IS NOT NULL)
      OR ($6 = 'unassigned' AND c.assigned_membership_id IS NULL)
      OR (
          $6 = 'mine'
          AND c.assigned_membership_id = (
              SELECT current_membership.membership_id
              FROM app_current_membership(c.organization_id) current_membership
          )
      )
  )
ORDER BY c.updated_at DESC, c.id DESC
LIMIT $7";

const CONVERSATION_SELECT_BY_ID_SQL: &str = "SELECT
    c.id,
    c.organization_id,
    c.client_business_id,
    c.channel_connection_id,
    ch.channel_type,
    ch.display_name AS channel_display_name,
    ch.lifecycle_state AS channel_lifecycle_state,
    c.team_id,
    t.name AS team_name,
    c.assigned_membership_id,
    conversation_assigned_email(c.id) AS assigned_to_email,
    COALESCE(p.participant_type, 'unknown') AS participant_type,
    p.participant_detail,
    c.status,
    c.is_activation_test,
    CASE WHEN c.last_inbound_at IS NULL THEN NULL
         ELSE to_char(c.last_inbound_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS last_inbound_at,
    CASE WHEN c.whatsapp_reply_window_expires_at IS NULL THEN NULL
         ELSE to_char(c.whatsapp_reply_window_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS whatsapp_reply_window_expires_at,
    (c.whatsapp_reply_window_expires_at IS NOT NULL AND c.whatsapp_reply_window_expires_at > NOW()) AS whatsapp_window_open,
    CASE WHEN c.resolved_at IS NULL THEN NULL
         ELSE to_char(c.resolved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS resolved_at,
    to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
    c.version,
    lm.body AS last_message_body,
    lm.direction AS last_message_direction,
    lm.created_at_text AS last_message_at
FROM conversations c
JOIN channel_connections ch
  ON ch.organization_id = c.organization_id
 AND ch.client_business_id = c.client_business_id
 AND ch.id = c.channel_connection_id
JOIN teams t
  ON t.organization_id = c.organization_id
 AND t.client_business_id = c.client_business_id
 AND t.id = c.team_id
LEFT JOIN LATERAL conversation_participant(c.id) p ON TRUE
LEFT JOIN LATERAL (
    SELECT message.body,
           message.direction,
           to_char(message.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at_text
    FROM messages message
    WHERE message.organization_id = c.organization_id
      AND message.client_business_id = c.client_business_id
      AND message.conversation_id = c.id
    ORDER BY message.created_at DESC, message.id DESC
    LIMIT 1
) lm ON TRUE
WHERE c.id = $1";

const MESSAGE_LIST_SQL: &str = "SELECT
    m.id,
    m.conversation_id,
    m.direction,
    m.author_type,
    message_author_email(m.id) AS author_email,
    m.body,
    m.provider_message_id,
    m.delivery_status,
    m.attempt_count,
    CASE WHEN m.queue_released_at IS NULL THEN NULL
         ELSE to_char(m.queue_released_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS queue_released_at,
    m.queue_release_reason,
    m.last_error_code,
    CASE WHEN m.queued_at IS NULL THEN NULL
         ELSE to_char(m.queued_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS queued_at,
    CASE WHEN m.accepted_at IS NULL THEN NULL
         ELSE to_char(m.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS accepted_at,
    CASE WHEN m.sent_at IS NULL THEN NULL
         ELSE to_char(m.sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS sent_at,
    CASE WHEN m.delivered_at IS NULL THEN NULL
         ELSE to_char(m.delivered_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS delivered_at,
    CASE WHEN m.read_at IS NULL THEN NULL
         ELSE to_char(m.read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS read_at,
    CASE WHEN m.failed_at IS NULL THEN NULL
         ELSE to_char(m.failed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS failed_at,
    CASE WHEN m.delivery_unknown_at IS NULL THEN NULL
         ELSE to_char(m.delivery_unknown_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS delivery_unknown_at,
    to_char(m.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(m.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
FROM messages m
WHERE m.conversation_id = $1
ORDER BY m.created_at, m.id";

const MESSAGE_BY_ID_SQL: &str = "SELECT
    m.id,
    m.conversation_id,
    m.direction,
    m.author_type,
    message_author_email(m.id) AS author_email,
    m.body,
    m.provider_message_id,
    m.delivery_status,
    m.attempt_count,
    CASE WHEN m.queue_released_at IS NULL THEN NULL
         ELSE to_char(m.queue_released_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS queue_released_at,
    m.queue_release_reason,
    m.last_error_code,
    CASE WHEN m.queued_at IS NULL THEN NULL
         ELSE to_char(m.queued_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS queued_at,
    CASE WHEN m.accepted_at IS NULL THEN NULL
         ELSE to_char(m.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS accepted_at,
    CASE WHEN m.sent_at IS NULL THEN NULL
         ELSE to_char(m.sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS sent_at,
    CASE WHEN m.delivered_at IS NULL THEN NULL
         ELSE to_char(m.delivered_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS delivered_at,
    CASE WHEN m.read_at IS NULL THEN NULL
         ELSE to_char(m.read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS read_at,
    CASE WHEN m.failed_at IS NULL THEN NULL
         ELSE to_char(m.failed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS failed_at,
    CASE WHEN m.delivery_unknown_at IS NULL THEN NULL
         ELSE to_char(m.delivery_unknown_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS delivery_unknown_at,
    to_char(m.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(m.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
FROM messages m
WHERE m.id = $1 AND m.conversation_id = $2";

const ATTEMPTS_SQL: &str = "SELECT
    a.id,
    a.message_id,
    a.attempt_no,
    a.state,
    a.provider_message_id,
    a.error_code,
    to_char(a.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS started_at,
    CASE WHEN a.provider_accepted_at IS NULL THEN NULL
         ELSE to_char(a.provider_accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS provider_accepted_at,
    CASE WHEN a.finished_at IS NULL THEN NULL
         ELSE to_char(a.finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS finished_at,
    to_char(a.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
FROM outbound_attempts a
WHERE a.conversation_id = $1
ORDER BY a.message_id, a.attempt_no, a.started_at, a.id";

#[derive(Debug, FromRow)]
struct ConversationRow {
    id: Uuid,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    channel_type: String,
    channel_display_name: String,
    channel_lifecycle_state: String,
    team_id: Uuid,
    team_name: String,
    assigned_membership_id: Option<Uuid>,
    assigned_to_email: Option<String>,
    participant_type: String,
    participant_detail: Option<String>,
    status: String,
    is_activation_test: bool,
    last_inbound_at: Option<String>,
    whatsapp_reply_window_expires_at: Option<String>,
    whatsapp_window_open: bool,
    resolved_at: Option<String>,
    created_at: String,
    updated_at: String,
    version: i64,
    last_message_body: Option<String>,
    last_message_direction: Option<String>,
    last_message_at: Option<String>,
}

impl From<ConversationRow> for ConversationResponse {
    fn from(row: ConversationRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            client_business_id: row.client_business_id,
            channel_connection_id: row.channel_connection_id,
            channel_type: row.channel_type,
            channel_display_name: row.channel_display_name,
            channel_lifecycle_state: row.channel_lifecycle_state,
            team_id: row.team_id,
            team_name: row.team_name,
            assigned_membership_id: row.assigned_membership_id,
            assigned_to_email: row.assigned_to_email,
            participant_type: row.participant_type,
            participant_detail: row.participant_detail,
            status: row.status,
            is_activation_test: row.is_activation_test,
            last_inbound_at: row.last_inbound_at,
            whatsapp_reply_window_expires_at: row.whatsapp_reply_window_expires_at,
            whatsapp_window_open: row.whatsapp_window_open,
            resolved_at: row.resolved_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            version: row.version,
            last_message_body: row.last_message_body,
            last_message_direction: row.last_message_direction,
            last_message_at: row.last_message_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct MessageRow {
    id: Uuid,
    conversation_id: Uuid,
    direction: String,
    author_type: String,
    author_email: Option<String>,
    body: String,
    provider_message_id: Option<String>,
    delivery_status: Option<String>,
    attempt_count: i32,
    queue_released_at: Option<String>,
    queue_release_reason: Option<String>,
    last_error_code: Option<String>,
    queued_at: Option<String>,
    accepted_at: Option<String>,
    sent_at: Option<String>,
    delivered_at: Option<String>,
    read_at: Option<String>,
    failed_at: Option<String>,
    delivery_unknown_at: Option<String>,
    created_at: String,
    updated_at: String,
}

impl From<MessageRow> for MessageResponse {
    fn from(row: MessageRow) -> Self {
        let recoverable = row.direction == "outbound"
            && matches!(
                row.delivery_status.as_deref(),
                Some("failed" | "delivery_unknown")
            )
            && row.queue_released_at.is_none();
        Self {
            id: row.id,
            conversation_id: row.conversation_id,
            direction: row.direction,
            author_type: row.author_type,
            author_email: row.author_email,
            body: row.body,
            provider_message_id: row.provider_message_id,
            delivery_status: row.delivery_status,
            attempt_count: row.attempt_count,
            queue_released_at: row.queue_released_at,
            queue_release_reason: row.queue_release_reason,
            last_error_code: row.last_error_code,
            queued_at: row.queued_at,
            accepted_at: row.accepted_at,
            sent_at: row.sent_at,
            delivered_at: row.delivered_at,
            read_at: row.read_at,
            failed_at: row.failed_at,
            delivery_unknown_at: row.delivery_unknown_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            can_retry: recoverable,
            can_skip: recoverable,
        }
    }
}

#[derive(Debug, FromRow)]
struct AttemptRow {
    id: Uuid,
    message_id: Uuid,
    attempt_no: i32,
    state: String,
    provider_message_id: Option<String>,
    error_code: Option<String>,
    started_at: String,
    provider_accepted_at: Option<String>,
    finished_at: Option<String>,
    updated_at: String,
}

impl From<AttemptRow> for OutboundAttemptResponse {
    fn from(row: AttemptRow) -> Self {
        Self {
            id: row.id,
            message_id: row.message_id,
            attempt_no: row.attempt_no,
            state: row.state,
            provider_message_id: row.provider_message_id,
            error_code: row.error_code,
            started_at: row.started_at,
            provider_accepted_at: row.provider_accepted_at,
            finished_at: row.finished_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct EligibleHandlerRow {
    membership_id: Uuid,
    email: String,
    role: String,
}

impl From<EligibleHandlerRow> for EligibleHandlerResponse {
    fn from(row: EligibleHandlerRow) -> Self {
        Self {
            membership_id: row.membership_id,
            email: row.email,
            role: row.role,
        }
    }
}

#[derive(Debug, FromRow)]
struct TransferableTeamRow {
    id: Uuid,
    name: String,
}

impl From<TransferableTeamRow> for TransferableTeamResponse {
    fn from(row: TransferableTeamRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
        }
    }
}

#[derive(Debug, FromRow)]
struct RoutingExceptionRow {
    id: Uuid,
    organization_id: Option<Uuid>,
    client_business_id: Option<Uuid>,
    channel_connection_id: Option<Uuid>,
    event_id: Option<Uuid>,
    reason_code: String,
    diagnostic: String,
    created_at: String,
    payload_purge_after: String,
}

impl From<RoutingExceptionRow> for RoutingExceptionResponse {
    fn from(row: RoutingExceptionRow) -> Self {
        Self {
            id: row.id,
            organization_id: row.organization_id,
            client_business_id: row.client_business_id,
            channel_connection_id: row.channel_connection_id,
            event_id: row.event_id,
            reason_code: row.reason_code,
            diagnostic: row.diagnostic,
            created_at: row.created_at,
            payload_purge_after: row.payload_purge_after,
        }
    }
}

async fn load_conversation(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<Option<ConversationResponse>, ApiError> {
    let row = sqlx::query_as::<_, ConversationRow>(CONVERSATION_SELECT_BY_ID_SQL)
        .bind(conversation_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(map_channel_error)?;
    Ok(row.map(ConversationResponse::from))
}

async fn require_conversation(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<ConversationResponse, ApiError> {
    load_conversation(transaction, conversation_id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Conversation not found"))
}

#[derive(Debug, FromRow)]
struct ConversationMutationRow {
    assigned_membership_id: Option<Uuid>,
    team_id: Uuid,
    updated_at: String,
    version: i64,
}

/// Some authorized mutations revoke the actor's own row visibility (an assigned
/// handler handing off to another handler or transferring to another Team).
/// When the post-mutation RLS read no longer returns the row, apply the trusted
/// mutation result to the pre-mutation response so the authorized operation
/// still succeeds and returns accurate state without weakening read policies.
async fn conversation_after_mutation(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
    mut fallback: ConversationResponse,
    mutation: ConversationMutationRow,
    assigned_to_email: Option<String>,
    team_name: Option<String>,
) -> Result<ConversationResponse, ApiError> {
    if let Some(conversation) = load_conversation(transaction, conversation_id).await? {
        return Ok(conversation);
    }
    fallback.assigned_membership_id = mutation.assigned_membership_id;
    fallback.assigned_to_email = assigned_to_email;
    fallback.team_id = mutation.team_id;
    if let Some(name) = team_name {
        fallback.team_name = name;
    }
    fallback.updated_at = mutation.updated_at;
    fallback.version = mutation.version;
    Ok(fallback)
}

async fn load_messages(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<Vec<MessageResponse>, ApiError> {
    let rows = sqlx::query_as::<_, MessageRow>(MESSAGE_LIST_SQL)
        .bind(conversation_id)
        .fetch_all(&mut **transaction)
        .await
        .map_err(map_channel_error)?;
    Ok(rows.into_iter().map(MessageResponse::from).collect())
}

async fn load_message(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
    message_id: Uuid,
) -> Result<MessageResponse, ApiError> {
    let row = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(message_id)
        .bind(conversation_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(map_channel_error)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Message not found"))?;
    Ok(MessageResponse::from(row))
}

async fn load_attempts(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<Vec<OutboundAttemptResponse>, ApiError> {
    let rows = sqlx::query_as::<_, AttemptRow>(ATTEMPTS_SQL)
        .bind(conversation_id)
        .fetch_all(&mut **transaction)
        .await
        .map_err(map_channel_error)?;
    Ok(rows
        .into_iter()
        .map(OutboundAttemptResponse::from)
        .collect())
}

async fn load_eligible_handlers(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<Vec<EligibleHandlerResponse>, ApiError> {
    let rows = sqlx::query_as::<_, EligibleHandlerRow>(
        "SELECT membership_id, email, role
         FROM conversation_eligible_handlers($1)",
    )
    .bind(conversation_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(map_channel_error)?;
    Ok(rows
        .into_iter()
        .map(EligibleHandlerResponse::from)
        .collect())
}

async fn load_detail(
    transaction: &mut Transaction<'_, Postgres>,
    conversation_id: Uuid,
) -> Result<ConversationDetailResponse, ApiError> {
    let conversation = require_conversation(transaction, conversation_id).await?;
    let messages = load_messages(transaction, conversation_id).await?;
    let attempts = load_attempts(transaction, conversation_id).await?;
    let eligible_handlers = load_eligible_handlers(transaction, conversation_id).await?;
    let transferable_teams = sqlx::query_as::<_, TransferableTeamRow>(
        "SELECT id, name
         FROM conversation_transferable_teams($1)",
    )
    .bind(conversation_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(map_channel_error)?
    .into_iter()
    .map(TransferableTeamResponse::from)
    .collect();
    Ok(ConversationDetailResponse {
        conversation,
        messages,
        attempts,
        eligible_handlers,
        transferable_teams,
    })
}

async fn begin_inbox_transaction<'a>(
    state: &'a AppState,
    user_account_id: Uuid,
) -> Result<
    (
        Transaction<'a, Postgres>,
        crate::authorization::ActorContext,
    ),
    ApiError,
> {
    let mut transaction = begin_user_transaction(&state.database, user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, user_account_id).await?;
    actor.authorize(Permission::ViewInbox)?;
    Ok((transaction, actor))
}

fn parse_optional_uuid(
    query: &HashMap<String, String>,
    name: &str,
) -> Result<Option<Uuid>, ApiError> {
    query
        .get(name)
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            Uuid::parse_str(value.trim())
                .map_err(|_| ApiError::validation(format!("{name} must be a UUID")))
        })
        .transpose()
}

#[utoipa::path(
    get,
    path = "/api/v1/conversations",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(
        ("status" = Option<String>, Query, description = "Filter by open, pending, or resolved"),
        ("channel_type" = Option<String>, Query, description = "Filter by whatsapp or website_chat"),
        ("channel_connection_id" = Option<Uuid>, Query, description = "Filter by Channel Connection"),
        ("team_id" = Option<Uuid>, Query, description = "Filter by Team"),
        ("client_business_id" = Option<Uuid>, Query, description = "Filter by Client Business"),
        ("assignment" = Option<String>, Query, description = "Filter by assigned, unassigned, or mine"),
        ("limit" = Option<i64>, Query, description = "Maximum results (1-200, default 100)")
    ),
    responses(
        (status = 200, description = "Conversations visible to the current membership", body = Vec<ConversationResponse>),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_conversations(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Vec<ConversationResponse>>, ApiError> {
    let status = query
        .get("status")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(status) = status.as_deref()
        && !matches!(status, "open" | "pending" | "resolved")
    {
        return Err(ApiError::validation(
            "status must be open, pending, or resolved",
        ));
    }
    let channel_type = query
        .get("channel_type")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(channel_type) = channel_type.as_deref()
        && !matches!(channel_type, "whatsapp" | "website_chat")
    {
        return Err(ApiError::validation(
            "channel_type must be whatsapp or website_chat",
        ));
    }
    let assignment = query
        .get("assignment")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(assignment) = assignment.as_deref()
        && !matches!(assignment, "assigned" | "unassigned" | "mine")
    {
        return Err(ApiError::validation(
            "assignment must be assigned, unassigned, or mine",
        ));
    }
    let channel_connection_id = parse_optional_uuid(&query, "channel_connection_id")?;
    let team_id = parse_optional_uuid(&query, "team_id")?;
    let client_business_id = parse_optional_uuid(&query, "client_business_id")?;
    let limit = match query.get("limit") {
        None => 100i64,
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| (1..=200).contains(value))
            .ok_or_else(|| ApiError::validation("limit must be between 1 and 200"))?,
    };

    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let rows = sqlx::query_as::<_, ConversationRow>(CONVERSATION_SELECT_LIST_SQL)
        .bind(status.as_deref())
        .bind(channel_type.as_deref())
        .bind(channel_connection_id)
        .bind(team_id)
        .bind(client_business_id)
        .bind(assignment.as_deref())
        .bind(limit)
        .fetch_all(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.into_iter().map(ConversationResponse::from).collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/conversations/{conversation_id}",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    responses(
        (status = 200, description = "Conversation detail with messages, outbound attempts, and eligible handlers", body = ConversationDetailResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_conversation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<ConversationDetailResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let detail = load_detail(&mut transaction, conversation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(detail))
}

#[utoipa::path(
    get,
    path = "/api/v1/conversations/{conversation_id}/messages",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    responses(
        (status = 200, description = "Conversation messages for polling", body = Vec<MessageResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_conversation_messages(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<Vec<MessageResponse>>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let _conversation = require_conversation(&mut transaction, conversation_id).await?;
    let messages = load_messages(&mut transaction, conversation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(messages))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/claim",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    responses(
        (status = 200, description = "Conversation claimed by the current handler", body = ConversationResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn claim_conversation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<ConversationResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    sqlx::query_scalar::<_, Uuid>("SELECT (conversation_assign_self($1)).id")
        .bind(conversation_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let conversation = require_conversation(&mut transaction, conversation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(conversation))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/assign",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    request_body = AssignConversationRequest,
    responses(
        (status = 200, description = "Conversation assigned to an eligible Team handler", body = ConversationResponse),
        (status = 400, description = "Invalid handler", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn assign_conversation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
    payload: Result<Json<AssignConversationRequest>, JsonRejection>,
) -> Result<Json<ConversationResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let previous = load_conversation(&mut transaction, conversation_id).await?;
    let target_email = if previous.is_some() {
        sqlx::query_scalar::<_, String>(
            "SELECT email
             FROM conversation_eligible_handlers($1)
             WHERE membership_id = $2",
        )
        .bind(conversation_id)
        .bind(request.membership_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(map_channel_error)?
    } else {
        None
    };
    let mutation = sqlx::query_as::<_, ConversationMutationRow>(
        "WITH mutated AS (SELECT * FROM conversation_assign($1, $2))
         SELECT assigned_membership_id,
                team_id,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
                version
         FROM mutated",
    )
    .bind(conversation_id)
    .bind(request.membership_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_channel_error)?;
    let previous = previous.ok_or_else(|| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Conversation is not accessible",
        )
    })?;
    let conversation = conversation_after_mutation(
        &mut transaction,
        conversation_id,
        previous,
        mutation,
        target_email,
        None,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(conversation))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/return-to-queue",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    responses(
        (status = 200, description = "Conversation returned to the Team queue", body = ConversationResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn return_conversation_to_queue(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
) -> Result<Json<ConversationResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    sqlx::query_scalar::<_, Uuid>("SELECT (conversation_return_to_queue($1)).id")
        .bind(conversation_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let conversation = require_conversation(&mut transaction, conversation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(conversation))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/transfer",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    request_body = TransferConversationRequest,
    responses(
        (status = 200, description = "Conversation transferred to another active Team of the same Client Business", body = ConversationResponse),
        (status = 400, description = "Invalid Team", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn transfer_conversation(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
    payload: Result<Json<TransferConversationRequest>, JsonRejection>,
) -> Result<Json<ConversationResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let previous = load_conversation(&mut transaction, conversation_id).await?;
    let target_team_name = if previous.is_some() {
        sqlx::query_scalar::<_, String>(
            "SELECT name
             FROM conversation_transferable_teams($1)
             WHERE id = $2",
        )
        .bind(conversation_id)
        .bind(request.team_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(map_channel_error)?
    } else {
        None
    };
    let mutation = sqlx::query_as::<_, ConversationMutationRow>(
        "WITH mutated AS (SELECT * FROM conversation_transfer_team($1, $2))
         SELECT assigned_membership_id,
                team_id,
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at,
                version
         FROM mutated",
    )
    .bind(conversation_id)
    .bind(request.team_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_channel_error)?;
    let previous = previous.ok_or_else(|| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Conversation is not accessible",
        )
    })?;
    let conversation = conversation_after_mutation(
        &mut transaction,
        conversation_id,
        previous,
        mutation,
        None,
        target_team_name,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(conversation))
}

#[utoipa::path(
    patch,
    path = "/api/v1/conversations/{conversation_id}/status",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    request_body = SetConversationStatusRequest,
    responses(
        (status = 200, description = "Conversation marked pending or resolved", body = ConversationResponse),
        (status = 400, description = "Invalid status", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Conflict", body = crate::error::ErrorResponse)
    )
)]
pub async fn set_conversation_status(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
    payload: Result<Json<SetConversationStatusRequest>, JsonRejection>,
) -> Result<Json<ConversationResponse>, ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let status = request.status.trim();
    if !matches!(status, "pending" | "resolved") {
        return Err(ApiError::validation("status must be pending or resolved"));
    }
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    sqlx::query_scalar::<_, Uuid>("SELECT (conversation_set_status($1, $2)).id")
        .bind(conversation_id)
        .bind(status)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let conversation = require_conversation(&mut transaction, conversation_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    publish_visitor_wake_for_conversation_best_effort(
        &state.database,
        &state.cache,
        conversation_id,
    )
    .await;
    Ok(Json(conversation))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/messages",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("conversation_id" = Uuid, Path, description = "Conversation identifier")),
    request_body = SendReplyRequest,
    responses(
        (status = 201, description = "Agent reply persisted (Website Chat delivered or WhatsApp queued durably)", body = MessageResponse),
        (status = 400, description = "Invalid message body", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden or not assigned", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Channel not active or WhatsApp window closed", body = crate::error::ErrorResponse)
    )
)]
pub async fn send_conversation_reply(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(conversation_id): Path<Uuid>,
    payload: Result<Json<SendReplyRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<MessageResponse>), ApiError> {
    let Json(request) = payload.map_err(|_| ApiError::validation("Request body is invalid"))?;
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    let message_id = sqlx::query_scalar::<_, Uuid>("SELECT (conversation_send_reply($1, $2)).id")
        .bind(conversation_id)
        .bind(&request.body)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let website_chat_visitor: Option<Uuid> =
        sqlx::query_scalar("SELECT app_conversation_website_visitor($1)")
            .bind(conversation_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_channel_error)?;
    let message = load_message(&mut transaction, conversation_id, message_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    if website_chat_visitor.is_some() {
        publish_visitor_wake_best_effort(&state.cache, conversation_id, message_id).await;
    }
    Ok((StatusCode::CREATED, Json(message)))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/messages/{message_id}/retry",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(
        ("conversation_id" = Uuid, Path, description = "Conversation identifier"),
        ("message_id" = Uuid, Path, description = "Failed or Delivery Unknown outbound message identifier")
    ),
    responses(
        (status = 200, description = "Authorized retry queued as a new attempt and audited", body = MessageResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Not retryable, recovery decision recorded, channel not active, or window closed", body = crate::error::ErrorResponse)
    )
)]
pub async fn retry_outbound_message(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path((conversation_id, message_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<MessageResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    sqlx::query_scalar::<_, Uuid>("SELECT (conversation_retry_message($1, $2)).id")
        .bind(conversation_id)
        .bind(message_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let message = load_message(&mut transaction, conversation_id, message_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(message))
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{conversation_id}/messages/{message_id}/skip",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(
        ("conversation_id" = Uuid, Path, description = "Conversation identifier"),
        ("message_id" = Uuid, Path, description = "Failed or Delivery Unknown outbound message identifier")
    ),
    responses(
        (status = 200, description = "Skip and Continue recorded; later FIFO messages may proceed", body = MessageResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse),
        (status = 404, description = "Not found", body = crate::error::ErrorResponse),
        (status = 409, description = "Not skippable", body = crate::error::ErrorResponse)
    )
)]
pub async fn skip_outbound_message(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path((conversation_id, message_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<MessageResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_inbox_transaction(&state, context.user_account_id).await?;
    sqlx::query_scalar::<_, Uuid>("SELECT (conversation_skip_message($1, $2)).id")
        .bind(conversation_id)
        .bind(message_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
    let message = load_message(&mut transaction, conversation_id, message_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(message))
}

#[utoipa::path(
    get,
    path = "/api/v1/routing-exceptions",
    tag = "conversations",
    security(("cookieAuth" = [])),
    params(("limit" = Option<i64>, Query, description = "Maximum results (1-200, default 100)")),
    responses(
        (status = 200, description = "Terminal Routing Exceptions visible to an Owner or Administrator", body = Vec<RoutingExceptionResponse>),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Forbidden", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_routing_exceptions(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Vec<RoutingExceptionResponse>>, ApiError> {
    let limit = match query.get("limit") {
        None => 100i64,
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| (1..=200).contains(value))
            .ok_or_else(|| ApiError::validation("limit must be between 1 and 200"))?,
    };
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewRoutingExceptions)?;
    let rows = sqlx::query_as::<_, RoutingExceptionRow>(
        "SELECT
            id,
            organization_id,
            client_business_id,
            channel_connection_id,
            event_id,
            reason_code,
            diagnostic,
            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
            to_char(payload_purge_after AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS payload_purge_after
         FROM routing_exceptions
         ORDER BY created_at DESC, id DESC
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&mut *transaction)
    .await
    .map_err(map_channel_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.into_iter()
            .map(RoutingExceptionResponse::from)
            .collect(),
    ))
}
