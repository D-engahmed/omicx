use std::collections::HashMap;
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Instant as TokioInstant, MissedTickBehavior, interval_at, sleep, timeout};
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{ActorContext, Permission, load_actor_context};
use crate::crypto::sha256_base64;
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::realtime::{
    RealtimeConnectionGuard, RealtimeSyncResponse, StaffSessionIdentity,
    WebsiteChatRealtimeEventResponse, default_reconcile_limit, load_staff_authorization_key,
    load_staff_sync, revalidate_staff_session, staff_wake_channel, visitor_wake_channel,
};

const MAX_CLIENT_MESSAGE_BYTES: usize = 8 * 1024;
const MAX_WS_TRANSPORT_FRAME_BYTES: usize = 64 * 1024;
const MAX_SCOPE_IDS: usize = 100;
const SEND_TIMEOUT: Duration = Duration::from_secs(5);
const WAKE_RECONNECT_DELAY: Duration = Duration::from_secs(2);

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ClientScopes {
    #[serde(default)]
    client_business_ids: Vec<Uuid>,
    #[serde(default)]
    team_ids: Vec<Uuid>,
    #[serde(default)]
    conversation_ids: Vec<Uuid>,
}

impl ClientScopes {
    fn validate(&self) -> Result<(), ()> {
        if self.client_business_ids.len() > MAX_SCOPE_IDS
            || self.team_ids.len() > MAX_SCOPE_IDS
            || self.conversation_ids.len() > MAX_SCOPE_IDS
        {
            return Err(());
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum StaffClientMessage {
    Subscribe {
        cursor: Option<u64>,
        #[serde(default)]
        scopes: Option<ClientScopes>,
    },
    Sync {
        cursor: u64,
    },
    Ack {
        cursor: u64,
    },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum VisitorClientMessage {
    Subscribe { after_message_id: Option<Uuid> },
}

#[derive(Debug, Serialize)]
struct ServerSyncFrame<'a> {
    #[serde(rename = "type")]
    message_type: &'static str,
    events: &'a [crate::realtime::RealtimeEventResponse],
    high_watermark: i64,
    has_more: bool,
    resync_required: bool,
}

#[derive(Debug, Serialize)]
struct ServerErrorFrame<'a> {
    #[serde(rename = "type")]
    message_type: &'static str,
    code: &'a str,
    message: &'a str,
}

enum LiveAction {
    Continue,
    Close(u16, &'static str),
}

fn require_ws_origin(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(ApiError::origin_rejected)?;
    if !state.security.is_allowed_origin(origin) {
        return Err(ApiError::origin_rejected());
    }
    Ok(())
}

fn start_wake_listener(
    cache: omicx_runtime::cache::Cache,
    channel: String,
    sender: mpsc::Sender<()>,
) -> (JoinHandle<()>, oneshot::Receiver<()>) {
    let (ready_tx, ready_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let mut ready_tx = Some(ready_tx);
        loop {
            if sender.is_closed() {
                return;
            }
            match cache.subscribe(&channel).await {
                Ok(pubsub) => {
                    if let Some(ready) = ready_tx.take() {
                        let _ = ready.send(());
                    }
                    let mut messages = pubsub.into_on_message();
                    while messages.next().await.is_some() {
                        if sender.try_send(()).is_err() && sender.is_closed() {
                            return;
                        }
                    }
                }
                Err(_) => {
                    tracing::debug!(
                        channel = %channel,
                        "realtime wake transport unavailable for connection; retrying"
                    );
                }
            }
            if sender.is_closed() {
                return;
            }
            sleep(WAKE_RECONNECT_DELAY).await;
        }
    });
    (task, ready_rx)
}

async fn send_json(
    sink: &mut SplitSink<WebSocket, Message>,
    value: &impl Serialize,
) -> Result<(), ()> {
    let text = serde_json::to_string(value).map_err(|_| ())?;
    timeout(SEND_TIMEOUT, sink.send(Message::text(text)))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn send_close(sink: &mut SplitSink<WebSocket, Message>, code: u16, reason: &str) {
    let _ = timeout(
        Duration::from_secs(2),
        sink.send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.to_owned().into(),
        }))),
    )
    .await;
}

async fn send_error_and_close(
    sink: &mut SplitSink<WebSocket, Message>,
    error_code: &str,
    message: &str,
    close_code: u16,
    close_reason: &str,
) {
    let _ = send_json(
        sink,
        &ServerErrorFrame {
            message_type: "error",
            code: error_code,
            message,
        },
    )
    .await;
    send_close(sink, close_code, close_reason).await;
}

async fn send_sync_frame(
    sink: &mut SplitSink<WebSocket, Message>,
    sync: &RealtimeSyncResponse,
) -> Result<(), ()> {
    send_json(
        sink,
        &ServerSyncFrame {
            message_type: "sync",
            events: &sync.events,
            high_watermark: sync.high_watermark,
            has_more: sync.has_more,
            resync_required: sync.resync_required,
        },
    )
    .await
}

fn cursor_from_u64(value: u64) -> Result<i64, ()> {
    i64::try_from(value).map_err(|_| ())
}

fn classify_text_message(text: String) -> Result<StaffClientMessage, &'static str> {
    if text.len() > MAX_CLIENT_MESSAGE_BYTES {
        return Err("message_too_large");
    }
    serde_json::from_str::<StaffClientMessage>(&text).map_err(|_| "invalid_message")
}

async fn staff_handshake(
    stream: &mut SplitStream<WebSocket>,
    sink: &mut SplitSink<WebSocket, Message>,
    deadline: Instant,
) -> Result<(StaffClientMessage, Instant), ()> {
    loop {
        let now = Instant::now();
        if now >= deadline {
            send_close(sink, 4408, "handshake_timeout").await;
            return Err(());
        }
        let remaining = deadline.saturating_duration_since(now);
        let incoming = match timeout(remaining, stream.next()).await {
            Err(_) => {
                send_close(sink, 4408, "handshake_timeout").await;
                return Err(());
            }
            Ok(None) | Ok(Some(Err(_))) => return Err(()),
            Ok(Some(Ok(message))) => message,
        };
        match incoming {
            Message::Text(text) => {
                let message = match classify_text_message(text.as_str().to_owned()) {
                    Ok(message) => message,
                    Err(code) => {
                        let (close_code, reason) = if code == "message_too_large" {
                            (1009, "message_too_large")
                        } else {
                            (1008, "invalid_message")
                        };
                        send_error_and_close(
                            sink,
                            code,
                            "WebSocket message is invalid",
                            close_code,
                            reason,
                        )
                        .await;
                        return Err(());
                    }
                };
                if !matches!(&message, StaffClientMessage::Subscribe { .. }) {
                    send_error_and_close(
                        sink,
                        "subscribe_required",
                        "The first staff message must be subscribe",
                        1008,
                        "subscribe_required",
                    )
                    .await;
                    return Err(());
                }
                return Ok((message, Instant::now()));
            }
            Message::Binary(_) => {
                send_close(sink, 1003, "binary_not_supported").await;
                return Err(());
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => return Err(()),
        }
    }
}

enum ScopeValidation {
    Valid,
    Invalid,
    Unavailable,
}

async fn validate_scopes_for_actor(
    state: &AppState,
    context: &AuthContext,
    scopes: Option<&ClientScopes>,
) -> ScopeValidation {
    let Some(scopes) = scopes else {
        return ScopeValidation::Valid;
    };
    if scopes.validate().is_err() {
        return ScopeValidation::Invalid;
    }
    if scopes.client_business_ids.is_empty()
        && scopes.team_ids.is_empty()
        && scopes.conversation_ids.is_empty()
    {
        return ScopeValidation::Valid;
    }

    let Ok(mut transaction) =
        begin_user_transaction(&state.database, context.user_account_id).await
    else {
        tracing::warn!("staff realtime scope validation could not open a transaction");
        return ScopeValidation::Unavailable;
    };

    let checks = [
        (
            "SELECT COALESCE(bool_and(app_can_read_client_business(scope.ids)), TRUE)
             FROM unnest($1::uuid[]) AS scope(ids)",
            scopes.client_business_ids.as_slice(),
        ),
        (
            "SELECT COALESCE(bool_and(app_can_read_team(scope.ids)), TRUE)
             FROM unnest($1::uuid[]) AS scope(ids)",
            scopes.team_ids.as_slice(),
        ),
        (
            "SELECT COALESCE(bool_and(app_can_read_conversation(scope.ids)), TRUE)
             FROM unnest($1::uuid[]) AS scope(ids)",
            scopes.conversation_ids.as_slice(),
        ),
    ];
    for (sql, ids) in checks {
        if ids.is_empty() {
            continue;
        }
        match sqlx::query_scalar::<_, bool>(sql)
            .bind(ids)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {}
            Ok(false) => return ScopeValidation::Invalid,
            Err(error) => {
                tracing::warn!(error = %error, "staff realtime scope validation failed");
                return ScopeValidation::Unavailable;
            }
        }
    }
    if transaction.commit().await.is_err() {
        tracing::warn!("staff realtime scope validation could not commit");
        return ScopeValidation::Unavailable;
    }
    ScopeValidation::Valid
}

async fn staff_authorization_key_matches(
    state: &AppState,
    actor: &ActorContext,
    expected_authorization_key: &str,
) -> Option<bool> {
    match load_staff_authorization_key(&state.database, actor.membership_id).await {
        Ok(Some(current)) => Some(current == expected_authorization_key),
        Ok(None) => Some(false),
        Err(error) => {
            tracing::warn!(error = %error, "staff realtime authorization revalidation failed");
            None
        }
    }
}

struct StaffSyncContext<'a> {
    state: &'a AppState,
    context: &'a AuthContext,
    actor: &'a ActorContext,
    expected_authorization_key: &'a str,
}

async fn apply_staff_sync(
    sync_context: &StaffSyncContext<'_>,
    sink: &mut SplitSink<WebSocket, Message>,
    cursor: Option<i64>,
    last_pushed: &mut Option<i64>,
    resync_pending: &mut bool,
) -> LiveAction {
    match staff_authorization_key_matches(
        sync_context.state,
        sync_context.actor,
        sync_context.expected_authorization_key,
    )
    .await
    {
        Some(true) => {}
        Some(false) => return LiveAction::Close(4403, "authorization_changed"),
        None => return LiveAction::Close(1011, "authorization_unavailable"),
    }
    match load_staff_sync(
        &sync_context.state.database,
        sync_context.context.user_account_id,
        sync_context.actor.membership_id,
        cursor,
        default_reconcile_limit(),
    )
    .await
    {
        Ok(sync) => {
            if send_sync_frame(sink, &sync).await.is_err() {
                return LiveAction::Close(1011, "send_failed");
            }
            if sync.resync_required {
                *resync_pending = true;
                *last_pushed = None;
            } else {
                *resync_pending = false;
                *last_pushed = sync.events.last().map(|event| event.sequence).or(cursor);
            }
            LiveAction::Continue
        }
        Err(error) => {
            if error.status == StatusCode::UNAUTHORIZED || error.status == StatusCode::FORBIDDEN {
                LiveAction::Close(4401, "session_or_membership_invalid")
            } else {
                tracing::warn!(error = %error.code, "staff realtime sync failed");
                LiveAction::Continue
            }
        }
    }
}

async fn push_staff_live(
    state: &AppState,
    context: &AuthContext,
    actor: &ActorContext,
    expected_authorization_key: &str,
    sink: &mut SplitSink<WebSocket, Message>,
    last_pushed: &mut Option<i64>,
    resync_pending: &mut bool,
) -> LiveAction {
    let Some(mut after) = *last_pushed else {
        return LiveAction::Continue;
    };
    for _ in 0..10 {
        match staff_authorization_key_matches(state, actor, expected_authorization_key).await {
            Some(true) => {}
            Some(false) => return LiveAction::Close(4403, "authorization_changed"),
            None => return LiveAction::Close(1011, "authorization_unavailable"),
        }
        match load_staff_sync(
            &state.database,
            context.user_account_id,
            actor.membership_id,
            Some(after),
            default_reconcile_limit(),
        )
        .await
        {
            Ok(sync) => {
                if sync.events.is_empty() && !sync.resync_required {
                    return LiveAction::Continue;
                }
                if send_sync_frame(sink, &sync).await.is_err() {
                    return LiveAction::Close(1011, "send_failed");
                }
                if sync.resync_required {
                    *resync_pending = true;
                    *last_pushed = None;
                    return LiveAction::Continue;
                }
                if sync.events.is_empty() {
                    return LiveAction::Continue;
                }
                let Some(last) = sync.events.last() else {
                    return LiveAction::Continue;
                };
                after = last.sequence;
                *last_pushed = Some(after);
                if !sync.has_more {
                    return LiveAction::Continue;
                }
            }
            Err(error) => {
                if error.status == StatusCode::UNAUTHORIZED || error.status == StatusCode::FORBIDDEN
                {
                    return LiveAction::Close(4401, "session_or_membership_invalid");
                }
                tracing::warn!(error = %error.code, "staff realtime catch-up failed");
                return LiveAction::Continue;
            }
        }
    }
    LiveAction::Continue
}

async fn run_staff_socket(
    state: AppState,
    context: AuthContext,
    actor: ActorContext,
    guard: RealtimeConnectionGuard,
    socket: WebSocket,
) {
    let config = state.realtime.config.clone();
    let (mut sink, mut stream) = socket.split();
    let expected_authorization_key =
        match load_staff_authorization_key(&state.database, actor.membership_id).await {
            Ok(Some(key)) => key,
            Ok(None) => {
                send_close(&mut sink, 4403, "authorization_changed").await;
                return;
            }
            Err(error) => {
                tracing::warn!(error = %error, "staff realtime authorization lookup failed");
                send_close(&mut sink, 1011, "authorization_unavailable").await;
                return;
            }
        };
    let handshake_deadline = Instant::now() + config.handshake_timeout;
    let (first_message, mut last_activity) =
        match staff_handshake(&mut stream, &mut sink, handshake_deadline).await {
            Ok(value) => value,
            Err(()) => return,
        };

    let mut last_pushed: Option<i64> = None;
    let mut resync_pending = true;
    let mut acked_sequence: Option<i64> = None;

    let initial_cursor = match first_message {
        StaffClientMessage::Subscribe { cursor, scopes } => {
            match validate_scopes_for_actor(&state, &context, scopes.as_ref()).await {
                ScopeValidation::Valid => {}
                ScopeValidation::Invalid => {
                    send_error_and_close(
                        &mut sink,
                        "invalid_scope_hints",
                        "Scope hints include an unauthorized or invalid resource",
                        1008,
                        "invalid_scope_hints",
                    )
                    .await;
                    return;
                }
                ScopeValidation::Unavailable => {
                    send_close(&mut sink, 1011, "state_unavailable").await;
                    return;
                }
            }
            match cursor.map(cursor_from_u64).transpose() {
                Ok(cursor) => cursor,
                Err(()) => {
                    send_error_and_close(
                        &mut sink,
                        "invalid_cursor",
                        "Cursor is out of range",
                        1008,
                        "invalid_cursor",
                    )
                    .await;
                    return;
                }
            }
        }
        _ => unreachable!("staff_handshake enforces subscribe first"),
    };

    let sync_context = StaffSyncContext {
        state: &state,
        context: &context,
        actor: &actor,
        expected_authorization_key: &expected_authorization_key,
    };

    let (wake_tx, mut wake_rx) = mpsc::channel::<()>(1);
    let (wake_task, wake_ready) = start_wake_listener(
        state.cache.clone(),
        staff_wake_channel(actor.membership_id),
        wake_tx,
    );
    // The gateway subscribes before replay begins. If Redis is unavailable,
    // don't block the handshake for long; durable cursor reconciliation and the
    // listener's reconnect loop both recover without loss.
    let _ = timeout(Duration::from_millis(500), wake_ready).await;

    match apply_staff_sync(
        &sync_context,
        &mut sink,
        initial_cursor,
        &mut last_pushed,
        &mut resync_pending,
    )
    .await
    {
        LiveAction::Continue => {}
        LiveAction::Close(code, reason) => {
            wake_task.abort();
            send_close(&mut sink, code, reason).await;
            return;
        }
    }

    let heartbeat_duration = config.heartbeat_interval.max(Duration::from_millis(5));
    let reconcile_duration = config.reconcile_interval.max(Duration::from_millis(5));
    let mut heartbeat = interval_at(TokioInstant::now() + heartbeat_duration, heartbeat_duration);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut reconcile = interval_at(TokioInstant::now() + reconcile_duration, reconcile_duration);
    reconcile.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let idle_duration = Duration::from_millis(
        u64::try_from(config.idle_timeout.as_millis())
            .unwrap_or(1_000)
            .clamp(20, 1_000),
    );
    let mut idle_tick = interval_at(TokioInstant::now() + idle_duration, idle_duration);
    idle_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let idle_seconds = i32::try_from(state.security.session_idle_timeout_seconds).unwrap_or(90);

    loop {
        tokio::select! {
            incoming = stream.next() => {
                let Some(Ok(message)) = incoming else {
                    break;
                };
                match message {
                    Message::Text(text) => {
                        last_activity = Instant::now();
                        if text.len() > MAX_CLIENT_MESSAGE_BYTES {
                            send_error_and_close(
                                &mut sink,
                                "message_too_large",
                                "WebSocket message exceeds the allowed size",
                                1009,
                                "message_too_large",
                            )
                            .await;
                            break;
                        }
                        let parsed = serde_json::from_str::<StaffClientMessage>(text.as_str());
                        let Ok(message) = parsed else {
                            send_error_and_close(
                                &mut sink,
                                "invalid_message",
                                "WebSocket message is invalid",
                                1008,
                                "invalid_message",
                            )
                            .await;
                            break;
                        };
                        match message {
                            StaffClientMessage::Subscribe { cursor, scopes } => {
                                match validate_scopes_for_actor(
                                    &state,
                                    &context,
                                    scopes.as_ref(),
                                )
                                .await
                                {
                                    ScopeValidation::Valid => {}
                                    ScopeValidation::Invalid => {
                                        send_error_and_close(
                                            &mut sink,
                                            "invalid_scope_hints",
                                            "Scope hints include an unauthorized or invalid resource",
                                            1008,
                                            "invalid_scope_hints",
                                        )
                                        .await;
                                        break;
                                    }
                                    ScopeValidation::Unavailable => {
                                        send_close(&mut sink, 1011, "state_unavailable").await;
                                        break;
                                    }
                                }
                                let cursor = match cursor.map(cursor_from_u64).transpose() {
                                    Ok(cursor) => cursor,
                                    Err(()) => {
                                        send_error_and_close(
                                            &mut sink,
                                            "invalid_cursor",
                                            "Cursor is out of range",
                                            1008,
                                            "invalid_cursor",
                                        )
                                        .await;
                                        break;
                                    }
                                };
                                match apply_staff_sync(
                                    &sync_context,
                                    &mut sink,
                                    cursor,
                                    &mut last_pushed,
                                    &mut resync_pending,
                                )
                                .await
                                {
                                    LiveAction::Continue => {}
                                    LiveAction::Close(code, reason) => {
                                        send_close(&mut sink, code, reason).await;
                                        break;
                                    }
                                }
                            }
                            StaffClientMessage::Sync { cursor } => {
                                let cursor = match cursor_from_u64(cursor) {
                                    Ok(cursor) => cursor,
                                    Err(()) => {
                                        send_error_and_close(
                                            &mut sink,
                                            "invalid_cursor",
                                            "Cursor is out of range",
                                            1008,
                                            "invalid_cursor",
                                        )
                                        .await;
                                        break;
                                    }
                                };
                                match apply_staff_sync(
                                    &sync_context,
                                    &mut sink,
                                    Some(cursor),
                                    &mut last_pushed,
                                    &mut resync_pending,
                                )
                                .await
                                {
                                    LiveAction::Continue => {}
                                    LiveAction::Close(code, reason) => {
                                        send_close(&mut sink, code, reason).await;
                                        break;
                                    }
                                }
                            }
                            StaffClientMessage::Ack { cursor } => {
                                let Ok(cursor) = cursor_from_u64(cursor) else {
                                    send_error_and_close(
                                        &mut sink,
                                        "invalid_cursor",
                                        "Cursor is out of range",
                                        1008,
                                        "invalid_cursor",
                                    )
                                    .await;
                                    break;
                                };
                                if cursor < 0
                                    || last_pushed.is_some_and(|pushed| cursor > pushed)
                                {
                                    send_error_and_close(
                                        &mut sink,
                                        "invalid_ack",
                                        "Acknowledgement cannot exceed delivered events",
                                        1008,
                                        "invalid_ack",
                                    )
                                    .await;
                                    break;
                                }
                                acked_sequence = Some(
                                    acked_sequence.unwrap_or(-1).max(cursor),
                                );
                            }
                        }
                    }
                    Message::Binary(_) => {
                        send_close(&mut sink, 1003, "binary_not_supported").await;
                        break;
                    }
                    Message::Ping(_) | Message::Pong(_) => {
                        last_activity = Instant::now();
                    }
                    Message::Close(_) => break,
                }
            }
            wake = wake_rx.recv() => {
                if wake.is_none() {
                    // Keep the connection alive; the wake listener is re-created
                    // on reconnect. Periodic reconciliation still runs.
                    continue;
                }
                if !resync_pending {
                    match push_staff_live(
                        &state,
                        &context,
                        &actor,
                        &expected_authorization_key,
                        &mut sink,
                        &mut last_pushed,
                        &mut resync_pending,
                    )
                    .await
                    {
                        LiveAction::Continue => {}
                        LiveAction::Close(code, reason) => {
                            send_close(&mut sink, code, reason).await;
                            break;
                        }
                    }
                }
            }
            _ = heartbeat.tick() => {
                let ping = timeout(
                    SEND_TIMEOUT,
                    sink.send(Message::Ping(Vec::new().into())),
                )
                .await;
                match ping {
                    Ok(Ok(())) => {}
                    _ => {
                        send_close(&mut sink, 1011, "heartbeat_failed").await;
                        break;
                    }
                }
            }
            _ = reconcile.tick() => {
                let revalidation = revalidate_staff_session(
                    &state.database,
                    &context.token_hash,
                    idle_seconds,
                )
                .await;
                match revalidation {
                    Ok(Some(identity))
                        if staff_identity_matches(&identity, &context, &actor) => {}
                    Ok(Some(_)) => {
                        send_close(&mut sink, 4403, "authorization_changed").await;
                        break;
                    }
                    Ok(None) => {
                        send_close(&mut sink, 4401, "session_or_membership_invalid").await;
                        break;
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "staff realtime session revalidation failed");
                        send_close(&mut sink, 1011, "authorization_unavailable").await;
                        break;
                    }
                }
                match staff_authorization_key_matches(
                    &state,
                    &actor,
                    &expected_authorization_key,
                )
                .await
                {
                    Some(true) => {}
                    Some(false) => {
                        send_close(&mut sink, 4403, "authorization_changed").await;
                        break;
                    }
                    None => {
                        send_close(&mut sink, 1011, "authorization_unavailable").await;
                        break;
                    }
                }
                if !resync_pending {
                    match push_staff_live(
                        &state,
                        &context,
                        &actor,
                        &expected_authorization_key,
                        &mut sink,
                        &mut last_pushed,
                        &mut resync_pending,
                    )
                    .await
                    {
                        LiveAction::Continue => {}
                        LiveAction::Close(code, reason) => {
                            send_close(&mut sink, code, reason).await;
                            break;
                        }
                    }
                }
            }
            _ = idle_tick.tick() => {
                if last_activity.elapsed() >= config.idle_timeout {
                    send_close(&mut sink, 4000, "idle_timeout").await;
                    break;
                }
            }
        }
    }

    wake_task.abort();
    drop(guard);
    let _ = acked_sequence;
}

fn staff_identity_matches(
    identity: &StaffSessionIdentity,
    context: &AuthContext,
    actor: &ActorContext,
) -> bool {
    identity.session_id == context.session_id
        && identity.user_account_id == context.user_account_id
        && identity.membership_id == actor.membership_id
        && identity.organization_id == actor.organization_id
        && identity.role == actor.role.as_str()
}

fn staff_ws_upgrade(
    state: AppState,
    context: AuthContext,
    actor: ActorContext,
    guard: RealtimeConnectionGuard,
    websocket: WebSocketUpgrade,
) -> Response {
    let websocket = websocket
        .max_message_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .max_frame_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .write_buffer_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .max_write_buffer_size(MAX_WS_TRANSPORT_FRAME_BYTES * 2);
    websocket.on_upgrade(move |socket| async move {
        run_staff_socket(state, context, actor, guard, socket).await;
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/realtime/ws",
    tag = "realtime",
    security(("cookieAuth" = [])),
    responses(
        (status = 101, description = "Authenticated staff WebSocket; Origin allowlist, cookie session, cursor replay, and periodic revalidation required"),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin or membership rejected", body = crate::error::ErrorResponse),
        (status = 429, description = "Connection limit reached", body = crate::error::ErrorResponse)
    )
)]
pub async fn staff_realtime_ws(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    require_ws_origin(&state, &headers)?;

    let mut transaction = begin_user_transaction(&state.database, context.user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, context.user_account_id).await?;
    actor.authorize(Permission::ViewWorkspace)?;
    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    let guard = state
        .realtime
        .try_acquire(
            actor.membership_id,
            state.realtime.config.max_connections_per_membership,
        )
        .ok_or_else(|| ApiError::rate_limited(5))?;

    Ok(staff_ws_upgrade(state, context, actor, guard, websocket))
}

#[derive(Debug, FromRow)]
struct VisitorStateRow {
    conversation_id: Option<Uuid>,
    latest_message_id: Option<Uuid>,
}

async fn load_visitor_state(
    state: &AppState,
    visitor_id: Uuid,
    channel_connection_id: Uuid,
) -> Result<Option<VisitorStateRow>, sqlx::Error> {
    sqlx::query_as::<_, VisitorStateRow>(
        "SELECT conversation_id, latest_message_id
         FROM website_chat_visitor_realtime_state($1, $2)",
    )
    .bind(visitor_id)
    .bind(channel_connection_id)
    .fetch_optional(&state.database)
    .await
}

async fn send_visitor_event(
    sink: &mut SplitSink<WebSocket, Message>,
    conversation_id: Uuid,
    message_id: Uuid,
) -> Result<(), ()> {
    let frame = WebsiteChatRealtimeEventResponse {
        conversation_id,
        message_id,
    };
    send_json(sink, &frame).await
}

async fn ensure_visitor_wake_listener(
    state: &AppState,
    conversation_id: Option<Uuid>,
    current_conversation: &mut Option<Uuid>,
    wake_task: &mut Option<JoinHandle<()>>,
    wake_tx: &mpsc::Sender<()>,
) {
    if *current_conversation == conversation_id {
        return;
    }
    if let Some(task) = wake_task.take() {
        task.abort();
    }
    *current_conversation = conversation_id;
    if let Some(conversation_id) = conversation_id {
        let (task, ready) = start_wake_listener(
            state.cache.clone(),
            visitor_wake_channel(conversation_id),
            wake_tx.clone(),
        );
        *wake_task = Some(task);
        let _ = timeout(Duration::from_millis(500), ready).await;
    }
}

struct VisitorScope<'a> {
    state: &'a AppState,
    visitor_id: Uuid,
    channel_connection_id: Uuid,
}

async fn evaluate_visitor_state(
    scope: &VisitorScope<'_>,
    sink: &mut SplitSink<WebSocket, Message>,
    last_sent_message_id: &mut Option<Uuid>,
    had_conversation: &mut bool,
    current_conversation: &mut Option<Uuid>,
    wake_task: &mut Option<JoinHandle<()>>,
    wake_tx: &mpsc::Sender<()>,
) -> LiveAction {
    let row = match load_visitor_state(scope.state, scope.visitor_id, scope.channel_connection_id)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return LiveAction::Close(4401, "visitor_session_invalid"),
        Err(error) => {
            tracing::warn!(error = %error, "visitor realtime state lookup failed");
            return LiveAction::Close(1011, "state_unavailable");
        }
    };

    if row.conversation_id.is_none() && *had_conversation {
        return LiveAction::Close(4409, "conversation_resolved");
    }
    if row.conversation_id.is_some() {
        *had_conversation = true;
    }
    ensure_visitor_wake_listener(
        scope.state,
        row.conversation_id,
        current_conversation,
        wake_task,
        wake_tx,
    )
    .await;

    if let (Some(conversation_id), Some(message_id)) = (row.conversation_id, row.latest_message_id)
        && Some(message_id) != *last_sent_message_id
    {
        if send_visitor_event(sink, conversation_id, message_id)
            .await
            .is_err()
        {
            return LiveAction::Close(1011, "send_failed");
        }
        *last_sent_message_id = Some(message_id);
    }
    LiveAction::Continue
}

async fn visitor_handshake(
    stream: &mut SplitStream<WebSocket>,
    sink: &mut SplitSink<WebSocket, Message>,
    deadline: Instant,
) -> Result<(Option<Uuid>, Instant), ()> {
    loop {
        let now = Instant::now();
        if now >= deadline {
            send_close(sink, 4408, "handshake_timeout").await;
            return Err(());
        }
        let remaining = deadline.saturating_duration_since(now);
        let incoming = match timeout(remaining, stream.next()).await {
            Err(_) => {
                send_close(sink, 4408, "handshake_timeout").await;
                return Err(());
            }
            Ok(None) | Ok(Some(Err(_))) => return Err(()),
            Ok(Some(Ok(message))) => message,
        };
        match incoming {
            Message::Text(text) => {
                if text.len() > MAX_CLIENT_MESSAGE_BYTES {
                    send_close(sink, 1009, "message_too_large").await;
                    return Err(());
                }
                let parsed = serde_json::from_str::<VisitorClientMessage>(text.as_str());
                let Ok(VisitorClientMessage::Subscribe { after_message_id }) = parsed else {
                    send_error_and_close(
                        sink,
                        "subscribe_required",
                        "The first visitor message must be subscribe",
                        1008,
                        "subscribe_required",
                    )
                    .await;
                    return Err(());
                };
                return Ok((after_message_id, Instant::now()));
            }
            Message::Binary(_) => {
                send_close(sink, 1003, "binary_not_supported").await;
                return Err(());
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => return Err(()),
        }
    }
}

async fn run_visitor_socket(
    state: AppState,
    visitor_id: Uuid,
    channel_connection_id: Uuid,
    guard: RealtimeConnectionGuard,
    socket: WebSocket,
) {
    let config = state.realtime.config.clone();
    let (mut sink, mut stream) = socket.split();
    let handshake_deadline = Instant::now() + config.handshake_timeout;
    let (after_message_id, mut last_activity) =
        match visitor_handshake(&mut stream, &mut sink, handshake_deadline).await {
            Ok(value) => value,
            Err(()) => return,
        };

    let mut last_sent_message_id = after_message_id;
    let mut had_conversation = false;
    let mut current_conversation = None;
    let (wake_tx, mut wake_rx) = mpsc::channel::<()>(1);
    let mut wake_task: Option<JoinHandle<()>> = None;
    let visitor_scope = VisitorScope {
        state: &state,
        visitor_id,
        channel_connection_id,
    };

    match evaluate_visitor_state(
        &visitor_scope,
        &mut sink,
        &mut last_sent_message_id,
        &mut had_conversation,
        &mut current_conversation,
        &mut wake_task,
        &wake_tx,
    )
    .await
    {
        LiveAction::Continue => {}
        LiveAction::Close(code, reason) => {
            if let Some(task) = wake_task.take() {
                task.abort();
            }
            send_close(&mut sink, code, reason).await;
            return;
        }
    }

    let heartbeat_duration = config.heartbeat_interval.max(Duration::from_millis(5));
    let reconcile_duration = config.reconcile_interval.max(Duration::from_millis(5));
    let mut heartbeat = interval_at(TokioInstant::now() + heartbeat_duration, heartbeat_duration);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut reconcile = interval_at(TokioInstant::now() + reconcile_duration, reconcile_duration);
    reconcile.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let idle_duration = Duration::from_millis(
        u64::try_from(config.idle_timeout.as_millis())
            .unwrap_or(1_000)
            .clamp(20, 1_000),
    );
    let mut idle_tick = interval_at(TokioInstant::now() + idle_duration, idle_duration);
    idle_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            incoming = stream.next() => {
                let Some(Ok(message)) = incoming else {
                    break;
                };
                match message {
                    Message::Text(_) => {
                        // The visitor protocol only accepts the initial
                        // subscribe; later client frames are rejected so a
                        // Visitor cannot inject scope hints or unbounded data.
                        send_error_and_close(
                            &mut sink,
                            "unexpected_message",
                            "Visitor realtime subscriptions are single-use per connection",
                            1008,
                            "unexpected_message",
                        )
                        .await;
                        break;
                    }
                    Message::Binary(_) => {
                        send_close(&mut sink, 1003, "binary_not_supported").await;
                        break;
                    }
                    Message::Ping(_) | Message::Pong(_) => {
                        last_activity = Instant::now();
                    }
                    Message::Close(_) => break,
                }
            }
            wake = wake_rx.recv() => {
                if wake.is_none() {
                    continue;
                }
                match evaluate_visitor_state(
                    &visitor_scope,
                    &mut sink,
                    &mut last_sent_message_id,
                    &mut had_conversation,
                    &mut current_conversation,
                    &mut wake_task,
                    &wake_tx,
                )
                .await
                {
                    LiveAction::Continue => {}
                    LiveAction::Close(code, reason) => {
                        send_close(&mut sink, code, reason).await;
                        break;
                    }
                }
            }
            _ = reconcile.tick() => {
                match evaluate_visitor_state(
                    &visitor_scope,
                    &mut sink,
                    &mut last_sent_message_id,
                    &mut had_conversation,
                    &mut current_conversation,
                    &mut wake_task,
                    &wake_tx,
                )
                .await
                {
                    LiveAction::Continue => {}
                    LiveAction::Close(code, reason) => {
                        send_close(&mut sink, code, reason).await;
                        break;
                    }
                }
            }
            _ = heartbeat.tick() => {
                let ping = timeout(
                    SEND_TIMEOUT,
                    sink.send(Message::Ping(Vec::new().into())),
                )
                .await;
                match ping {
                    Ok(Ok(())) => {}
                    _ => {
                        send_close(&mut sink, 1011, "heartbeat_failed").await;
                        break;
                    }
                }
            }
            _ = idle_tick.tick() => {
                if last_activity.elapsed() >= config.idle_timeout {
                    send_close(&mut sink, 4000, "idle_timeout").await;
                    break;
                }
            }
        }
    }

    if let Some(task) = wake_task.take() {
        task.abort();
    }
    drop(guard);
}

#[utoipa::path(
    get,
    path = "/api/v1/public/website-chat/realtime",
    tag = "public-website-chat",
    params(
        ("ticket" = String, Query, description = "Short-lived single-use Visitor WebSocket ticket")
    ),
    responses(
        (status = 101, description = "Visitor-scoped Website Chat WebSocket; ticket is consumed once and carries only conversation/message identifiers"),
        (status = 401, description = "Invalid, used, or expired Visitor realtime ticket", body = crate::error::ErrorResponse),
        (status = 403, description = "Origin rejected", body = crate::error::ErrorResponse),
        (status = 429, description = "Connection limit reached", body = crate::error::ErrorResponse)
    )
)]
pub async fn visitor_realtime_ws(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let request_origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(ApiError::origin_rejected)?
        .to_owned();

    let ticket = query.get("ticket").map(String::as_str).unwrap_or_default();
    if ticket.len() != 43
        || !ticket
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "visitor_session_invalid",
            "The visitor session is invalid or expired",
        ));
    }
    let ticket_hash = sha256_base64(ticket);
    let consumed: Option<(Uuid, Uuid, Uuid, Uuid, String, Uuid)> = sqlx::query_as(
        "SELECT channel_connection_id, organization_id, client_business_id,
                visitor_id, host_origin, public_id
         FROM website_chat_consume_realtime_ticket($1)",
    )
    .bind(&ticket_hash)
    .fetch_optional(&state.database)
    .await
    .map_err(|error| {
        if let sqlx::Error::Database(database_error) = &error
            && database_error.message().contains("visitor_session_invalid")
        {
            return ApiError::new(
                StatusCode::UNAUTHORIZED,
                "visitor_session_invalid",
                "The visitor session is invalid or expired",
            );
        }
        ApiError::internal()
    })?;
    let Some((
        channel_connection_id,
        _organization_id,
        _client_business_id,
        visitor_id,
        host_origin,
        _public_id,
    )) = consumed
    else {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "visitor_session_invalid",
            "The visitor session is invalid or expired",
        ));
    };
    if request_origin != host_origin {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            "The request Origin is not allowed for this Visitor session",
        ));
    }

    let guard = state
        .realtime
        .try_acquire(
            visitor_id,
            state.realtime.config.max_visitor_connections_per_visitor,
        )
        .ok_or_else(|| ApiError::rate_limited(5))?;

    let websocket = websocket
        .max_message_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .max_frame_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .write_buffer_size(MAX_WS_TRANSPORT_FRAME_BYTES)
        .max_write_buffer_size(MAX_WS_TRANSPORT_FRAME_BYTES * 2);
    Ok(websocket.on_upgrade(move |socket| async move {
        run_visitor_socket(state, visitor_id, channel_connection_id, guard, socket).await;
    }))
}
