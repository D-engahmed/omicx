use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use omicx_runtime::cache::{Cache, CacheError, CacheHealth};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{ActorContext, Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::{begin_user_transaction, set_user_context};

pub mod ws;

const STAFF_WAKE_CHANNEL_PREFIX: &str = "omicx:realtime:member:";
const VISITOR_WAKE_CHANNEL_PREFIX: &str = "omicx:realtime:visitor:";
const DEFAULT_RECONCILE_LIMIT: usize = 50;

#[derive(Debug, Clone)]
pub struct RealtimeConfig {
    pub heartbeat_interval: Duration,
    pub idle_timeout: Duration,
    pub reconcile_interval: Duration,
    pub handshake_timeout: Duration,
    pub max_connections: usize,
    pub max_connections_per_membership: usize,
    pub max_visitor_connections_per_visitor: usize,
}

impl Default for RealtimeConfig {
    fn default() -> Self {
        Self {
            heartbeat_interval: Duration::from_secs(25),
            idle_timeout: Duration::from_secs(90),
            reconcile_interval: Duration::from_secs(15),
            handshake_timeout: Duration::from_secs(10),
            max_connections: 1024,
            max_connections_per_membership: 5,
            max_visitor_connections_per_visitor: 3,
        }
    }
}

pub struct RealtimeState {
    pub config: RealtimeConfig,
    global_slots: Arc<Semaphore>,
    per_key: Arc<StdMutex<HashMap<Uuid, usize>>>,
    active_connections: Arc<AtomicU64>,
    total_connections_opened: Arc<AtomicU64>,
}

impl RealtimeState {
    pub fn new(config: RealtimeConfig) -> Self {
        let max_connections = config.max_connections.max(1);
        Self {
            config,
            global_slots: Arc::new(Semaphore::new(max_connections)),
            per_key: Arc::new(StdMutex::new(HashMap::new())),
            active_connections: Arc::new(AtomicU64::new(0)),
            total_connections_opened: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn try_acquire(&self, key: Uuid, per_key_limit: usize) -> Option<RealtimeConnectionGuard> {
        let permit = self.global_slots.clone().try_acquire_owned().ok()?;
        let limit = per_key_limit.max(1);
        let mut counts = self
            .per_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = counts.entry(key).or_insert(0);
        if *count >= limit {
            return None;
        }
        *count += 1;
        drop(counts);
        self.active_connections.fetch_add(1, Ordering::Relaxed);
        self.total_connections_opened
            .fetch_add(1, Ordering::Relaxed);
        Some(RealtimeConnectionGuard {
            _permit: permit,
            key,
            per_key: Arc::clone(&self.per_key),
            active_connections: Arc::clone(&self.active_connections),
        })
    }

    pub fn active_connections(&self) -> u64 {
        self.active_connections.load(Ordering::Relaxed)
    }

    pub fn total_connections_opened(&self) -> u64 {
        self.total_connections_opened.load(Ordering::Relaxed)
    }
}

pub struct RealtimeConnectionGuard {
    _permit: OwnedSemaphorePermit,
    key: Uuid,
    per_key: Arc<StdMutex<HashMap<Uuid, usize>>>,
    active_connections: Arc<AtomicU64>,
}

impl Drop for RealtimeConnectionGuard {
    fn drop(&mut self) {
        let mut counts = self
            .per_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = counts.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
        self.active_connections.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NotificationResponse {
    pub id: Uuid,
    pub notification_type: String,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub metadata: Value,
    pub is_read: bool,
    pub read_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NotificationListResponse {
    pub notifications: Vec<NotificationResponse>,
    pub unread_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UnreadCountResponse {
    pub unread_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarkAllReadResponse {
    pub updated: i64,
    pub unread_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RealtimeEventResponse {
    pub event_id: Uuid,
    pub organization_id: Uuid,
    pub sequence: i64,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub entity_version: Option<i64>,
    pub payload: Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RealtimeSyncResponse {
    pub events: Vec<RealtimeEventResponse>,
    pub high_watermark: i64,
    pub has_more: bool,
    pub resync_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RealtimeHealthResponse {
    pub durable_store: String,
    pub wake_transport: String,
    pub pending_wakeups: i64,
    pub oldest_pending_seconds: i64,
    pub active_connections: u64,
    pub total_connections_opened: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebsiteChatRealtimeTicketResponse {
    pub ticket: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebsiteChatRealtimeEventResponse {
    pub conversation_id: Uuid,
    pub message_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RealtimeErrorFrame {
    #[serde(rename = "type")]
    pub message_type: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct StaffSessionIdentity {
    pub session_id: Uuid,
    pub user_account_id: Uuid,
    pub membership_id: Uuid,
    pub organization_id: Uuid,
    pub role: String,
}

#[derive(Debug, FromRow)]
struct NotificationRow {
    id: Uuid,
    notification_type: String,
    entity_type: String,
    entity_id: Uuid,
    metadata_text: String,
    read_at: Option<String>,
    created_at: String,
}

impl NotificationRow {
    fn into_response(self) -> NotificationResponse {
        let metadata =
            serde_json::from_str(&self.metadata_text).unwrap_or_else(|_| serde_json::json!({}));
        let is_read = self.read_at.is_some();
        NotificationResponse {
            id: self.id,
            notification_type: self.notification_type,
            entity_type: self.entity_type,
            entity_id: self.entity_id,
            metadata,
            is_read,
            read_at: self.read_at,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct EventRow {
    event_id: Uuid,
    organization_id: Uuid,
    sequence: i64,
    event_type: String,
    entity_type: String,
    entity_id: Uuid,
    entity_version: Option<i64>,
    payload_text: String,
    created_at: String,
}

impl EventRow {
    fn into_response(self) -> RealtimeEventResponse {
        let payload =
            serde_json::from_str(&self.payload_text).unwrap_or_else(|_| serde_json::json!({}));
        RealtimeEventResponse {
            event_id: self.event_id,
            organization_id: self.organization_id,
            sequence: self.sequence,
            event_type: self.event_type,
            entity_type: self.entity_type,
            entity_id: self.entity_id,
            entity_version: self.entity_version,
            payload,
            created_at: self.created_at,
        }
    }
}

pub fn staff_wake_channel(membership_id: Uuid) -> String {
    format!("{STAFF_WAKE_CHANNEL_PREFIX}{membership_id}")
}

pub fn visitor_wake_channel(conversation_id: Uuid) -> String {
    format!("{VISITOR_WAKE_CHANNEL_PREFIX}{conversation_id}")
}

pub async fn publish_pending_wakeups(pool: &PgPool, cache: &Cache) -> Result<usize, String> {
    let pending: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT recipient_membership_id, max_sequence
         FROM realtime_pending_wakeups($1)",
    )
    .bind(200_i32)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("pending wake-up lookup failed: {error}"))?;

    let mut published = 0usize;
    for (membership_id, through_sequence) in pending {
        let payload = serde_json::json!({
            "membership_id": membership_id,
            "through_sequence": through_sequence,
        })
        .to_string();
        cache
            .publish(&staff_wake_channel(membership_id), &payload)
            .await
            .map_err(|error| format!("Redis wake publish failed: {error}"))?;
        sqlx::query("SELECT realtime_mark_notified($1, $2)")
            .bind(membership_id)
            .bind(through_sequence)
            .execute(pool)
            .await
            .map_err(|error| format!("wake-up acknowledgement update failed: {error}"))?;
        published += 1;
    }
    Ok(published)
}

pub async fn publish_pending_wakeups_best_effort(pool: &PgPool, cache: &Cache) {
    match publish_pending_wakeups(pool, cache).await {
        Ok(count) if count > 0 => {
            tracing::debug!(
                memberships_woken = count,
                "realtime pending wake-ups published"
            );
        }
        Ok(_) => {}
        Err(error) => {
            tracing::debug!(error = %error, "realtime wake transport unavailable; durable cursor reconciliation will recover");
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RealtimeRetentionStats {
    pub notifications_deleted: i64,
    pub events_deleted: i64,
    pub visitor_tickets_deleted: i64,
}

/// Bounded retention sweep using PostgreSQL time. Only expired Notifications,
/// per-Membership realtime events, and expired short-lived Visitor tickets are
/// eligible; business records and outbox/audit data are never touched here.
pub async fn run_realtime_maintenance(
    pool: &PgPool,
    batch_limit: i32,
) -> Result<RealtimeRetentionStats, sqlx::Error> {
    let notifications_deleted: i32 = sqlx::query_scalar("SELECT retention_purge_notifications($1)")
        .bind(batch_limit)
        .fetch_one(pool)
        .await?;
    let events_deleted: i32 =
        sqlx::query_scalar("SELECT retention_purge_member_realtime_events($1)")
            .bind(batch_limit)
            .fetch_one(pool)
            .await?;
    let visitor_tickets_deleted: i32 =
        sqlx::query_scalar("SELECT retention_purge_expired_visitor_tickets($1)")
            .bind(batch_limit)
            .fetch_one(pool)
            .await?;
    Ok(RealtimeRetentionStats {
        notifications_deleted: i64::from(notifications_deleted),
        events_deleted: i64::from(events_deleted),
        visitor_tickets_deleted: i64::from(visitor_tickets_deleted),
    })
}

pub async fn publish_visitor_wake(
    cache: &Cache,
    conversation_id: Uuid,
    message_id: Uuid,
) -> Result<(), CacheError> {
    let payload = serde_json::json!({
        "conversation_id": conversation_id,
        "message_id": message_id,
    })
    .to_string();
    cache
        .publish(&visitor_wake_channel(conversation_id), &payload)
        .await?;
    Ok(())
}

pub async fn publish_visitor_wake_best_effort(
    cache: &Cache,
    conversation_id: Uuid,
    message_id: Uuid,
) {
    if let Err(error) = publish_visitor_wake(cache, conversation_id, message_id).await {
        tracing::warn!(
            conversation_id = %conversation_id,
            error = %error,
            "visitor wake transport unavailable; Visitor cursor reconciliation will recover"
        );
    }
}

pub async fn publish_visitor_wake_for_conversation_best_effort(
    pool: &PgPool,
    cache: &Cache,
    conversation_id: Uuid,
) {
    let is_visitor: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT app_conversation_website_visitor($1) IS NOT NULL")
            .bind(conversation_id)
            .fetch_one(pool)
            .await;
    match is_visitor {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            tracing::debug!(error = %error, conversation_id = %conversation_id, "visitor wake scope lookup failed");
            return;
        }
    }
    let latest_message: Result<Option<Uuid>, sqlx::Error> =
        sqlx::query_scalar("SELECT app_conversation_visitor_latest_message_id($1)")
            .bind(conversation_id)
            .fetch_optional(pool)
            .await;
    if let Ok(Some(message_id)) = latest_message {
        publish_visitor_wake_best_effort(cache, conversation_id, message_id).await;
    }
}

pub fn map_realtime_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error {
        let message = database_error.message();
        if message.contains("notification_not_found") {
            return ApiError::new(StatusCode::NOT_FOUND, "not_found", "Notification not found");
        }
        if message.contains("visitor_session_invalid") {
            return ApiError::new(
                StatusCode::UNAUTHORIZED,
                "visitor_session_invalid",
                "The visitor session is invalid or expired",
            );
        }
        if message.contains("realtime_ticket_rate_limited") {
            return ApiError::rate_limited(60);
        }
        if message.contains("invalid_realtime_ticket") {
            return ApiError::validation("Realtime ticket is invalid");
        }
        if let Some(code) = database_error.code() {
            return match code.as_ref() {
                "28000" => ApiError::unauthorized(),
                "42501" => ApiError::new(
                    StatusCode::FORBIDDEN,
                    "active_membership_required",
                    "An active Organization Membership is required",
                ),
                "P0002" => ApiError::new(StatusCode::NOT_FOUND, "not_found", "Resource not found"),
                "22023" | "23514" => ApiError::validation("The request contains an invalid value"),
                _ => ApiError::internal(),
            };
        }
    }
    ApiError::internal()
}

fn parse_limit(query: &HashMap<String, String>, default: i64, max: i64) -> Result<i64, ApiError> {
    match query.get("limit") {
        None => Ok(default),
        Some(raw) => {
            let value = raw
                .parse::<i64>()
                .map_err(|_| ApiError::validation("limit must be an integer"))?;
            if value < 1 || value > max {
                return Err(ApiError::validation(format!(
                    "limit must be between 1 and {max}"
                )));
            }
            Ok(value)
        }
    }
}

async fn load_active_actor(
    transaction: &mut Transaction<'_, Postgres>,
    context: &AuthContext,
) -> Result<ActorContext, ApiError> {
    let actor = load_actor_context(transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewWorkspace)?;
    Ok(actor)
}

async fn unread_count_in_tx(
    transaction: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    membership_id: Uuid,
) -> Result<i64, ApiError> {
    sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM notifications
         WHERE organization_id = $1
           AND recipient_membership_id = $2
           AND read_at IS NULL",
    )
    .bind(organization_id)
    .bind(membership_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(map_realtime_error)
}

#[utoipa::path(
    get,
    path = "/api/v1/notifications",
    tag = "notifications",
    security(("cookieAuth" = [])),
    params(
        ("limit" = Option<i64>, Query, description = "Page size between 1 and 200, default 100"),
        ("unread_only" = Option<bool>, Query, description = "Return only unread Notifications"),
        ("before_notification_id" = Option<Uuid>, Query, description = "Keyset pagination cursor")
    ),
    responses(
        (status = 200, description = "Notification inbox for the authenticated Membership", body = NotificationListResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn list_notifications(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<NotificationListResponse>, ApiError> {
    let limit = parse_limit(&query, 100, 200)?;
    let unread_only = match query.get("unread_only") {
        None => false,
        Some(raw) => raw
            .parse::<bool>()
            .map_err(|_| ApiError::validation("unread_only must be true or false"))?,
    };
    let before = query
        .get("before_notification_id")
        .map(|raw| Uuid::parse_str(raw))
        .transpose()
        .map_err(|_| ApiError::validation("before_notification_id must be a UUID"))?;

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_active_actor(&mut transaction, &context).await?;

    let rows = sqlx::query_as::<_, NotificationRow>(
        "SELECT notification.id, notification.notification_type,
                notification.entity_type, notification.entity_id,
                notification.metadata::text AS metadata_text,
                CASE WHEN notification.read_at IS NULL THEN NULL
                     ELSE to_char(notification.read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
                END AS read_at,
                to_char(notification.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at
         FROM notifications notification
         WHERE notification.organization_id = $1
           AND notification.recipient_membership_id = $2
           AND ($3::boolean = FALSE OR notification.read_at IS NULL)
           AND (
               $4::uuid IS NULL
               OR (notification.created_at, notification.id) < (
                   SELECT prior.created_at, prior.id
                   FROM notifications prior
                   WHERE prior.id = $4
                     AND prior.organization_id = $1
                     AND prior.recipient_membership_id = $2
               )
           )
         ORDER BY notification.created_at DESC, notification.id DESC
         LIMIT $5",
    )
    .bind(actor.organization_id)
    .bind(actor.membership_id)
    .bind(unread_only)
    .bind(before)
    .bind(limit)
    .fetch_all(&mut *transaction)
    .await
    .map_err(map_realtime_error)?;

    let unread_count =
        unread_count_in_tx(&mut transaction, actor.organization_id, actor.membership_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    Ok(Json(NotificationListResponse {
        notifications: rows
            .into_iter()
            .map(NotificationRow::into_response)
            .collect(),
        unread_count,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/notifications/unread-count",
    tag = "notifications",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Unread Notification count for the authenticated Membership", body = UnreadCountResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn notification_unread_count(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<UnreadCountResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_active_actor(&mut transaction, &context).await?;
    let unread_count =
        unread_count_in_tx(&mut transaction, actor.organization_id, actor.membership_id).await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(UnreadCountResponse { unread_count }))
}

#[utoipa::path(
    post,
    path = "/api/v1/notifications/{notification_id}/read",
    tag = "notifications",
    security(("cookieAuth" = [])),
    params(("notification_id" = Uuid, Path, description = "Notification identifier")),
    responses(
        (status = 200, description = "Notification marked read (idempotent)", body = NotificationResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse),
        (status = 404, description = "Notification not found for this Membership", body = crate::error::ErrorResponse)
    )
)]
pub async fn mark_notification_read(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(notification_id): Path<Uuid>,
) -> Result<Json<NotificationResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let _actor = load_active_actor(&mut transaction, &context).await?;

    let row = sqlx::query_as::<_, NotificationRow>(
        "SELECT notification.id, notification.notification_type,
                notification.entity_type, notification.entity_id,
                notification.metadata::text AS metadata_text,
                CASE WHEN notification.read_at IS NULL THEN NULL
                     ELSE to_char(notification.read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')
                END AS read_at,
                to_char(notification.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at
         FROM notification_mark_read($1) notification",
    )
    .bind(notification_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(map_realtime_error)?;

    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(row.into_response()))
}

#[utoipa::path(
    post,
    path = "/api/v1/notifications/read-all",
    tag = "notifications",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "All unread Notifications marked read (idempotent)", body = MarkAllReadResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn mark_all_notifications_read(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<MarkAllReadResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let _actor = load_active_actor(&mut transaction, &context).await?;
    let updated: i32 = sqlx::query_scalar("SELECT notification_mark_all_read()")
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_realtime_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;
    Ok(Json(MarkAllReadResponse {
        updated: i64::from(updated),
        unread_count: 0,
    }))
}

async fn query_sync_in_tx(
    transaction: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    membership_id: Uuid,
    after_sequence: Option<i64>,
    limit: usize,
) -> Result<RealtimeSyncResponse, ApiError> {
    let head = sqlx::query_scalar::<_, i64>("SELECT app_realtime_head($1)")
        .bind(membership_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(map_realtime_error)?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::FORBIDDEN,
                "active_membership_required",
                "An active Organization Membership is required",
            )
        })?;

    let Some(cursor) = after_sequence else {
        return Ok(RealtimeSyncResponse {
            events: Vec::new(),
            high_watermark: head,
            has_more: false,
            resync_required: true,
        });
    };
    if cursor < 0 {
        return Err(ApiError::validation("after_sequence must be non-negative"));
    }
    if cursor > head {
        return Ok(RealtimeSyncResponse {
            events: Vec::new(),
            high_watermark: head,
            has_more: false,
            resync_required: true,
        });
    }
    if cursor == head {
        return Ok(RealtimeSyncResponse {
            events: Vec::new(),
            high_watermark: head,
            has_more: false,
            resync_required: false,
        });
    }

    let fetch_limit = i64::try_from(limit.saturating_add(1))
        .map_err(|_| ApiError::validation("limit is too large"))?;
    let rows = sqlx::query_as::<_, EventRow>(
        "SELECT event_id, organization_id, sequence, event_type,
                entity_type, entity_id, entity_version, payload::text AS payload_text,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at
         FROM member_realtime_events
         WHERE organization_id = $1
           AND recipient_membership_id = $2
           AND sequence > $3
         ORDER BY sequence ASC
         LIMIT $4",
    )
    .bind(organization_id)
    .bind(membership_id)
    .bind(cursor)
    .bind(fetch_limit)
    .fetch_all(&mut **transaction)
    .await
    .map_err(map_realtime_error)?;

    if rows.is_empty() {
        // The cursor is older than retained history: require a fresh snapshot.
        return Ok(RealtimeSyncResponse {
            events: Vec::new(),
            high_watermark: head,
            has_more: false,
            resync_required: true,
        });
    }

    let mut expected = cursor;
    for row in &rows {
        let next = expected
            .checked_add(1)
            .ok_or_else(|| ApiError::validation("cursor is out of range"))?;
        if row.sequence != next {
            return Ok(RealtimeSyncResponse {
                events: Vec::new(),
                high_watermark: head,
                has_more: false,
                resync_required: true,
            });
        }
        expected = row.sequence;
    }

    let has_more = rows.len() > limit;
    let rows = if has_more {
        rows.into_iter().take(limit).collect::<Vec<_>>()
    } else {
        rows
    };
    Ok(RealtimeSyncResponse {
        events: rows.into_iter().map(EventRow::into_response).collect(),
        high_watermark: head,
        has_more,
        resync_required: false,
    })
}

/// Synchronizes a staff stream after verifying the Membership is still active
/// under the current authenticated account. Called for REST replay and WS
/// initial sync / gap resync. Existing WS connections also use it for live
/// catch-up after a Redis wake or periodic reconciliation tick.
pub async fn load_staff_sync(
    pool: &PgPool,
    user_account_id: Uuid,
    membership_id: Uuid,
    after_sequence: Option<i64>,
    limit: usize,
) -> Result<RealtimeSyncResponse, ApiError> {
    let mut transaction = pool.begin().await.map_err(|_| ApiError::internal())?;
    set_user_context(&mut transaction, user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, user_account_id).await?;
    if actor.membership_id != membership_id {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "active_membership_required",
            "An active Organization Membership is required",
        ));
    }
    let clamp_limit = limit.clamp(1, 200);
    let response = query_sync_in_tx(
        &mut transaction,
        actor.organization_id,
        actor.membership_id,
        after_sequence,
        clamp_limit,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(response)
}

#[utoipa::path(
    get,
    path = "/api/v1/realtime/events",
    tag = "realtime",
    security(("cookieAuth" = [])),
    params(
        ("after_sequence" = Option<i64>, Query, description = "Last processed per-Membership sequence; omit for resync_required"),
        ("limit" = Option<i64>, Query, description = "Maximum events (1-200, default 100)")
    ),
    responses(
        (status = 200, description = "Ordered durable replay; resync_required on missing/expired/tampered cursor", body = RealtimeSyncResponse),
        (status = 400, description = "Validation error", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_realtime_events(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<RealtimeSyncResponse>, ApiError> {
    let limit = parse_limit(&query, 100, 200)?;
    let limit = usize::try_from(limit).map_err(|_| ApiError::validation("limit is invalid"))?;
    let after_sequence = match query.get("after_sequence") {
        None => None,
        Some(raw) => Some(
            raw.parse::<i64>()
                .map_err(|_| ApiError::validation("after_sequence must be an integer"))?,
        ),
    };
    if let Some(cursor) = after_sequence
        && cursor < 0
    {
        return Err(ApiError::validation("after_sequence must be non-negative"));
    }

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_active_actor(&mut transaction, &context).await?;
    let sync = query_sync_in_tx(
        &mut transaction,
        actor.organization_id,
        actor.membership_id,
        after_sequence,
        limit,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(sync))
}

#[utoipa::path(
    get,
    path = "/api/v1/realtime/health",
    tag = "realtime",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Safe durable replay and wake-transport recovery telemetry", body = RealtimeHealthResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Active membership required", body = crate::error::ErrorResponse)
    )
)]
pub async fn realtime_health(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<RealtimeHealthResponse>, ApiError> {
    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let _actor = load_active_actor(&mut transaction, &context).await?;
    let (pending_wakeups, oldest_pending_seconds): (i64, i64) =
        sqlx::query_as("SELECT pending_wakeups, oldest_pending_seconds FROM realtime_telemetry()")
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_realtime_error)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    let cache_health = state.cache.health_check().await;
    Ok(Json(RealtimeHealthResponse {
        durable_store: "ok".to_owned(),
        wake_transport: if cache_health == CacheHealth::Healthy {
            "ok".to_owned()
        } else {
            "degraded".to_owned()
        },
        pending_wakeups,
        oldest_pending_seconds,
        active_connections: state.realtime.active_connections(),
        total_connections_opened: state.realtime.total_connections_opened(),
    }))
}

pub async fn load_staff_authorization_key(
    pool: &PgPool,
    membership_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT realtime_staff_authorization_key($1)")
        .bind(membership_id)
        .fetch_optional(pool)
        .await
}

pub async fn revalidate_staff_session(
    pool: &PgPool,
    token_hash: &str,
    idle_seconds: i32,
) -> Result<Option<StaffSessionIdentity>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT session_id, user_account_id, membership_id, organization_id, role
         FROM realtime_revalidate_staff_session($1, $2)",
    )
    .bind(token_hash)
    .bind(idle_seconds)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(
        |(session_id, user_account_id, membership_id, organization_id, role)| {
            StaffSessionIdentity {
                session_id,
                user_account_id,
                membership_id,
                organization_id,
                role,
            }
        },
    ))
}

pub fn default_reconcile_limit() -> usize {
    DEFAULT_RECONCILE_LIMIT
}
