mod support;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use omicx_api::channels::credentials::ChannelCredentialCipher;
use omicx_api::channels::meta::{
    OutboundProviderRequest, ProviderOutcome, WhatsAppProvider, hmac_sha256_hex,
};
use omicx_api::channels::worker::{
    OutboundRunStats, process_whatsapp_outbound_batch, reap_expired_outbound_leases,
};
use omicx_api::email::EmailKind;
use omicx_runtime::config::{ChannelCredentialKeyConfig, Environment};
use serde_json::{Value, json};
use support::{
    TestApp, login, register_and_verify, response_error_code, response_json,
    response_json_with_status, unique_email,
};
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-Battery-42!";
const APP_SECRET: &str = "dev-whatsapp-app-secret-change-me";
const VERIFY_TOKEN: &str = "dev-whatsapp-verify-token-change-me";
const HOST_HEADER: &str = "x-omicx-host-origin";
const TOKEN_HEADER: &str = "x-omicx-visitor-token";

// Step 04 tests share the global provider-outbox queue, so serialize them when
// Cargo runs the integration test binary with multiple threads.
static STEP04_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Workspace {
    app: TestApp,
    owner_cookie: String,
    organization_id: Uuid,
    client_business_id: Uuid,
    team_id: Uuid,
}

async fn workspace() -> Workspace {
    let app = TestApp::new().await;
    let owner_email = unique_email("step04-owner");
    register_and_verify(&app, &owner_email, PASSWORD).await;
    let (owner_cookie, _) = login(&app, &owner_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Step 04 Test BPO" })),
            Some(&owner_cookie),
        )
        .await;
    let organization = response_json_with_status(response, StatusCode::CREATED).await;
    let organization_id = uuid(&organization["organization"]["id"]);
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Step 04 Client" })),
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

fn random_digits(length: usize) -> String {
    let modulus = 10u128.pow(length as u32);
    let value = Uuid::new_v4().as_u128() % modulus;
    format!("{value:0width$}", width = length)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_secs() as i64
}

async fn invite_support(workspace: &Workspace, team_id: Uuid) -> (Uuid, String, String) {
    let app = &workspace.app;
    let email = unique_email("step04-agent");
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
        .find(|message| {
            message.kind == EmailKind::Invitation && message.to.eq_ignore_ascii_case(&email)
        })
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
        .request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
        .await;
    let me = response_json_with_status(response, StatusCode::OK).await;
    (uuid(&me["membership"]["id"]), cookie, email)
}

async fn create_channel(workspace: &Workspace, channel_type: &str, display_name: &str) -> Uuid {
    let response = workspace
        .app
        .api_json(
            Method::POST,
            "/api/v1/channels",
            Some(json!({
                "client_business_id": workspace.client_business_id,
                "channel_type": channel_type,
                "display_name": display_name,
                "default_team_id": workspace.team_id
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let body = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(body["lifecycle_state"], "draft");
    uuid(&body["id"])
}

struct WebsiteFixture {
    channel_id: Uuid,
    public_id: Uuid,
    host_origin: &'static str,
    support_membership_id: Uuid,
    support_cookie: String,
}

async fn activate_website_chat(workspace: &Workspace, host_origin: &'static str) -> WebsiteFixture {
    let app = &workspace.app;
    let (support_membership_id, support_cookie, _) =
        invite_support(workspace, workspace.team_id).await;
    let channel_id = create_channel(workspace, "website_chat", "Website Chat").await;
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
    let verification = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(verification["lifecycle_state"], "pending_verification");
    assert!(verification["activation_code"].is_null());

    let response = public_request(
        app,
        Method::GET,
        &format!("/api/v1/public/website-chat/{public_id}/bootstrap"),
        None,
        host_origin,
        None,
    )
    .await;
    let bootstrap = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(bootstrap["status"], "test");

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
    assert_eq!(session["is_test"], true);
    let token = session["visitor_token"]
        .as_str()
        .expect("visitor token")
        .to_owned();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{public_id}/messages"),
        Some(json!({ "body": "  Activation test message  " })),
        host_origin,
        Some(&token),
    )
    .await;
    let sent = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(sent["is_activation_test"], true);
    assert_eq!(sent["message"]["body"], "Activation test message");
    let conversation_id = uuid(&sent["conversation_id"]);

    let response = app
        .request(
            Method::GET,
            "/api/v1/conversations",
            None,
            None,
            Some(&support_cookie),
        )
        .await;
    let conversations = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(conversations.as_array().unwrap().len(), 1);
    assert_eq!(conversations[0]["id"], conversation_id.to_string());
    assert_eq!(conversations[0]["is_activation_test"], true);

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&support_cookie),
        )
        .await;
    let claimed = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        claimed["assigned_membership_id"],
        support_membership_id.to_string()
    );

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Agent reply in activation test" })),
            Some(&support_cookie),
        )
        .await;
    let reply = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(reply["delivery_status"], "delivered");

    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "resolved" })),
            Some(&support_cookie),
        )
        .await;
    let resolved = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(resolved["status"], "resolved");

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
    assert_eq!(channel["latest_activation_test"]["status"], "succeeded");
    WebsiteFixture {
        channel_id,
        public_id,
        host_origin,
        support_membership_id,
        support_cookie,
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

fn inbound_text_payload(
    phone_number_id: &str,
    from: &str,
    message_id: &str,
    timestamp: i64,
    body: &str,
) -> Value {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "123456789012345",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": {
                        "display_phone_number": "201000000000",
                        "phone_number_id": phone_number_id
                    },
                    "contacts": [{
                        "profile": { "name": "Test Customer" },
                        "wa_id": from
                    }],
                    "messages": [{
                        "from": from,
                        "id": message_id,
                        "timestamp": timestamp.to_string(),
                        "type": "text",
                        "text": { "body": body }
                    }]
                }
            }]
        }]
    })
}

fn reaction_payload(phone_number_id: &str, from: &str, message_id: &str, timestamp: i64) -> Value {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "123456789012345",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": { "phone_number_id": phone_number_id },
                    "messages": [{
                        "from": from,
                        "id": message_id,
                        "timestamp": timestamp.to_string(),
                        "type": "reaction",
                        "reaction": { "message_id": "wamid.reacted", "emoji": "👍" }
                    }]
                }
            }]
        }]
    })
}

fn status_payload(
    phone_number_id: &str,
    provider_message_id: &str,
    status: &str,
    timestamp: i64,
    recipient: Option<&str>,
    error_code: Option<i64>,
) -> Value {
    let mut status_event = json!({
        "id": provider_message_id,
        "status": status,
        "timestamp": timestamp.to_string()
    });
    if let Some(recipient) = recipient {
        status_event["recipient_id"] = json!(recipient);
    }
    if let Some(code) = error_code {
        status_event["errors"] = json!([{ "code": code, "title": "Provider failure" }]);
    }
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "123456789012345",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": { "phone_number_id": phone_number_id },
                    "statuses": [status_event]
                }
            }]
        }]
    })
}

async fn signed_webhook(app: &TestApp, body: &Value) -> axum::response::Response {
    let raw = body.to_string();
    let signature = format!(
        "sha256={}",
        hmac_sha256_hex(APP_SECRET.as_bytes(), raw.as_bytes())
    );
    app.request_with_headers(
        Method::POST,
        "/api/v1/webhooks/whatsapp",
        Some(body.clone()),
        None,
        None,
        &[("x-hub-signature-256", &signature)],
    )
    .await
}

struct SequenceProvider {
    outcomes: Mutex<VecDeque<ProviderOutcome>>,
    bodies: Mutex<Vec<String>>,
    next_id: AtomicUsize,
}

impl SequenceProvider {
    fn new(outcomes: Vec<ProviderOutcome>) -> Self {
        Self {
            outcomes: Mutex::new(outcomes.into()),
            bodies: Mutex::new(Vec::new()),
            next_id: AtomicUsize::new(1),
        }
    }

    fn bodies(&self) -> Vec<String> {
        self.bodies.lock().unwrap().clone()
    }
}

#[async_trait]
impl WhatsAppProvider for SequenceProvider {
    async fn send_text(&self, request: &OutboundProviderRequest<'_>) -> ProviderOutcome {
        self.bodies.lock().unwrap().push(request.body.to_owned());
        if let Some(outcome) = self.outcomes.lock().unwrap().pop_front() {
            outcome
        } else {
            let sequence = self.next_id.fetch_add(1, Ordering::SeqCst);
            ProviderOutcome::Accepted {
                provider_message_id: format!("wamid.default.{sequence}.{}", Uuid::new_v4()),
            }
        }
    }
}

struct BarrierProvider {
    barrier: Arc<tokio::sync::Barrier>,
    calls: AtomicUsize,
}

#[async_trait]
impl WhatsAppProvider for BarrierProvider {
    async fn send_text(&self, _request: &OutboundProviderRequest<'_>) -> ProviderOutcome {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.barrier.wait().await;
        ProviderOutcome::Accepted {
            provider_message_id: format!("wamid.concurrent.{call}.{}", Uuid::new_v4()),
        }
    }
}

fn channel_cipher() -> ChannelCredentialCipher {
    let config = ChannelCredentialKeyConfig::from_env(Environment::Development)
        .expect("development channel key configuration");
    ChannelCredentialCipher::from_config(&config)
}

async fn run_whatsapp_worker(
    app: &TestApp,
    provider: &dyn WhatsAppProvider,
    batch_size: i32,
) -> OutboundRunStats {
    process_whatsapp_outbound_batch(
        &app.pool,
        provider,
        &channel_cipher(),
        "step04-test-worker",
        60,
        batch_size,
    )
    .await
    .expect("WhatsApp worker run")
}

struct WhatsAppFixture {
    channel_id: Uuid,
    phone_number_id: String,
    support_cookie: String,
}

async fn activate_whatsapp(workspace: &Workspace) -> WhatsAppFixture {
    let app = &workspace.app;
    let (_, support_cookie, _) = invite_support(workspace, workspace.team_id).await;
    let channel_id = create_channel(workspace, "whatsapp", "WhatsApp Support").await;
    let phone_number_id = random_digits(15);
    let waba_id = random_digits(15);
    let test_phone = format!("2010{}", random_digits(8));
    let response = app
        .api_json(
            Method::PUT,
            &format!("/api/v1/channels/{channel_id}/whatsapp"),
            Some(json!({
                "phone_number_id": phone_number_id,
                "waba_id": waba_id,
                "access_token": "EAAG-step04-test-access-token-value"
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let configured = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(configured["has_credentials"], true);
    assert!(configured.get("access_token").is_none());
    assert!(
        !configured
            .to_string()
            .contains("EAAG-step04-test-access-token-value")
    );

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{channel_id}/verification"),
            Some(json!({ "test_recipient_phone": test_phone })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let verification = response_json_with_status(response, StatusCode::OK).await;
    let activation_code = verification["activation_code"]
        .as_str()
        .expect("activation code returned once")
        .to_owned();
    assert_eq!(activation_code.len(), 8);
    assert_eq!(verification["lifecycle_state"], "pending_verification");

    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &phone_number_id,
            &test_phone,
            &format!("wamid.activation.{}", Uuid::new_v4()),
            now_unix(),
            &activation_code,
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    assert_eq!(ack["routing_exceptions"], 0);

    let response = app
        .request(
            Method::GET,
            "/api/v1/conversations",
            None,
            None,
            Some(&support_cookie),
        )
        .await;
    let conversations = response_json_with_status(response, StatusCode::OK).await;
    let conversation = conversations
        .as_array()
        .unwrap()
        .iter()
        .find(|conversation| conversation["is_activation_test"] == true)
        .expect("activation test conversation");
    assert_eq!(
        conversation["channel_connection_id"],
        channel_id.to_string()
    );
    let conversation_id = uuid(&conversation["id"]);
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
            Some(json!({ "body": "WhatsApp activation test reply" })),
            Some(&support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::CREATED).await;

    let activation_provider_id = format!("wamid.activation.out.{}", Uuid::new_v4());
    let provider = SequenceProvider::new(vec![ProviderOutcome::Accepted {
        provider_message_id: activation_provider_id.clone(),
    }]);
    let stats = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.accepted, 1);

    // `sent` alone must not complete activation.
    let response = signed_webhook(
        app,
        &status_payload(
            &phone_number_id,
            &activation_provider_id,
            "sent",
            now_unix(),
            Some(&test_phone),
            None,
        ),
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
    assert_eq!(channel["lifecycle_state"], "pending_verification");

    let response = signed_webhook(
        app,
        &status_payload(
            &phone_number_id,
            &activation_provider_id,
            "delivered",
            now_unix(),
            Some(&test_phone),
            None,
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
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
    assert_eq!(channel["latest_activation_test"]["status"], "succeeded");
    assert!(channel["latest_activation_test"].get("code_hash").is_none());

    WhatsAppFixture {
        channel_id,
        phone_number_id,
        support_cookie,
    }
}

async fn create_whatsapp_conversation(
    workspace: &Workspace,
    fixture: &WhatsAppFixture,
    phone: &str,
    message_id: &str,
    body: &str,
    timestamp: i64,
) -> Uuid {
    let response = signed_webhook(
        &workspace.app,
        &inbound_text_payload(&fixture.phone_number_id, phone, message_id, timestamp, body),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    assert_eq!(ack["routing_exceptions"], 0);
    let response = workspace
        .app
        .request(
            Method::GET,
            &format!(
                "/api/v1/conversations?channel_connection_id={}",
                fixture.channel_id
            ),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let conversations = response_json_with_status(response, StatusCode::OK).await;
    conversations
        .as_array()
        .unwrap()
        .iter()
        .find(|conversation| conversation["participant_detail"] == phone)
        .map(|conversation| uuid(&conversation["id"]))
        .expect("conversation for phone")
}

async fn conversation_detail(app: &TestApp, cookie: &str, conversation_id: Uuid) -> Value {
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await
}

#[tokio::test]
async fn website_chat_activation_origin_tokens_bilingual_persistence_lifecycle_and_isolation() {
    let _guard = STEP04_TEST_LOCK.lock().await;
    let workspace = workspace().await;
    let app = &workspace.app;
    let host = "https://shop.example.test";
    let fixture = activate_website_chat(&workspace, host).await;

    // Browser Origin alone is never sufficient: the host-origin header is authoritative.
    let response = app
        .request_with_headers(
            Method::POST,
            &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
            Some(json!({})),
            Some(support::ALLOWED_ORIGIN),
            None,
            &[(HOST_HEADER, "https://evil.example.test")],
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response_error_code(response).await, "origin_rejected");

    // Missing host origin is rejected.
    let response = app
        .request(
            Method::POST,
            &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
            Some(json!({})),
            None,
            None,
        )
        .await;
    assert!(matches!(
        response.status(),
        StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN
    ));

    // A fresh non-test visitor opens a session and sends bilingual content.
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
        Some(json!({})),
        host,
        None,
    )
    .await;
    let session = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(session["created"], true);
    assert_eq!(session["is_test"], false);
    let token = session["visitor_token"]
        .as_str()
        .expect("visitor token")
        .to_owned();
    let expires_at = session["expires_at"].as_str().unwrap().to_owned();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "  Hello — مرحبا بك  " })),
        host,
        Some(&token),
    )
    .await;
    let sent = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(sent["message"]["body"], "Hello — مرحبا بك");
    let conversation_id = uuid(&sent["conversation_id"]);
    assert_eq!(sent["is_activation_test"], false);

    // Continuity: reopening with the same token does not create a new visitor.
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
        Some(json!({ "visitor_token": token })),
        host,
        None,
    )
    .await;
    let reopened = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(reopened["created"], false);
    assert!(reopened["visitor_token"].is_null());
    assert_eq!(reopened["conversation_id"], conversation_id.to_string());
    assert!(reopened["expires_at"].as_str().unwrap() >= expires_at.as_str());

    // Polling returns visitor and agent messages and does not refresh expiration.
    let expires_before: (String,) = sqlx::query_as(
        "SELECT expires_at::text FROM visitors WHERE channel_connection_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(fixture.channel_id)
    .fetch_one(&app.admin)
    .await
    .expect("visitor expiry");
    let response = app
        .request(
            Method::GET,
            "/api/v1/conversations",
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let conversations = response_json_with_status(response, StatusCode::OK).await;
    let current = conversations
        .as_array()
        .unwrap()
        .iter()
        .find(|conversation| conversation["id"] == conversation_id.to_string())
        .expect("new visitor conversation in inbox");
    assert_eq!(current["participant_detail"], host);
    assert_eq!(current["is_activation_test"], false);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Agent response: أهلاً وسهلاً" })),
            Some(&fixture.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::CREATED).await;
    let response = public_request(
        app,
        Method::GET,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        None,
        host,
        Some(&token),
    )
    .await;
    let polled = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(polled["messages"].as_array().unwrap().len(), 2);
    assert_eq!(polled["messages"][0]["body"], "Hello — مرحبا بك");
    assert_eq!(polled["messages"][1]["body"], "Agent response: أهلاً وسهلاً");
    let expires_after: (String,) = sqlx::query_as(
        "SELECT expires_at::text FROM visitors WHERE channel_connection_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(fixture.channel_id)
    .fetch_one(&app.admin)
    .await
    .expect("visitor expiry");
    assert_eq!(expires_before.0, expires_after.0);

    // A token from this connection is rejected by another Client Business connection.
    let other_cb = {
        let response = app
            .api_json(
                Method::POST,
                "/api/v1/client-businesses",
                Some(json!({ "name": "Other Client Business" })),
                Some(&workspace.owner_cookie),
            )
            .await;
        uuid(&response_json_with_status(response, StatusCode::CREATED).await["id"])
    };
    let other_team = {
        let response = app
            .api_json(
                Method::POST,
                &format!("/api/v1/client-businesses/{other_cb}/teams"),
                Some(json!({ "name": "Other Team" })),
                Some(&workspace.owner_cookie),
            )
            .await;
        uuid(&response_json_with_status(response, StatusCode::CREATED).await["id"])
    };
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/channels",
            Some(json!({
                "client_business_id": other_cb,
                "channel_type": "website_chat",
                "display_name": "Other Chat",
                "default_team_id": other_team
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let other_channel = uuid(&response_json_with_status(response, StatusCode::CREATED).await["id"]);
    let response = app
        .api_json(
            Method::PUT,
            &format!("/api/v1/channels/{other_channel}/website-chat"),
            Some(json!({
                "widget_display_name": "Other Support",
                "primary_color": "#2457C5",
                "welcome_message": "Welcome",
                "allowed_origins": ["https://other.example.test"]
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let other_channel_body = response_json_with_status(response, StatusCode::OK).await;
    let other_public_id = uuid(&other_channel_body["public_id"]);
    // Mark the second configured connection active directly for this cross-scope token check.
    sqlx::query("UPDATE channel_connections SET lifecycle_state = 'active', activated_at = NOW() WHERE id = $1")
        .bind(other_channel)
        .execute(&app.admin)
        .await
        .unwrap();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{other_public_id}/messages"),
        Some(json!({ "body": "cross scope attempt" })),
        "https://other.example.test",
        Some(&token),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response_error_code(response).await,
        "visitor_session_invalid"
    );

    // Expired token is rejected for both polling and sending.
    sqlx::query(
        "UPDATE visitors SET last_meaningful_activity_at = NOW() - INTERVAL '31 days', expires_at = NOW() - INTERVAL '1 day' WHERE channel_connection_id = $1",
    )
    .bind(fixture.channel_id)
    .execute(&app.admin)
    .await
    .unwrap();
    let response = public_request(
        app,
        Method::GET,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        None,
        host,
        Some(&token),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "expired token send" })),
        host,
        Some(&token),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Invalid empty message is rejected; body normalization rejects only blank text.
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
        Some(json!({})),
        host,
        None,
    )
    .await;
    let new_session = response_json_with_status(response, StatusCode::OK).await;
    let new_token = new_session["visitor_token"].as_str().unwrap().to_owned();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "   " })),
        host,
        Some(&new_token),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Suspension hides widget config, blocks public writes, and keeps staff history readable.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/suspend", fixture.channel_id),
            Some(json!({ "reason_code": "manual_review" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = public_request(
        app,
        Method::GET,
        &format!(
            "/api/v1/public/website-chat/{}/bootstrap",
            fixture.public_id
        ),
        None,
        host,
        None,
    )
    .await;
    let bootstrap = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(bootstrap["status"], "unavailable");
    assert_eq!(bootstrap["reason"], "channel_suspended");
    assert!(bootstrap["display_name"].is_null());
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "while suspended" })),
        host,
        Some(&new_token),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_error_code(response).await, "channel_unavailable");
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    // Resume restores traffic.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/resume", fixture.channel_id),
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let resumed = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(resumed["lifecycle_state"], "active");

    // Only Owner/Administrator can configure or change channel lifecycle.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/suspend", fixture.channel_id),
            Some(json!({ "reason_code": "manual_review" })),
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Disconnect revokes visitor tokens and removes configuration; history remains.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/disconnect", fixture.channel_id),
            Some(json!({ "reason_code": "client_request" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let disconnected = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(disconnected["lifecycle_state"], "disconnected");
    assert_eq!(disconnected["allowed_origins"].as_array().unwrap().len(), 0);
    let response = public_request(
        app,
        Method::GET,
        &format!(
            "/api/v1/public/website-chat/{}/bootstrap",
            fixture.public_id
        ),
        None,
        host,
        None,
    )
    .await;
    let bootstrap = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(bootstrap["status"], "unavailable");
    assert_eq!(bootstrap["reason"], "channel_disconnected");
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    // Tenant isolation: a second Organization cannot see channels or conversations.
    let other_app = app.with_fresh_source();
    let other_email = unique_email("step04-other-owner");
    register_and_verify(&other_app, &other_email, PASSWORD).await;
    let (other_cookie, _) = login(&other_app, &other_email, PASSWORD).await;
    let response = other_app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Other Organization" })),
            Some(&other_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::CREATED).await;
    let response = other_app
        .request(
            Method::GET,
            "/api/v1/channels",
            None,
            None,
            Some(&other_cookie),
        )
        .await;
    let channels = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(channels.as_array().unwrap().len(), 0);
    let response = other_app
        .request(
            Method::GET,
            "/api/v1/conversations",
            None,
            None,
            Some(&other_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await.as_array().unwrap().len(), 0);
    let response = other_app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&other_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = other_app
        .request(
            Method::GET,
            &format!("/api/v1/channels/{}", fixture.channel_id),
            None,
            None,
            Some(&other_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Public Website Chat rate limiting fails closed with 429 on the same source after budget.
    let limited = app.with_fresh_source();
    let mut limited_hit = false;
    for _ in 0..121 {
        let response = limited
            .request_with_headers(
                Method::POST,
                &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
                Some(json!({})),
                None,
                None,
                &[(HOST_HEADER, "https://not-allowed.example.test")],
            )
            .await;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            limited_hit = true;
            break;
        }
        assert!(matches!(
            response.status(),
            StatusCode::FORBIDDEN | StatusCode::CONFLICT
        ));
    }
    assert!(
        limited_hit,
        "Website Chat session rate limit should trigger"
    );
}

#[tokio::test]
async fn whatsapp_activation_signed_webhooks_dedupe_window_rules_routing_exceptions_and_disconnect()
{
    let _guard = STEP04_TEST_LOCK.lock().await;
    let workspace = workspace().await;
    let app = &workspace.app;
    let fixture = activate_whatsapp(&workspace).await;

    // Verification handshake.
    let verification_uri = format!(
        "/api/v1/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token={VERIFY_TOKEN}&hub.challenge=challenge-123"
    );
    let response = app
        .request(Method::GET, &verification_uri, None, None, None)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let challenge = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .expect("challenge body");
    assert_eq!(&challenge[..], b"challenge-123");
    let response = app
        .request(
            Method::GET,
            "/api/v1/webhooks/whatsapp?hub.mode=subscribe&hub.verify_token=wrong&hub.challenge=challenge-123",
            None,
            None,
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Invalid signature, malformed payload, and unknown object are rejected.
    let unsigned = inbound_text_payload(
        &fixture.phone_number_id,
        "201099990001",
        &format!("wamid.unsigned.{}", Uuid::new_v4()),
        now_unix(),
        "unsigned",
    );
    let response = app
        .request_with_headers(
            Method::POST,
            "/api/v1/webhooks/whatsapp",
            Some(unsigned),
            None,
            None,
            &[("x-hub-signature-256", "sha256=deadbeef")],
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = app
        .request_with_headers(
            Method::POST,
            "/api/v1/webhooks/whatsapp",
            Some(json!({ "not": "valid" })),
            None,
            None,
            &[(
                "x-hub-signature-256",
                &format!(
                    "sha256={}",
                    hmac_sha256_hex(APP_SECRET.as_bytes(), br#"{"not":"valid"}"#)
                ),
            )],
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let wrong_object = json!({ "object": "page", "entry": [] });
    let response = signed_webhook(app, &wrong_object).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Unknown recipient becomes a terminal Routing Exception.
    let unknown_phone_number_id = random_digits(15);
    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &unknown_phone_number_id,
            "201099990002",
            &format!("wamid.unknown.{}", Uuid::new_v4()),
            now_unix(),
            "no connection",
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["routing_exceptions"], 1);
    let unscoped_exception: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM routing_exceptions
         WHERE organization_id IS NULL
           AND reason_code = 'unrecognized_whatsapp_recipient'",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(unscoped_exception.0 >= 1);
    let response = app
        .request(
            Method::GET,
            "/api/v1/routing-exceptions",
            None,
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let exceptions = response_json_with_status(response, StatusCode::OK).await;
    assert!(exceptions.as_array().unwrap().is_empty());
    let response = app
        .request(
            Method::GET,
            "/api/v1/routing-exceptions",
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // An old inbound message (>24h) creates a conversation with a closed window.
    let customer = format!("2010{}", random_digits(8));
    let old_timestamp = now_unix() - 25 * 60 * 60;
    let old_wamid = format!("wamid.old.{}", Uuid::new_v4());
    let conversation_id = create_whatsapp_conversation(
        &workspace,
        &fixture,
        &customer,
        &old_wamid,
        "Old inbound message",
        old_timestamp,
    )
    .await;
    let detail = conversation_detail(app, &fixture.support_cookie, conversation_id).await;
    assert_eq!(detail["conversation"]["whatsapp_window_open"], false);
    assert_eq!(detail["messages"].as_array().unwrap().len(), 1);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Too late for the service window" })),
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_error_code(response).await, "reply_window_closed");

    // Duplicate provider event produces exactly one effect.
    let duplicate_event = inbound_text_payload(
        &fixture.phone_number_id,
        &customer,
        &old_wamid,
        old_timestamp,
        "Old inbound message",
    );
    let response = signed_webhook(app, &duplicate_event).await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["duplicates"], 1);
    assert_eq!(ack["processed"], 0);

    // A reaction is non-qualifying: terminal Routing Exception, no message, no window reset.
    let response = signed_webhook(
        app,
        &reaction_payload(
            &fixture.phone_number_id,
            &customer,
            &format!("wamid.reaction.{}", Uuid::new_v4()),
            now_unix(),
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["routing_exceptions"], 1);
    let detail = conversation_detail(app, &fixture.support_cookie, conversation_id).await;
    assert_eq!(detail["conversation"]["whatsapp_window_open"], false);
    assert_eq!(detail["messages"].as_array().unwrap().len(), 1);

    // A new qualifying inbound message appends, returns the conversation to Open, and opens the window.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "pending" })),
            Some(&fixture.support_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let fresh_wamid = format!("wamid.fresh.{}", Uuid::new_v4());
    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &fixture.phone_number_id,
            &customer,
            &fresh_wamid,
            now_unix(),
            "New qualifying inbound",
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    assert_eq!(ack["routing_exceptions"], 0);
    let detail = conversation_detail(app, &fixture.support_cookie, conversation_id).await;
    assert_eq!(detail["conversation"]["status"], "open");
    assert_eq!(detail["conversation"]["whatsapp_window_open"], true);
    assert_eq!(detail["messages"].as_array().unwrap().len(), 2);

    // Agent reply queues through the normal outbound pipeline.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Qualified agent reply" })),
            Some(&fixture.support_cookie),
        )
        .await;
    let queued_reply = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(queued_reply["delivery_status"], "queued");
    let reply_id = uuid(&queued_reply["id"]);
    let provider_message_id = format!("wamid.accepted.{}", Uuid::new_v4());
    let provider = SequenceProvider::new(vec![ProviderOutcome::Accepted {
        provider_message_id: provider_message_id.clone(),
    }]);
    let stats = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(stats.accepted, 1);

    // Resolve conversation; new qualifying inbound creates a new conversation in current default Team.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "resolved" })),
            Some(&fixture.support_cookie),
        )
        .await;
    let resolved = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(resolved["status"], "resolved");
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "pending" })),
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_error_code(response).await, "conversation_resolved");

    let second_team = {
        let response = app
            .api_json(
                Method::POST,
                &format!(
                    "/api/v1/client-businesses/{}/teams",
                    workspace.client_business_id
                ),
                Some(json!({ "name": "Second Team" })),
                Some(&workspace.owner_cookie),
            )
            .await;
        uuid(&response_json_with_status(response, StatusCode::CREATED).await["id"])
    };
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/channels/{}", fixture.channel_id),
            Some(json!({
                "display_name": "WhatsApp Support",
                "default_team_id": second_team
            })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let updated_channel = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(updated_channel["default_team_id"], second_team.to_string());

    let new_wamid = format!("wamid.afterresolve.{}", Uuid::new_v4());
    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &fixture.phone_number_id,
            &customer,
            &new_wamid,
            now_unix(),
            "After resolution",
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    let response = app
        .request(
            Method::GET,
            &format!(
                "/api/v1/conversations?channel_connection_id={}",
                fixture.channel_id
            ),
            None,
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let conversations = response_json_with_status(response, StatusCode::OK).await;
    let newest = conversations
        .as_array()
        .unwrap()
        .iter()
        .find(|conversation| {
            conversation["participant_detail"] == customer && conversation["status"] != "resolved"
        })
        .expect("new non-resolved conversation");
    assert_ne!(newest["id"], conversation_id.to_string());
    assert_eq!(newest["team_id"], second_team.to_string());
    assert!(newest["assigned_membership_id"].is_null());
    let new_conversation_id = uuid(&newest["id"]);

    // Support Agent from the old Team cannot read the transferred/new Team queue item.
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{new_conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Suspended channel still accepts authenticated delivery statuses for existing messages,
    // but new inbound messages become terminal Routing Exceptions.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/suspend", fixture.channel_id),
            Some(json!({ "reason_code": "manual_review" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &provider_message_id,
            "delivered",
            now_unix(),
            Some(&customer),
            None,
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    let detail = conversation_detail(app, &fixture.support_cookie, conversation_id).await;
    let delivered = detail["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == reply_id.to_string())
        .expect("outbound reply");
    assert_eq!(delivered["delivery_status"], "delivered");

    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &fixture.phone_number_id,
            &customer,
            &format!("wamid.suspended.{}", Uuid::new_v4()),
            now_unix(),
            "While suspended",
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["routing_exceptions"], 1);
    let response = app
        .request(
            Method::GET,
            "/api/v1/routing-exceptions",
            None,
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let exceptions = response_json_with_status(response, StatusCode::OK).await;
    assert!(exceptions.as_array().unwrap().iter().any(|exception| {
        exception["reason_code"] == "channel_suspended"
            && exception["channel_connection_id"] == fixture.channel_id.to_string()
    }));

    // Disconnect removes credentials; tombstoned phone-number routing yields terminal exceptions.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/channels/{}/disconnect", fixture.channel_id),
            Some(json!({ "reason_code": "client_request" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let disconnected = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(disconnected["lifecycle_state"], "disconnected");
    assert_eq!(disconnected["has_credentials"], false);
    let credential_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM channel_credentials WHERE channel_connection_id = $1")
            .bind(fixture.channel_id)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(credential_count.0, 0);
    let response = signed_webhook(
        app,
        &inbound_text_payload(
            &fixture.phone_number_id,
            &customer,
            &format!("wamid.disconnected.{}", Uuid::new_v4()),
            now_unix(),
            "After disconnect",
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["routing_exceptions"], 1);
    let response = app
        .request(
            Method::GET,
            "/api/v1/routing-exceptions",
            None,
            None,
            Some(&workspace.owner_cookie),
        )
        .await;
    let exceptions = response_json_with_status(response, StatusCode::OK).await;
    assert!(exceptions.as_array().unwrap().iter().any(|exception| {
        exception["reason_code"] == "channel_disconnected"
            && exception["channel_connection_id"] == fixture.channel_id.to_string()
    }));
}

#[tokio::test]
async fn outbound_reliability_retry_fifo_delivery_unknown_reconciliation_skip_and_lease_recovery() {
    let _guard = STEP04_TEST_LOCK.lock().await;
    let workspace = workspace().await;
    let app = &workspace.app;
    let fixture = activate_whatsapp(&workspace).await;

    // Concurrent workers claim independent conversations exactly once.
    let customer_a = format!("2010{}", random_digits(8));
    let customer_b = format!("2010{}", random_digits(8));
    let conversation_a = create_whatsapp_conversation(
        &workspace,
        &fixture,
        &customer_a,
        &format!("wamid.concurrent.a.{}", Uuid::new_v4()),
        "Concurrent A inbound",
        now_unix(),
    )
    .await;
    let conversation_b = create_whatsapp_conversation(
        &workspace,
        &fixture,
        &customer_b,
        &format!("wamid.concurrent.b.{}", Uuid::new_v4()),
        "Concurrent B inbound",
        now_unix(),
    )
    .await;
    for conversation_id in [conversation_a, conversation_b] {
        let response = app
            .api_json(
                Method::POST,
                &format!("/api/v1/conversations/{conversation_id}/claim"),
                None,
                Some(&fixture.support_cookie),
            )
            .await;
        response_json_with_status(response, StatusCode::OK).await;
        let response = app
            .api_json(
                Method::POST,
                &format!("/api/v1/conversations/{conversation_id}/messages"),
                Some(json!({ "body": format!("Concurrent outbound {conversation_id}") })),
                Some(&fixture.support_cookie),
            )
            .await;
        response_json_with_status(response, StatusCode::CREATED).await;
    }
    let barrier_provider = BarrierProvider {
        barrier: Arc::new(tokio::sync::Barrier::new(2)),
        calls: AtomicUsize::new(0),
    };
    let (stats_one, stats_two) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(
            run_whatsapp_worker(app, &barrier_provider, 1),
            run_whatsapp_worker(app, &barrier_provider, 1)
        )
    })
    .await
    .expect("concurrent workers should both reach the provider barrier");
    assert_eq!(stats_one.claimed + stats_two.claimed, 2);
    assert_eq!(stats_one.accepted + stats_two.accepted, 2);
    assert_eq!(barrier_provider.calls.load(Ordering::SeqCst), 2);
    let detail_a = conversation_detail(app, &fixture.support_cookie, conversation_a).await;
    let detail_b = conversation_detail(app, &fixture.support_cookie, conversation_b).await;
    for detail in [&detail_a, &detail_b] {
        let outbound = detail["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["direction"] == "outbound")
            .expect("outbound message");
        assert_eq!(outbound["delivery_status"], "accepted");
        assert!(outbound["provider_message_id"].is_string());
    }
    // Release the other conversation's accepted head so later tests can use conversation A.
    let accepted_b = detail_b["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["direction"] == "outbound")
        .unwrap()["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &accepted_b,
            "delivered",
            now_unix(),
            Some(&customer_b),
            None,
        ),
    )
    .await;
    response_json_with_status(response, StatusCode::OK).await;

    async fn send_reply(app: &TestApp, cookie: &str, conversation_id: Uuid, body: &str) -> Value {
        let response = app
            .api_json(
                Method::POST,
                &format!("/api/v1/conversations/{conversation_id}/messages"),
                Some(json!({ "body": body })),
                Some(cookie),
            )
            .await;
        response_json_with_status(response, StatusCode::CREATED).await
    }

    async fn find_message(
        app: &TestApp,
        cookie: &str,
        conversation_id: Uuid,
        message_id: Uuid,
    ) -> Value {
        let detail = conversation_detail(app, cookie, conversation_id).await;
        detail["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["id"] == message_id.to_string())
            .cloned()
            .expect("message in detail")
    }

    // Clear conversation A's concurrent message with delivered/read, then test retry/FIFO.
    let detail_a = conversation_detail(app, &fixture.support_cookie, conversation_a).await;
    let accepted_a = detail_a["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["direction"] == "outbound")
        .unwrap();
    let accepted_a_id = uuid(&accepted_a["id"]);
    let accepted_a_provider = accepted_a["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();
    for status in ["delivered", "read", "sent"] {
        let response = signed_webhook(
            app,
            &status_payload(
                &fixture.phone_number_id,
                &accepted_a_provider,
                status,
                now_unix() + if status == "delivered" { 1 } else { 2 },
                Some(&customer_a),
                None,
            ),
        )
        .await;
        response_json_with_status(response, StatusCode::OK).await;
    }
    let after_read =
        find_message(app, &fixture.support_cookie, conversation_a, accepted_a_id).await;
    assert_eq!(after_read["delivery_status"], "read");
    assert!(after_read["read_at"].is_string());

    let first = send_reply(app, &fixture.support_cookie, conversation_a, "one").await;
    let second = send_reply(app, &fixture.support_cookie, conversation_a, "two").await;
    let first_id = uuid(&first["id"]);
    let second_id = uuid(&second["id"]);
    assert_eq!(first["delivery_status"], "queued");
    assert_eq!(second["delivery_status"], "queued");

    // Definitive failure pauses later queued messages until explicit retry.
    let provider = SequenceProvider::new(vec![
        ProviderOutcome::DefinitiveFailure {
            error_code: "meta_131047".to_owned(),
        },
        ProviderOutcome::Accepted {
            provider_message_id: format!("wamid.retry.out.{}", Uuid::new_v4()),
        },
        ProviderOutcome::Accepted {
            provider_message_id: format!("wamid.second.out.{}", Uuid::new_v4()),
        },
    ]);
    let stats = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.failed, 1);
    let failed = find_message(app, &fixture.support_cookie, conversation_a, first_id).await;
    assert_eq!(failed["delivery_status"], "failed");
    assert_eq!(failed["can_retry"], true);
    assert_eq!(failed["can_skip"], true);
    let second_queued = find_message(app, &fixture.support_cookie, conversation_a, second_id).await;
    assert_eq!(second_queued["delivery_status"], "queued");
    let paused = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(paused.claimed, 0);
    assert_eq!(provider.bodies(), vec!["one".to_owned()]);

    // Retry creates a new attempt; provider acceptance still blocks the next message.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_a}/messages/{first_id}/retry"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let retried = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(retried["delivery_status"], "queued");
    let stats = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.accepted, 1);
    let accepted_first = find_message(app, &fixture.support_cookie, conversation_a, first_id).await;
    assert_eq!(accepted_first["delivery_status"], "accepted");
    assert_eq!(accepted_first["attempt_count"], 2);
    assert_eq!(provider.bodies(), vec!["one".to_owned(), "one".to_owned()]);
    let blocked_by_accepted = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(blocked_by_accepted.claimed, 0);
    let accepted_first_provider = accepted_first["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Provider `sent` releases the next FIFO message; second is accepted.
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &accepted_first_provider,
            "sent",
            now_unix(),
            Some(&customer_a),
            None,
        ),
    )
    .await;
    response_json_with_status(response, StatusCode::OK).await;
    let stats = run_whatsapp_worker(app, &provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.accepted, 1);
    assert_eq!(
        provider.bodies(),
        vec!["one".to_owned(), "one".to_owned(), "two".to_owned()]
    );
    let accepted_second =
        find_message(app, &fixture.support_cookie, conversation_a, second_id).await;
    let accepted_second_provider = accepted_second["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Duplicate provider event has no second effect.
    let duplicate_delivery = status_payload(
        &fixture.phone_number_id,
        &accepted_first_provider,
        "delivered",
        now_unix() + 10,
        Some(&customer_a),
        None,
    );
    let response = signed_webhook(app, &duplicate_delivery).await;
    response_json_with_status(response, StatusCode::OK).await;
    let response = signed_webhook(app, &duplicate_delivery).await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["duplicates"], 1);

    // Release second with delivered, then test ambiguous outcome, no auto-resend, and reconciliation.
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &accepted_second_provider,
            "delivered",
            now_unix() + 11,
            Some(&customer_a),
            None,
        ),
    )
    .await;
    response_json_with_status(response, StatusCode::OK).await;

    let third = send_reply(app, &fixture.support_cookie, conversation_a, "three").await;
    let fourth = send_reply(app, &fixture.support_cookie, conversation_a, "four").await;
    let third_id = uuid(&third["id"]);
    let fourth_id = uuid(&fourth["id"]);
    let ambiguous_provider = SequenceProvider::new(vec![
        ProviderOutcome::Ambiguous {
            error_code: "provider_timeout".to_owned(),
        },
        ProviderOutcome::Accepted {
            provider_message_id: format!("wamid.fourth.out.{}", Uuid::new_v4()),
        },
        ProviderOutcome::Ambiguous {
            error_code: "provider_network_error".to_owned(),
        },
        ProviderOutcome::Accepted {
            provider_message_id: format!("wamid.sixth.out.{}", Uuid::new_v4()),
        },
    ]);
    let stats = run_whatsapp_worker(app, &ambiguous_provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.delivery_unknown, 1);
    let unknown_third = find_message(app, &fixture.support_cookie, conversation_a, third_id).await;
    assert_eq!(unknown_third["delivery_status"], "delivery_unknown");
    assert_eq!(unknown_third["can_retry"], true);
    assert_eq!(unknown_third["can_skip"], true);
    let no_auto_resend = run_whatsapp_worker(app, &ambiguous_provider, 10).await;
    assert_eq!(no_auto_resend.claimed, 0);
    assert_eq!(ambiguous_provider.bodies(), vec!["three".to_owned()]);

    // Signed status callback with an unknown provider ID reconciles a unique Delivery Unknown row.
    let reconciled_provider_id = format!("wamid.reconciled.{}", Uuid::new_v4());
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &reconciled_provider_id,
            "delivered",
            now_unix() + 20,
            Some(&customer_a),
            None,
        ),
    )
    .await;
    let ack = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(ack["processed"], 1);
    let reconciled = find_message(app, &fixture.support_cookie, conversation_a, third_id).await;
    assert_eq!(reconciled["delivery_status"], "delivered");
    assert_eq!(reconciled["provider_message_id"], reconciled_provider_id);
    assert_eq!(reconciled["can_retry"], false);
    assert_eq!(reconciled["can_skip"], false);
    let stats = run_whatsapp_worker(app, &ambiguous_provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.accepted, 1);
    let accepted_fourth =
        find_message(app, &fixture.support_cookie, conversation_a, fourth_id).await;
    let fourth_provider_id = accepted_fourth["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &fourth_provider_id,
            "delivered",
            now_unix() + 21,
            Some(&customer_a),
            None,
        ),
    )
    .await;
    response_json_with_status(response, StatusCode::OK).await;

    // Skip and Continue releases the queue but keeps the failed/unknown status and blocks retry.
    let fifth = send_reply(app, &fixture.support_cookie, conversation_a, "five").await;
    let sixth = send_reply(app, &fixture.support_cookie, conversation_a, "six").await;
    let fifth_id = uuid(&fifth["id"]);
    let sixth_id = uuid(&sixth["id"]);
    let stats = run_whatsapp_worker(app, &ambiguous_provider, 10).await;
    assert_eq!(stats.delivery_unknown, 1);
    let skipped = find_message(app, &fixture.support_cookie, conversation_a, fifth_id).await;
    assert_eq!(skipped["delivery_status"], "delivery_unknown");
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_a}/messages/{fifth_id}/skip"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let skipped = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(skipped["queue_release_reason"], "skip_and_continue");
    assert_eq!(skipped["can_retry"], false);
    assert_eq!(skipped["can_skip"], false);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_a}/messages/{fifth_id}/retry"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response_error_code(response).await,
        "message_recovery_decision_recorded"
    );
    let stats = run_whatsapp_worker(app, &ambiguous_provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.accepted, 1);
    let accepted_sixth = find_message(app, &fixture.support_cookie, conversation_a, sixth_id).await;
    let sixth_provider_id = accepted_sixth["provider_message_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = signed_webhook(
        app,
        &status_payload(
            &fixture.phone_number_id,
            &sixth_provider_id,
            "delivered",
            now_unix() + 30,
            Some(&customer_a),
            None,
        ),
    )
    .await;
    response_json_with_status(response, StatusCode::OK).await;

    // Recovery decisions are audited.
    let audit_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_events
         WHERE organization_id = $1
           AND action IN ('message_retry_requested', 'message_skipped')",
    )
    .bind(workspace.organization_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(audit_count.0 >= 2);

    // Retryable pre-acceptance failure returns to queue with bounded backoff.
    let seventh = send_reply(app, &fixture.support_cookie, conversation_a, "seven").await;
    let seventh_id = uuid(&seventh["id"]);
    let retry_provider = SequenceProvider::new(vec![ProviderOutcome::RetryableFailure {
        error_code: "provider_timeout".to_owned(),
    }]);
    let stats = run_whatsapp_worker(app, &retry_provider, 10).await;
    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.retry_scheduled, 1);
    let scheduled = find_message(app, &fixture.support_cookie, conversation_a, seventh_id).await;
    assert_eq!(scheduled["delivery_status"], "queued");
    assert_eq!(scheduled["attempt_count"], 1);
    assert_eq!(scheduled["last_error_code"], "provider_timeout");
    let immediate = run_whatsapp_worker(app, &retry_provider, 10).await;
    assert_eq!(immediate.claimed, 0);

    // Simulate a worker crash mid-request: expired lease becomes Delivery Unknown, never auto-resent.
    sqlx::query(
        "WITH updated AS (
            UPDATE messages
               SET delivery_status = 'sending',
                   attempt_count = attempt_count + 1,
                   lease_owner = 'crashed-worker',
                   lease_expires_at = NOW() - INTERVAL '1 minute',
                   updated_at = NOW()
             WHERE id = $1
             RETURNING organization_id, client_business_id, conversation_id, attempt_count
         )
         INSERT INTO outbound_attempts (
             organization_id, client_business_id, conversation_id,
             message_id, attempt_no, state, started_at
         )
         SELECT organization_id, client_business_id, conversation_id,
                $1, attempt_count, 'sending', NOW() - INTERVAL '2 minutes'
           FROM updated",
    )
    .bind(seventh_id)
    .execute(&app.admin)
    .await
    .unwrap();
    let reaped = reap_expired_outbound_leases(&app.pool).await.unwrap();
    assert!(reaped >= 1);
    let unknown_seventh =
        find_message(app, &fixture.support_cookie, conversation_a, seventh_id).await;
    assert_eq!(unknown_seventh["delivery_status"], "delivery_unknown");
    assert_eq!(unknown_seventh["can_retry"], true);
    let no_resend = run_whatsapp_worker(app, &SequenceProvider::new(vec![]), 10).await;
    assert_eq!(no_resend.claimed, 0);

    // Provider failure error code is sanitized before persistence.
    let audit_safe: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM messages WHERE organization_id = $1 AND last_error_code ~ '^[a-z][a-z0-9_]{2,63}$'",
    )
    .bind(workspace.organization_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(audit_safe.0 >= 1);
}

#[tokio::test]
async fn conversation_assignment_transfer_return_status_and_new_conversation_lifecycle() {
    let _guard = STEP04_TEST_LOCK.lock().await;
    let workspace = workspace().await;
    let app = &workspace.app;
    let fixture = activate_website_chat(&workspace, "https://chat.example").await;

    // A second Team in the same Client Business and an unrelated Client Business Team.
    let response = app
        .api_json(
            Method::POST,
            &format!(
                "/api/v1/client-businesses/{}/teams",
                workspace.client_business_id
            ),
            Some(json!({ "name": "Escalations" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let escalations_team = response_json_with_status(response, StatusCode::CREATED).await;
    let escalations_team_id = uuid(&escalations_team["id"]);
    let (support2_id, support2_cookie, _) = invite_support(&workspace, escalations_team_id).await;
    let (support3_id, support3_cookie, _) = invite_support(&workspace, workspace.team_id).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Other Client" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let other_business = response_json_with_status(response, StatusCode::CREATED).await;
    let other_business_id = uuid(&other_business["id"]);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{other_business_id}/teams"),
            Some(json!({ "name": "Other Team" })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let other_team = response_json_with_status(response, StatusCode::CREATED).await;
    let other_team_id = uuid(&other_team["id"]);

    // Create a normal visitor Conversation after activation is complete.
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/session", fixture.public_id),
        Some(json!({})),
        fixture.host_origin,
        None,
    )
    .await;
    let session = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(session["is_test"], false);
    let visitor_token = session["visitor_token"]
        .as_str()
        .expect("visitor token")
        .to_owned();
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "Normal visitor question" })),
        fixture.host_origin,
        Some(&visitor_token),
    )
    .await;
    let sent = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(sent["is_activation_test"], false);
    let conversation_id = uuid(&sent["conversation_id"]);
    assert_ne!(conversation_id, fixture.channel_id);

    // Unassigned Team 1 conversation is visible to Team 1 and hidden from Team 2.
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let detail = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        detail["conversation"]["team_id"],
        workspace.team_id.to_string()
    );
    assert!(detail["conversation"]["assigned_membership_id"].is_null());

    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_error_code(response).await, "not_found");

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response_error_code(response).await,
        "conversation_claim_forbidden"
    );

    // Team 1 agent claims the conversation.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let claimed = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        claimed["assigned_membership_id"],
        fixture.support_membership_id.to_string()
    );
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let assigned_detail = response_json_with_status(response, StatusCode::OK).await;
    let transferable_teams = assigned_detail["transferable_teams"]
        .as_array()
        .expect("transferable teams");
    assert!(transferable_teams.iter().any(|team| {
        team["id"] == escalations_team_id.to_string() && team["name"] == "Escalations"
    }));
    assert!(!transferable_teams.iter().any(|team| {
        team["id"] == workspace.team_id.to_string() || team["id"] == other_team_id.to_string()
    }));

    // Another Team 2 agent still cannot read or manage the Team 1 assigned conversation.
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/assign"),
            Some(json!({ "membership_id": support2_id })),
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Assigned handler can hand off to another eligible Team 1 handler.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/assign"),
            Some(json!({ "membership_id": support3_id })),
            Some(&fixture.support_cookie),
        )
        .await;
    let reassigned = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        reassigned["assigned_membership_id"],
        support3_id.to_string()
    );

    // New handler returns the conversation to the Team queue.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/return-to-queue"),
            None,
            Some(&support3_cookie),
        )
        .await;
    let queued = response_json_with_status(response, StatusCode::OK).await;
    assert!(queued["assigned_membership_id"].is_null());

    // Owner assigns a new handler, then transfers to another Team in the same Client Business.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/assign"),
            Some(json!({ "membership_id": fixture.support_membership_id })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let assigned = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        assigned["assigned_membership_id"],
        fixture.support_membership_id.to_string()
    );
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/transfer"),
            Some(json!({ "team_id": escalations_team_id })),
            Some(&workspace.owner_cookie),
        )
        .await;
    let transferred = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(transferred["team_id"], escalations_team_id.to_string());
    assert!(transferred["assigned_membership_id"].is_null());

    // Old Team handler loses access; new Team handler can read and claim.
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{conversation_id}"),
            None,
            None,
            Some(&support2_cookie),
        )
        .await;
    let detail = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        detail["conversation"]["team_id"],
        escalations_team_id.to_string()
    );
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/claim"),
            None,
            Some(&support2_cookie),
        )
        .await;
    let claimed = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(claimed["assigned_membership_id"], support2_id.to_string());

    // Cross-Client-Business transfer is rejected and leaves the conversation in Team 2.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/transfer"),
            Some(json!({ "team_id": other_team_id })),
            Some(&workspace.owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response_error_code(response).await, "not_found");

    // Pending is returned to Open by a qualifying inbound message; resolved is terminal.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "pending" })),
            Some(&support2_cookie),
        )
        .await;
    let pending = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(pending["status"], "pending");
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "Visitor follow-up reopens pending" })),
        fixture.host_origin,
        Some(&visitor_token),
    )
    .await;
    let appended = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(appended["conversation_id"], conversation_id.to_string());
    assert_eq!(appended["conversation_status"], "open");

    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/conversations/{conversation_id}/status"),
            Some(json!({ "status": "resolved" })),
            Some(&support2_cookie),
        )
        .await;
    let resolved = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(resolved["status"], "resolved");

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/messages"),
            Some(json!({ "body": "Reply after resolve must fail" })),
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_error_code(response).await, "conversation_resolved");

    // A later qualifying inbound creates a new conversation in the channel default Team.
    let response = public_request(
        app,
        Method::POST,
        &format!("/api/v1/public/website-chat/{}/messages", fixture.public_id),
        Some(json!({ "body": "New conversation after resolution" })),
        fixture.host_origin,
        Some(&visitor_token),
    )
    .await;
    let new_conversation = response_json_with_status(response, StatusCode::CREATED).await;
    let new_conversation_id = uuid(&new_conversation["conversation_id"]);
    assert_ne!(new_conversation_id, conversation_id);
    assert_eq!(new_conversation["conversation_status"], "open");
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{new_conversation_id}"),
            None,
            None,
            Some(&fixture.support_cookie),
        )
        .await;
    let new_detail = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(
        new_detail["conversation"]["team_id"],
        workspace.team_id.to_string()
    );
    assert_eq!(
        new_detail["conversation"]["channel_connection_id"],
        fixture.channel_id.to_string()
    );
    assert!(new_detail["conversation"]["assigned_membership_id"].is_null());
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/conversations/{new_conversation_id}"),
            None,
            None,
            Some(&support2_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
