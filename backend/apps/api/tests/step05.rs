mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::{SinkExt, StreamExt};
use omicx_api::authorization::Permission;
use omicx_api::realtime::{RealtimeConfig, RealtimeRetentionStats, run_realtime_maintenance};
use serde_json::{Value, json};
use support::{
    ALLOWED_ORIGIN, TestApp, build_test_router_with_realtime, login, register_and_verify,
    response_json_with_status, security_config, unique_email, unreachable_cache,
};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::Message;
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-Battery-42!";
const HOST_HEADER: &str = "x-omicx-host-origin";
const TOKEN_HEADER: &str = "x-omicx-visitor-token";
const HOST_ORIGIN: &str = "https://shop.example.test";

struct Workspace {
    app: TestApp,
    owner_cookie: String,
    organization_id: Uuid,
    client_business_id: Uuid,
    team_id: Uuid,
}

async fn workspace() -> Workspace {
    let app = TestApp::new().await;
    let owner_email = unique_email("step05-owner");
    register_and_verify(&app, &owner_email, PASSWORD).await;
    let (owner_cookie, _) = login(&app, &owner_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Step 05 Test BPO" })),
            Some(&owner_cookie),
        )
        .await;
    let organization = response_json_with_status(response, StatusCode::CREATED).await;
    let organization_id = uuid(&organization["organization"]["id"]);
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Step 05 Client" })),
            Some(&owner_cookie),
        )
        .await;
    let client = response_json_with_status(response, StatusCode::CREATED).await;
    let client_business_id = uuid(&client["id"]);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            Some(json!({ "name": "Support Team" })),
            Some(&owner_cookie),
        )
        .await;
    let team = response_json_with_status(response, StatusCode::CREATED).await;
    let team_id = uuid(&team["id"]);
    Workspace {
        app,
        owner_cookie,
        organization_id,
        client_business_id,
        team_id,
    }
}

fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().expect("expected UUID string")).expect("valid UUID")
}

async fn invite_support(workspace: &Workspace, team_id: Uuid) -> (Uuid, String, String) {
    let app = &workspace.app;
    let email = unique_email("step05-agent");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": email,
                "role": "support_agent",
                "team_ids": [team_id]
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    app.deliver_outbox_for(&email).await;
    let token = app
        .email
        .take_messages()
        .await
        .into_iter()
        .find(|message| message.to.eq_ignore_ascii_case(&email))
        .expect("invitation email")
        .token;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token, "new_password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let (cookie, _) = login(app, &email, PASSWORD).await;
    let response = app
        .api_json(Method::GET, "/api/v1/me", None, Some(&cookie))
        .await;
    let me = response_json_with_status(response, StatusCode::OK).await;
    (uuid(&me["membership"]["id"]), cookie, email)
}

struct WebsiteFixture {
    public_id: Uuid,
    support_membership_id: Uuid,
    support_cookie: String,
    support_email: String,
}

async fn activate_website_chat(workspace: &Workspace, host_origin: &'static str) -> WebsiteFixture {
    let app = &workspace.app;
    let (support_membership_id, support_cookie, support_email) =
        invite_support(workspace, workspace.team_id).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/channels",
            Some(json!({
                "client_business_id": workspace.client_business_id,
                "channel_type": "website_chat",
                "display_name": "Website Chat",
                "default_team_id": workspace.team_id
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let channel = response_json_with_status(response, StatusCode::CREATED).await;
    let channel_id = uuid(&channel["id"]);
    let response = app
        .api_json(
            Method::PUT,
            &format!("/api/v1/channels/{channel_id}/website-chat"),
            Some(json!({
                "widget_display_name": "OMICX Support",
                "primary_color": "#2457C5",
                "welcome_message": "Hello! How can we help?",
                "allowed_origins": [host_origin]
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let channel = response_json_with_status(response, StatusCode::OK).await;
    let public_id = uuid(&channel["public_id"]);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{channel_id}/verification"),
            Some(json!({})),
            Some(&workspace.owner_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;

    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/session"),
        Some(json!({})),
        host_origin,
        None,
    )
    .await;
    let session = response_json_with_status(response, StatusCode::OK).await;
    let token = session["visitor_token"]
        .as_str()
        .expect("visitor token")
        .to_owned();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/messages"),
        Some(json!({ "body": "Activation test message" })),
        host_origin,
        Some(&token),
    )
    .await;
    let sent = response_json_with_status(response, StatusCode::CREATED).await;
    let conversation_id = uuid(&sent["conversation_id"]);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Agent reply in activation test" })),
            Some(&support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::CREATED).await;
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "resolved" })),
            Some(&support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/channels/{channel_id}"),
            None,
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let channel = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(channel["lifecycle_state"], "active");
    WebsiteFixture {
        public_id,
        support_membership_id,
        support_cookie,
        support_email,
    }
}

async fn public_request(
    app: &TestApp,
    method: Method,
    uri: &str,
    body: Option<Value>,
    host_origin: &str,
    visitor_token: Option<&str>,
) -> axum::response::Response {
    let mut headers = vec![(HOST_HEADER, host_origin)];
    if let Some(token) = visitor_token {
        headers.push((TOKEN_HEADER, token));
    }
    app.request_with_headers(method, uri, body, None, None, &headers)
        .await
}

async fn new_visitor(app: &TestApp, public_id: Uuid, host_origin: &str) -> String {
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/session"),
        Some(json!({})),
        host_origin,
        None,
    )
    .await;
    let session = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(session["is_test"], false);
    session["visitor_token"]
        .as_str()
        .expect("visitor token")
        .to_owned()
}

async fn visitor_send(
    app: &TestApp,
    public_id: Uuid,
    host_origin: &str,
    token: &str,
    body: &str,
) -> (Uuid, Uuid) {
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/messages"),
        Some(json!({ "body": body })),
        host_origin,
        Some(token),
    )
    .await;
    let sent = response_json_with_status(response, StatusCode::CREATED).await;
    (uuid(&sent["conversation_id"]), uuid(&sent["message"]["id"]))
}

async fn issue_ticket(app: &TestApp, public_id: Uuid, host_origin: &str, token: &str) -> String {
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/realtime-ticket"),
        None,
        host_origin,
        Some(token),
    )
    .await;
    let ticket = response_json_with_status(response, StatusCode::OK).await;
    let value = ticket["ticket"].as_str().expect("ticket").to_owned();
    assert_eq!(value.len(), 43);
    assert!(ticket["expires_at"].is_string());
    value
}

fn fast_realtime_config() -> RealtimeConfig {
    RealtimeConfig {
        heartbeat_interval: Duration::from_secs(3),
        idle_timeout: Duration::from_secs(5),
        reconcile_interval: Duration::from_millis(120),
        handshake_timeout: Duration::from_millis(900),
        max_connections: 8,
        max_connections_per_membership: 2,
        max_visitor_connections_per_visitor: 2,
    }
}

async fn serve_router(router: axum::Router) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let addr = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (addr, task)
}

type TestSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_ws(
    addr: SocketAddr,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
) -> Result<TestSocket, tokio_tungstenite::tungstenite::Error> {
    let url = format!("ws://{addr}{path}");
    let mut request = url.into_client_request().expect("valid ws request");
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("origin", HeaderValue::from_str(origin).unwrap());
    }
    if let Some(cookie) = cookie {
        request
            .headers_mut()
            .insert("cookie", HeaderValue::from_str(cookie).unwrap());
    }
    connect_async(request)
        .await
        .map(|(socket, _response)| socket)
}

fn rejection_status(error: &tokio_tungstenite::tungstenite::Error) -> Option<StatusCode> {
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => Some(
            StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_REQUEST),
        ),
        _ => None,
    }
}

async fn send_json(socket: &mut TestSocket, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .expect("send websocket frame");
}

async fn next_json(socket: &mut TestSocket, wait: Duration) -> Value {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for websocket JSON");
        match tokio::time::timeout(remaining, socket.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => {
                return serde_json::from_str(text.as_str()).expect("JSON websocket frame");
            }
            Ok(Some(Ok(Message::Ping(payload)))) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Ok(Some(Ok(Message::Pong(_)))) => {}
            other => panic!("unexpected websocket event while waiting for JSON: {other:?}"),
        }
    }
}

async fn next_close_code(socket: &mut TestSocket, wait: Duration) -> u16 {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for websocket close"
        );
        match tokio::time::timeout(remaining, socket.next()).await {
            Ok(Some(Ok(Message::Close(Some(frame))))) => return u16::from(frame.code),
            Ok(Some(Ok(Message::Close(None)))) => return 1005,
            Ok(Some(Ok(Message::Ping(payload)))) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Ok(Some(Ok(Message::Text(_)))) | Ok(Some(Ok(Message::Pong(_)))) => {}
            other => panic!("unexpected websocket event while waiting for close: {other:?}"),
        }
    }
}

async fn list_notifications(app: &TestApp, cookie: &str, query: &str) -> Value {
    let response = app
        .api_json(
            Method::GET,
            &format!("/api/v1/notifications{query}"),
            None,
            Some(cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await
}

#[tokio::test]
async fn me_projects_every_canonical_permission_for_role() {
    let workspace = workspace().await;
    let response = workspace
        .app
        .api_json(
            Method::GET,
            "/api/v1/me",
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let owner_me = response_json_with_status(response, StatusCode::OK).await;
    let expected_owner: Vec<String> = Permission::ALL
        .iter()
        .map(|permission| {
            serde_json::to_value(permission)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    let owner_permissions: Vec<String> = owner_me["permissions"]
        .as_array()
        .expect("permissions array")
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(owner_permissions, expected_owner);

    let (membership_id, support_cookie, _) = invite_support(&workspace, workspace.team_id).await;
    assert!(workspace.organization_id != Uuid::nil());
    assert!(workspace.client_business_id != Uuid::nil());
    assert!(membership_id != Uuid::nil());
    let response = workspace
        .app
        .api_json(Method::GET, "/api/v1/me", None, Some(&support_cookie))
        .await;
    let support_me = response_json_with_status(response, StatusCode::OK).await;
    let support_permissions: Vec<String> = support_me["permissions"]
        .as_array()
        .expect("permissions array")
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    for permission in ["view_channels", "view_inbox", "view_routing_exceptions"] {
        let expected = matches!(permission, "view_channels" | "view_inbox");
        assert_eq!(
            support_permissions.iter().any(|item| item == permission),
            expected,
            "unexpected support permission projection for {permission}"
        );
    }
    assert!(
        !support_permissions
            .iter()
            .any(|item| item == "manage_channels")
    );
    assert!(
        !support_permissions
            .iter()
            .any(|item| item == "view_operations")
    );
}

#[tokio::test]
async fn notifications_realtime_replay_and_retention_are_bounded_and_scoped() {
    let workspace = workspace().await;
    let website = activate_website_chat(&workspace, HOST_ORIGIN).await;
    let app = &workspace.app;

    let all = list_notifications(app, &website.support_cookie, "?limit=200").await;
    let notifications = all["notifications"].as_array().expect("notifications");
    assert!(!notifications.is_empty());
    let allowed_types = [
        "conversation_queue",
        "conversation_assigned",
        "conversation_transferred",
        "inbound_message",
        "outbound_intervention",
        "channel_health_failure",
    ];
    for notification in notifications {
        let notification_type = notification["notification_type"].as_str().unwrap();
        assert!(
            allowed_types.contains(&notification_type),
            "unexpected notification type {notification_type}"
        );
        assert!(notification.get("body").is_none());
        assert!(notification["metadata"].is_object());
    }
    let first_notification_id = uuid(&notifications[0]["id"]);

    // Another Membership in the same Organization must not mark or see this
    // recipient's Notification.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/notifications/{first_notification_id}/read"),
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/notifications/read-all",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let marked = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(marked["unread_count"], 0);
    assert!(marked["updated"].as_i64().unwrap() >= 1);
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/notifications/read-all",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let marked_again = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(marked_again["updated"], 0);
    let response = app
        .api_json(
            Method::GET,
            "/api/v1/notifications/unread-count",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let unread = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(unread["unread_count"], 0);

    let visitor_token = new_visitor(app, website.public_id, HOST_ORIGIN).await;
    let (conversation_id, visitor_message_id) = visitor_send(
        app,
        website.public_id,
        HOST_ORIGIN,
        &visitor_token,
        "Private visitor question body must not leak into events",
    )
    .await;

    let unread_list = list_notifications(app, &website.support_cookie, "?unread_only=true").await;
    assert!(unread_list["unread_count"].as_i64().unwrap() >= 1);
    let queue_notification = unread_list["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["notification_type"] == "conversation_queue"
                && item["entity_id"] == conversation_id.to_string()
        })
        .expect("queue notification for the new unassigned Conversation");
    let safe_metadata = queue_notification["metadata"]
        .as_object()
        .expect("metadata object");
    for key in safe_metadata.keys() {
        assert!(
            matches!(
                key.as_str(),
                "conversation_id" | "message_id" | "client_business_id" | "team_id" | "direction"
            ),
            "unexpected notification metadata key {key}"
        );
    }
    assert!(
        !queue_notification
            .to_string()
            .contains("Private visitor question body")
    );

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&website.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let assigned = list_notifications(app, &website.support_cookie, "?unread_only=true").await;
    assert!(
        assigned["notifications"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["notification_type"] == "conversation_assigned"
                && item["entity_id"] == conversation_id.to_string())
    );

    // REST replay: omit cursor -> resync_required; explicit cursor replays the
    // recipient's monotonic stream with contiguous sequences.
    let response = app
        .api_json(
            Method::GET,
            "/api/v1/realtime/events",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let initial = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(initial["resync_required"], true);
    assert!(initial["high_watermark"].as_i64().unwrap() >= 1);

    let mut cursor = 0i64;
    let mut collected = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for _ in 0..50 {
        let response = app
            .api_json(
                Method::GET,
                &format!("/api/v1/realtime/events?after_sequence={cursor}&limit=2"),
                None,
                Some(&website.support_cookie),
            )
            .await;
        let page = response_json_with_status(response, StatusCode::OK).await;
        assert_eq!(page["resync_required"], false);
        let events = page["events"].as_array().unwrap();
        for event in events {
            let sequence = event["sequence"].as_i64().unwrap();
            assert_eq!(sequence, cursor + 1);
            cursor = sequence;
            let event_id = uuid(&event["event_id"]);
            assert!(seen_ids.insert(event_id), "duplicate event_id");
            assert_eq!(
                event["organization_id"],
                workspace.organization_id.to_string()
            );
            assert!(
                !event["payload"]
                    .to_string()
                    .contains("Private visitor question body")
            );
            collected.push(event.clone());
        }
        if !page["has_more"].as_bool().unwrap() {
            assert_eq!(page["high_watermark"].as_i64().unwrap(), cursor);
            break;
        }
    }
    assert!(!collected.is_empty());
    assert!(
        collected
            .iter()
            .any(|event| event["entity_id"] == visitor_message_id.to_string()
                || event["payload"]["message_id"] == visitor_message_id.to_string())
    );
    assert_eq!(
        list_notifications(app, &workspace.owner_cookie, "").await["notifications"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["entity_id"] == conversation_id.to_string())
            .count(),
        0
    );

    // Another Membership replay does not expose the support stream's events.
    let response = app
        .api_json(
            Method::GET,
            "/api/v1/realtime/events?after_sequence=0&limit=200",
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let owner_replay = response_json_with_status(response, StatusCode::OK).await;
    for event in owner_replay["events"].as_array().unwrap() {
        assert!(!seen_ids.contains(&uuid(&event["event_id"])));
    }

    // Short-lived ticket issuance and retention.
    let ticket = issue_ticket(app, website.public_id, HOST_ORIGIN, &visitor_token).await;
    let ticket_hash = omicx_api::crypto::sha256_base64(&ticket);
    let ticket_id: Uuid =
        sqlx::query_scalar("SELECT id FROM visitor_realtime_tickets WHERE ticket_hash = $1")
            .bind(&ticket_hash)
            .fetch_one(&app.admin)
            .await
            .expect("issued ticket row");
    sqlx::query(
        "UPDATE visitor_realtime_tickets
         SET created_at = NOW() - INTERVAL '2 minutes',
             expires_at = NOW() - INTERVAL '1 minute'
         WHERE id = $1",
    )
    .bind(ticket_id)
    .execute(&app.admin)
    .await
    .expect("expire test ticket");

    let old_notification_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM notifications
         WHERE recipient_membership_id = $1
         ORDER BY created_at, id
         LIMIT 1",
    )
    .bind(website.support_membership_id)
    .fetch_one(&app.admin)
    .await
    .expect("support notification");
    let fresh_notification_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM notifications
         WHERE recipient_membership_id = $1
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(website.support_membership_id)
    .fetch_one(&app.admin)
    .await
    .expect("fresh support notification");
    let old_event_id: Uuid = sqlx::query_scalar(
        "SELECT event_id FROM member_realtime_events
         WHERE recipient_membership_id = $1
         ORDER BY sequence
         LIMIT 1",
    )
    .bind(website.support_membership_id)
    .fetch_one(&app.admin)
    .await
    .expect("support event");
    sqlx::query("UPDATE notifications SET created_at = NOW() - INTERVAL '91 days' WHERE id = $1")
        .bind(old_notification_id)
        .execute(&app.admin)
        .await
        .expect("age notification");
    sqlx::query(
        "UPDATE member_realtime_events SET created_at = NOW() - INTERVAL '8 days' WHERE event_id = $1",
    )
    .bind(old_event_id)
    .execute(&app.admin)
    .await
    .expect("age event");
    let before_counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM conversations WHERE organization_id = $1),
                (SELECT COUNT(*) FROM messages WHERE organization_id = $1)",
    )
    .bind(workspace.organization_id)
    .fetch_one(&app.admin)
    .await
    .expect("business counts");
    let stats: RealtimeRetentionStats = run_realtime_maintenance(&app.pool, 1000)
        .await
        .expect("retention sweep");
    assert!(stats.notifications_deleted >= 1);
    assert!(stats.events_deleted >= 1);
    assert!(stats.visitor_tickets_deleted >= 1);
    let after_counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM conversations WHERE organization_id = $1),
                (SELECT COUNT(*) FROM messages WHERE organization_id = $1)",
    )
    .bind(workspace.organization_id)
    .fetch_one(&app.admin)
    .await
    .expect("business counts after retention");
    assert_eq!(before_counts, after_counts);
    assert!(
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT id FROM notifications WHERE id = $1")
            .bind(old_notification_id)
            .fetch_optional(&app.admin)
            .await
            .expect("old notification lookup")
            .is_none()
    );
    assert!(
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT id FROM notifications WHERE id = $1")
            .bind(fresh_notification_id)
            .fetch_optional(&app.admin)
            .await
            .expect("fresh notification lookup")
            .is_some()
    );
    assert!(
        sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT event_id FROM member_realtime_events WHERE event_id = $1"
        )
        .bind(old_event_id)
        .fetch_optional(&app.admin)
        .await
        .expect("old event lookup")
        .is_none()
    );
    assert!(
        sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT id FROM visitor_realtime_tickets WHERE id = $1"
        )
        .bind(ticket_id)
        .fetch_optional(&app.admin)
        .await
        .expect("ticket lookup")
        .is_none()
    );

    // Expired history at the head gap must require a fresh snapshot rather
    // than silently skipping deleted sequences.
    let response = app
        .api_json(
            Method::GET,
            "/api/v1/realtime/events?after_sequence=0&limit=200",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let after_purge = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(after_purge["resync_required"], true);

    let response = app
        .api_json(
            Method::GET,
            "/api/v1/realtime/health",
            None,
            Some(&website.support_cookie),
        )
        .await;
    let health = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(health["durable_store"], "ok");
    assert!(health["wake_transport"].is_string());
    assert!(health["pending_wakeups"].as_i64().unwrap() >= 0);
}

#[tokio::test]
async fn staff_websocket_enforces_origin_auth_limits_and_revalidation() {
    let workspace = workspace().await;
    let website = activate_website_chat(&workspace, HOST_ORIGIN).await;
    let app = &workspace.app;
    let config = fast_realtime_config();
    let router = build_test_router_with_realtime(
        app.pool.clone(),
        app.cache.clone(),
        Arc::new(app.email.clone()),
        security_config(),
        config.clone(),
    );
    let (addr, server_task) = serve_router(router).await;

    let error = connect_ws(addr, "/api/v1/realtime/ws", Some(ALLOWED_ORIGIN), None)
        .await
        .expect_err("missing cookie rejected");
    assert_eq!(rejection_status(&error), Some(StatusCode::UNAUTHORIZED));

    let error = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        None,
        Some(&website.support_cookie),
    )
    .await
    .expect_err("missing origin rejected");
    assert_eq!(rejection_status(&error), Some(StatusCode::FORBIDDEN));

    let error = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some("https://evil.example.test"),
        Some(&website.support_cookie),
    )
    .await
    .expect_err("forged origin rejected");
    assert_eq!(rejection_status(&error), Some(StatusCode::FORBIDDEN));

    let mut forged_scope_socket = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&website.support_cookie),
    )
    .await
    .expect("authenticated socket for forged scope rejection");
    send_json(
        &mut forged_scope_socket,
        json!({
            "type": "subscribe",
            "cursor": 0,
            "scopes": { "conversation_ids": [Uuid::new_v4()] }
        }),
    )
    .await;
    let scope_error = next_json(&mut forged_scope_socket, Duration::from_secs(2)).await;
    assert_eq!(scope_error["type"], "error");
    assert_eq!(scope_error["code"], "invalid_scope_hints");
    assert_eq!(
        next_close_code(&mut forged_scope_socket, Duration::from_secs(2)).await,
        1008
    );

    let mut socket = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&website.support_cookie),
    )
    .await
    .expect("valid staff websocket");
    send_json(
        &mut socket,
        json!({
            "type": "subscribe",
            "cursor": 0,
            "scopes": { "team_ids": [workspace.team_id] }
        }),
    )
    .await;
    let sync = next_json(&mut socket, Duration::from_secs(2)).await;
    assert_eq!(sync["type"], "sync");
    assert_eq!(sync["resync_required"], false);
    let initial_events = sync["events"].as_array().unwrap();
    assert!(!initial_events.is_empty());
    assert_eq!(initial_events[0]["sequence"], 1);
    for event in initial_events {
        assert!(event.get("body").is_none());
        assert!(
            !event["payload"]
                .to_string()
                .contains("Activation test message")
        );
    }

    // Live wake-up path through Redis Pub/Sub after a durable business event.
    let visitor_token = new_visitor(app, website.public_id, HOST_ORIGIN).await;
    let (conversation_id, _message_id) = visitor_send(
        app,
        website.public_id,
        HOST_ORIGIN,
        &visitor_token,
        "Live websocket wake test",
    )
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let last_sequence = loop {
        let frame = next_json(
            &mut socket,
            deadline.saturating_duration_since(tokio::time::Instant::now()),
        )
        .await;
        if frame["type"] == "sync" {
            let events = frame["events"].as_array().unwrap();
            if events.iter().any(|event| {
                event["event_type"] == "conversation_created"
                    && event["entity_id"] == conversation_id.to_string()
            }) {
                break events.last().unwrap()["sequence"].as_i64().unwrap();
            }
        }
    };
    send_json(
        &mut socket,
        json!({ "type": "ack", "cursor": last_sequence }),
    )
    .await;
    send_json(
        &mut socket,
        json!({ "type": "ack", "cursor": last_sequence + 1 }),
    )
    .await;
    let error_frame = next_json(&mut socket, Duration::from_secs(2)).await;
    assert_eq!(error_frame["type"], "error");
    assert_eq!(error_frame["code"], "invalid_ack");
    assert_eq!(
        next_close_code(&mut socket, Duration::from_secs(2)).await,
        1008
    );

    // Session revocation closes an established socket promptly.
    let mut revoke_socket = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&website.support_cookie),
    )
    .await
    .expect("reconnect staff websocket");
    send_json(
        &mut revoke_socket,
        json!({ "type": "subscribe", "cursor": 0 }),
    )
    .await;
    let _ = next_json(&mut revoke_socket, Duration::from_secs(2)).await;
    let logout_response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/logout",
            None,
            Some(&website.support_cookie),
        )
        .await;
    assert_eq!(logout_response.status(), StatusCode::OK);
    assert_eq!(
        next_close_code(&mut revoke_socket, Duration::from_secs(2)).await,
        4401
    );

    // Re-login after the deliberate revocation.
    let (support_cookie, _) = login(app, &website.support_email, PASSWORD).await;

    // Redis unavailable: durable event still reaches the socket via periodic
    // reconciliation, and health reports degraded wake transport.
    let offline_router = build_test_router_with_realtime(
        app.pool.clone(),
        unreachable_cache(),
        Arc::new(app.email.clone()),
        security_config(),
        config.clone(),
    );
    let (offline_addr, offline_task) = serve_router(offline_router.clone()).await;
    let mut offline_socket = connect_ws(
        offline_addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&support_cookie),
    )
    .await
    .expect("offline-transport staff websocket");
    send_json(
        &mut offline_socket,
        json!({ "type": "subscribe", "cursor": 0 }),
    )
    .await;
    let initial_offline = next_json(&mut offline_socket, Duration::from_secs(2)).await;
    assert_eq!(initial_offline["type"], "sync");
    let read_all_response = app
        .api_json(
            Method::POST,
            "/api/v1/notifications/read-all",
            None,
            Some(&support_cookie),
        )
        .await;
    response_json_with_status(read_all_response, StatusCode::OK).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let frame = next_json(
            &mut offline_socket,
            deadline.saturating_duration_since(tokio::time::Instant::now()),
        )
        .await;
        if frame["type"] == "sync"
            && frame["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|event| event["event_type"] == "notifications_read_all")
        {
            break;
        }
    }
    drop(offline_socket);
    let health_response = support::send_request_with_source(
        &offline_router,
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Method::GET,
        "/api/v1/realtime/health",
        None,
        Some(ALLOWED_ORIGIN),
        Some(&support_cookie),
        &[],
    )
    .await;
    let health = response_json_with_status(health_response, StatusCode::OK).await;
    assert_eq!(health["durable_store"], "ok");
    assert_eq!(health["wake_transport"], "degraded");
    offline_task.abort();

    // Per-Membership connection limit is enforced before upgrade.
    let (limit_cookie, _) = login(app, &website.support_email, PASSWORD).await;
    let mut first = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&limit_cookie),
    )
    .await
    .expect("first limited connection");
    send_json(&mut first, json!({ "type": "subscribe", "cursor": 0 })).await;
    let _ = next_json(&mut first, Duration::from_secs(2)).await;
    let mut second = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&limit_cookie),
    )
    .await
    .expect("second limited connection");
    send_json(&mut second, json!({ "type": "subscribe", "cursor": 0 })).await;
    let _ = next_json(&mut second, Duration::from_secs(2)).await;
    let error = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&limit_cookie),
    )
    .await
    .expect_err("third connection exceeds Membership limit");
    assert_eq!(
        rejection_status(&error),
        Some(StatusCode::TOO_MANY_REQUESTS)
    );
    drop(first);
    drop(second);
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Team/access change closes an established socket with authorization_changed.
    let mut access_socket = connect_ws(
        addr,
        "/api/v1/realtime/ws",
        Some(ALLOWED_ORIGIN),
        Some(&limit_cookie),
    )
    .await
    .expect("access-change connection");
    send_json(
        &mut access_socket,
        json!({ "type": "subscribe", "cursor": 0 }),
    )
    .await;
    let _ = next_json(&mut access_socket, Duration::from_secs(2)).await;
    sqlx::query(
        "UPDATE team_memberships
         SET state = 'inactive', ended_at = NOW(), end_reason = 'deactivated', updated_at = NOW()
         WHERE membership_id = $1 AND team_id = $2",
    )
    .bind(website.support_membership_id)
    .bind(workspace.team_id)
    .execute(&app.admin)
    .await
    .expect("deactivate support team membership");
    assert_eq!(
        next_close_code(&mut access_socket, Duration::from_secs(2)).await,
        4403
    );

    server_task.abort();
}

#[tokio::test]
async fn visitor_websocket_is_ticket_scoped_and_closes_on_resolution() {
    let workspace = workspace().await;
    let website = activate_website_chat(&workspace, HOST_ORIGIN).await;
    let app = &workspace.app;
    let router = build_test_router_with_realtime(
        app.pool.clone(),
        app.cache.clone(),
        Arc::new(app.email.clone()),
        security_config(),
        fast_realtime_config(),
    );
    let (addr, server_task) = serve_router(router).await;

    let visitor_token = new_visitor(app, website.public_id, HOST_ORIGIN).await;
    let (conversation_id, visitor_message_id) = visitor_send(
        app,
        website.public_id,
        HOST_ORIGIN,
        &visitor_token,
        "Visitor realtime initial message",
    )
    .await;
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&website.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;

    let response = public_request(
        app,
        Method::POST,
        &format!(
            "/api/v1/public/website-chat/{}/realtime-ticket",
            website.public_id
        ),
        None,
        HOST_ORIGIN,
        Some("invalid-token"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let ticket = issue_ticket(app, website.public_id, HOST_ORIGIN, &visitor_token).await;
    let error = connect_ws(
        addr,
        &format!("/api/v1/public/website-chat/realtime?ticket={ticket}"),
        Some("https://evil.example.test"),
        None,
    )
    .await
    .expect_err("wrong Origin rejected");
    assert_eq!(rejection_status(&error), Some(StatusCode::FORBIDDEN));
    let error = connect_ws(
        addr,
        &format!("/api/v1/public/website-chat/realtime?ticket={ticket}"),
        Some(HOST_ORIGIN),
        None,
    )
    .await
    .expect_err("ticket is single-use even after rejected Origin");
    assert_eq!(rejection_status(&error), Some(StatusCode::UNAUTHORIZED));

    let ticket = issue_ticket(app, website.public_id, HOST_ORIGIN, &visitor_token).await;
    let mut socket = connect_ws(
        addr,
        &format!("/api/v1/public/website-chat/realtime?ticket={ticket}"),
        Some(HOST_ORIGIN),
        None,
    )
    .await
    .expect("valid visitor websocket");
    send_json(
        &mut socket,
        json!({ "type": "subscribe", "after_message_id": null }),
    )
    .await;
    let initial_event = next_json(&mut socket, Duration::from_secs(2)).await;
    let keys = initial_event
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        keys.len(),
        2,
        "visitor frame carries only identifiers: {keys:?}"
    );
    assert_eq!(
        initial_event["conversation_id"],
        conversation_id.to_string()
    );
    assert_eq!(initial_event["message_id"], visitor_message_id.to_string());
    assert!(initial_event.get("body").is_none());

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Canonical Agent reply" })),
            Some(&website.support_cookie),
        )
        .await;
    let reply = response_json_with_status(response, StatusCode::CREATED).await;
    let reply_id = uuid(&reply["id"]);
    let reply_event = next_json(&mut socket, Duration::from_secs(3)).await;
    assert_eq!(reply_event["conversation_id"], conversation_id.to_string());
    assert_eq!(reply_event["message_id"], reply_id.to_string());
    assert_eq!(reply_event.as_object().unwrap().len(), 2);

    let response = public_request(
        app,
        Method::GET,
        &format!("/api/v1/public/website-chat/{}/messages", website.public_id),
        None,
        HOST_ORIGIN,
        Some(&visitor_token),
    )
    .await;
    let canonical = response_json_with_status(response, StatusCode::OK).await;
    assert!(
        canonical["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["id"] == reply_id.to_string()
                && message["body"] == "Canonical Agent reply")
    );

    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "resolved" })),
            Some(&website.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        next_close_code(&mut socket, Duration::from_secs(2)).await,
        4409
    );
    server_task.abort();
}
