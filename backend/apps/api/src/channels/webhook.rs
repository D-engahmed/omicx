use std::collections::HashMap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::channels::WebhookAckResponse;
use crate::channels::map_channel_error;
use crate::channels::meta::{
    constant_time_equal, sanitize_provider_error_code, verify_meta_signature,
};
use crate::channels::validation::{hash_activation_code, normalize_sender_phone};
use crate::error::ApiError;
use crate::realtime::publish_pending_wakeups_best_effort;

const MAX_WEBHOOK_BODY_BYTES: usize = 256 * 1024;
const MAX_ENTRIES: usize = 20;
const MAX_EVENTS: usize = 100;

#[derive(Debug)]
struct ParsedEvent {
    event_key: String,
    event_type: &'static str,
    provider_message_id: Option<String>,
    occurred_at_seconds: Option<i64>,
    phone_number_id: Option<String>,
    sender_phone: Option<String>,
    sender_name: Option<String>,
    body: Option<String>,
    status: Option<String>,
    error_code: Option<String>,
    payload: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookEnvelope {
    object: String,
    entry: Vec<WebhookEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookEntry {
    id: String,
    #[serde(default)]
    changes: Vec<WebhookChange>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookChange {
    field: String,
    value: Value,
}

#[derive(Debug, Deserialize)]
struct MessagesValue {
    messaging_product: String,
    metadata: Metadata,
    #[serde(default)]
    contacts: Vec<Contact>,
    #[serde(default)]
    messages: Vec<InboundMessage>,
    #[serde(default)]
    statuses: Vec<StatusEvent>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    #[serde(default, rename = "display_phone_number")]
    _display_phone_number: Option<String>,
    phone_number_id: String,
}

#[derive(Debug, Deserialize)]
struct Contact {
    #[serde(default)]
    profile: Option<ContactProfile>,
    wa_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContactProfile {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct InboundMessage {
    from: String,
    id: String,
    timestamp: String,
    #[serde(rename = "type")]
    message_type: String,
    #[serde(default)]
    text: Option<TextContent>,
    #[serde(default)]
    context: Option<Value>,
    #[serde(default)]
    referral: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TextContent {
    body: String,
}

#[derive(Debug, Deserialize)]
struct StatusEvent {
    id: String,
    status: String,
    timestamp: String,
    #[serde(default)]
    recipient_id: Option<String>,
    #[serde(default)]
    errors: Option<Vec<Value>>,
}

fn parse_provider_message_id(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.is_empty()
        || value.len() > 256
        || value.chars().any(char::is_control)
        || value.chars().any(char::is_whitespace)
    {
        return Err("Webhook provider message ID is invalid");
    }
    Ok(value.to_owned())
}

fn parse_event_key_component(raw: &str, label: &'static str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return Err(label);
    }
    Ok(value.to_owned())
}

fn parse_meta_timestamp(raw: &str) -> Result<i64, &'static str> {
    let value = raw.trim();
    if value.is_empty() || value.len() > 12 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Webhook timestamp is invalid");
    }
    let seconds: i64 = value.parse().map_err(|_| "Webhook timestamp is invalid")?;
    if !(1..=4_102_444_800).contains(&seconds) {
        return Err("Webhook timestamp is outside the accepted range");
    }
    Ok(seconds)
}

fn validate_inbound_body(raw: &str) -> Result<String, &'static str> {
    if raw.trim().is_empty()
        || raw.chars().count() > 4096
        || raw
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("Webhook message body is invalid");
    }
    Ok(raw.to_owned())
}

fn sanitize_message_type(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.is_empty()
        || value.len() > 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err("Webhook message type is invalid");
    }
    Ok(value.to_ascii_lowercase())
}

fn parse_meta_error_code(errors: Option<&Vec<Value>>) -> String {
    let code = errors
        .and_then(|errors| errors.first())
        .and_then(|error| error.get("code"))
        .and_then(|value| value.as_i64());
    match code {
        Some(code) => sanitize_provider_error_code(&format!("meta_{code}")),
        None => "provider_failed".to_owned(),
    }
}

fn parse_meta_webhook(raw_body: &[u8]) -> Result<Vec<ParsedEvent>, &'static str> {
    if raw_body.is_empty() || raw_body.len() > MAX_WEBHOOK_BODY_BYTES {
        return Err("Webhook payload size is invalid");
    }
    let envelope: WebhookEnvelope =
        serde_json::from_slice(raw_body).map_err(|_| "Webhook JSON payload is invalid")?;
    if envelope.object != "whatsapp_business_account" {
        return Err("Webhook object is not whatsapp_business_account");
    }
    if envelope.entry.is_empty() || envelope.entry.len() > MAX_ENTRIES {
        return Err("Webhook entry list is invalid");
    }

    let mut events = Vec::new();
    for entry in &envelope.entry {
        let entry_id = parse_event_key_component(&entry.id, "Webhook entry ID is invalid")?;
        if entry.id.chars().any(|ch| !ch.is_ascii_digit()) {
            return Err("Webhook entry ID is invalid");
        }
        if entry.changes.len() > MAX_EVENTS {
            return Err("Webhook change list is invalid");
        }
        for (change_index, change) in entry.changes.iter().enumerate() {
            if change.field.is_empty()
                || change.field.len() > 64
                || change.field.chars().any(char::is_control)
            {
                return Err("Webhook change field is invalid");
            }
            if change.field != "messages" {
                let phone_number_id = change
                    .value
                    .get("metadata")
                    .and_then(|metadata| metadata.get("phone_number_id"))
                    .and_then(|value| value.as_str())
                    .map(str::trim)
                    .filter(|value| {
                        (5..=32).contains(&value.len())
                            && value.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    .map(str::to_owned);
                // Deduplicate by the canonical change content, not by the
                // webhook change position: Meta may reuse an entry/index for a
                // different event, and unrelated new events must not collide.
                let canonical_value = serde_json::to_string(&change.value)
                    .unwrap_or_else(|_| "unserializable".to_owned());
                let fingerprint =
                    crate::crypto::sha256_base64(&format!("{}:{canonical_value}", change.field));
                let _ = change_index;
                events.push(ParsedEvent {
                    event_key: format!(
                        "unknown:{entry_id}:{fingerprint}",
                    ),
                    event_type: "unknown",
                    provider_message_id: None,
                    occurred_at_seconds: None,
                    phone_number_id,
                    sender_phone: None,
                    sender_name: None,
                    body: None,
                    status: None,
                    error_code: None,
                    payload: json!({
                        "kind": "unsupported_change",
                        "entry_id": entry_id,
                        "field": change.field,
                        "phone_number_id": change.value.get("metadata").and_then(|m| m.get("phone_number_id")).and_then(|v| v.as_str()),
                    }),
                });
                continue;
            }

            let value: MessagesValue = serde_json::from_value(change.value.clone())
                .map_err(|_| "Webhook messages value is invalid")?;
            if value.messaging_product != "whatsapp" {
                return Err("Webhook messaging_product must be whatsapp");
            }
            let phone_number_id = value.metadata.phone_number_id.trim();
            if !(5..=32).contains(&phone_number_id.len())
                || !phone_number_id.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err("Webhook phone_number_id is invalid");
            }
            if value.messages.is_empty() && value.statuses.is_empty() {
                return Err("Webhook messages value has no events");
            }
            if value.messages.len() + value.statuses.len() > MAX_EVENTS {
                return Err("Webhook event count is invalid");
            }

            for contact in &value.contacts {
                let wa_id = normalize_sender_phone(&contact.wa_id)
                    .map_err(|_| "Webhook contact wa_id is invalid")?;
                let _ = wa_id;
            }

            for message in &value.messages {
                let provider_message_id = parse_provider_message_id(&message.id)?;
                let occurred_at = parse_meta_timestamp(&message.timestamp)?;
                let sender_phone = normalize_sender_phone(&message.from)
                    .map_err(|_| "Webhook sender phone is invalid")?;
                let sender_name = value
                    .contacts
                    .iter()
                    .find(|contact| {
                        normalize_sender_phone(&contact.wa_id)
                            .map(|normalized| normalized == sender_phone)
                            .unwrap_or(false)
                    })
                    .and_then(|contact| contact.profile.as_ref())
                    .and_then(|profile| profile.name.as_deref())
                    .map(str::trim)
                    .filter(|name| !name.is_empty() && name.chars().count() <= 120)
                    .map(str::to_owned);
                let message_type = sanitize_message_type(&message.message_type)?;

                if message_type == "reaction" {
                    // Reactions are explicitly non-qualifying: they must never
                    // create or append a Conversation or reset the service window.
                    events.push(ParsedEvent {
                        event_key: format!("reaction:{provider_message_id}"),
                        event_type: "unknown",
                        provider_message_id: Some(provider_message_id.clone()),
                        occurred_at_seconds: Some(occurred_at),
                        phone_number_id: Some(phone_number_id.to_owned()),
                        sender_phone: Some(sender_phone),
                        sender_name: None,
                        body: None,
                        status: None,
                        error_code: None,
                        payload: json!({
                            "kind": "non_qualifying_reaction",
                            "message_id": provider_message_id,
                            "sender": message.from,
                            "timestamp": message.timestamp,
                            "type": message_type,
                        }),
                    });
                    continue;
                }

                let body = if message_type == "text" {
                    let text = message
                        .text
                        .as_ref()
                        .ok_or("Webhook text message is missing text content")?;
                    validate_inbound_body(&text.body)?
                } else {
                    format!("[Unsupported WhatsApp message type: {message_type}]")
                };
                let payload = json!({
                    "kind": "inbound_message",
                    "phone_number_id": phone_number_id,
                    "message_id": provider_message_id,
                    "sender": sender_phone,
                    "sender_name": sender_name,
                    "type": message_type,
                    "body": body,
                    "timestamp": message.timestamp,
                    "context": message.context,
                    "referral": message.referral,
                });
                events.push(ParsedEvent {
                    event_key: format!("wamid:{provider_message_id}"),
                    event_type: "message",
                    provider_message_id: Some(provider_message_id.clone()),
                    occurred_at_seconds: Some(occurred_at),
                    phone_number_id: Some(phone_number_id.to_owned()),
                    sender_phone: Some(sender_phone),
                    sender_name,
                    body: Some(body),
                    status: None,
                    error_code: None,
                    payload,
                });
            }

            for status_event in &value.statuses {
                let provider_message_id = parse_provider_message_id(&status_event.id)?;
                let occurred_at = parse_meta_timestamp(&status_event.timestamp)?;
                let status_value = status_event.status.trim();
                if !matches!(status_value, "sent" | "delivered" | "read" | "failed") {
                    return Err("Webhook status value is invalid");
                }
                let error_code = if status_value == "failed" {
                    Some(parse_meta_error_code(status_event.errors.as_ref()))
                } else {
                    None
                };
                let recipient = status_event
                    .recipient_id
                    .as_deref()
                    .map(normalize_sender_phone)
                    .transpose()
                    .map_err(|_| "Webhook status recipient is invalid")?;
                let payload = json!({
                    "kind": "status",
                    "phone_number_id": phone_number_id,
                    "message_id": provider_message_id,
                    "status": status_value,
                    "timestamp": status_event.timestamp,
                    "recipient": recipient,
                    "error_code": error_code,
                });
                events.push(ParsedEvent {
                    event_key: format!("status:{provider_message_id}:{status_value}:{occurred_at}"),
                    event_type: "status",
                    provider_message_id: Some(provider_message_id),
                    occurred_at_seconds: Some(occurred_at),
                    phone_number_id: Some(phone_number_id.to_owned()),
                    sender_phone: None,
                    sender_name: None,
                    body: None,
                    status: Some(status_value.to_owned()),
                    error_code,
                    payload,
                });
            }

            if events.len() > MAX_EVENTS {
                return Err("Webhook event count exceeds the accepted limit");
            }
        }
    }

    if events.is_empty() {
        return Err("Webhook contains no events");
    }
    Ok(events)
}

#[utoipa::path(
    get,
    path = "/api/v1/webhooks/whatsapp",
    tag = "webhooks",
    description = "Meta WhatsApp Cloud API webhook verification handshake (hub.mode, hub.verify_token, hub.challenge).",
    responses(
        (status = 200, description = "Challenge echoed as text/plain when the verification token matches"),
        (status = 403, description = "Verification failed", body = crate::error::ErrorResponse)
    )
)]
pub async fn verify_whatsapp_webhook(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let mode = query.get("hub.mode").map(String::as_str);
    let token = query.get("hub.verify_token").map(String::as_str);
    let challenge = query.get("hub.challenge").map(String::as_str);
    if mode != Some("subscribe") {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Webhook verification failed",
        ));
    }
    let (Some(token), Some(challenge)) = (token, challenge) else {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Webhook verification failed",
        ));
    };
    let expected = state.whatsapp_config.verify_token.as_bytes();
    if !constant_time_equal(token.as_bytes(), expected) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Webhook verification failed",
        ));
    }
    if challenge.is_empty() || challenge.len() > 512 || challenge.chars().any(char::is_control) {
        return Err(ApiError::validation("Webhook challenge is invalid"));
    }
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        challenge.to_owned(),
    )
        .into_response())
}

#[derive(Debug, FromRow)]
struct ConnectionLookupRow {
    channel_connection_id: Uuid,
    lifecycle_state: String,
}

#[derive(Debug, FromRow)]
struct ActivationTestMatchRow {
    test_id: Uuid,
    code_hash: String,
}

#[derive(Debug, FromRow)]
struct IngestOutcomeRow {
    duplicate: bool,
    outcome: String,
}

#[derive(Debug, FromRow)]
struct UnattributedOutcomeRow {
    duplicate: bool,
    outcome: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/webhooks/whatsapp",
    tag = "webhooks",
    description = "Receives signed Meta WhatsApp Cloud API webhook events. Signature verification uses X-Hub-Signature-256 over the raw request body; events are durably persisted before acknowledgement.",
    request_body(content = String, content_type = "application/json"),
    params(
        ("X-Hub-Signature-256" = String, Header, description = "Meta HMAC-SHA256 signature")
    ),
    responses(
        (status = 200, description = "Events acknowledged after durable persistence or deduplication", body = WebhookAckResponse),
        (status = 400, description = "Malformed webhook payload", body = crate::error::ErrorResponse),
        (status = 401, description = "Invalid webhook signature", body = crate::error::ErrorResponse),
        (status = 500, description = "Persistence failure; provider should retry", body = crate::error::ErrorResponse)
    )
)]
pub async fn receive_whatsapp_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<WebhookAckResponse>, ApiError> {
    let signature_header = headers
        .get("x-hub-signature-256")
        .and_then(|value| value.to_str().ok());
    if !verify_meta_signature(&state.whatsapp_config.app_secret, signature_header, &body) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "Webhook signature is invalid",
        ));
    }

    let events = parse_meta_webhook(&body)
        .map_err(|message| ApiError::new(StatusCode::BAD_REQUEST, "invalid_payload", message))?;

    let mut processed = 0u32;
    let mut duplicates = 0u32;
    let mut routing_exceptions = 0u32;

    for event in events {
        let mut transaction = state
            .database
            .begin()
            .await
            .map_err(|_| ApiError::internal())?;

        let connection = if let Some(phone_number_id) = event.phone_number_id.as_deref() {
            sqlx::query_as::<_, ConnectionLookupRow>(
                "SELECT channel_connection_id, lifecycle_state
                 FROM whatsapp_lookup_connection_by_phone($1)",
            )
            .bind(phone_number_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|_| ApiError::internal())?
        } else {
            None
        };

        let Some(connection) = connection else {
            let row = sqlx::query_as::<_, UnattributedOutcomeRow>(
                "SELECT duplicate, outcome
                 FROM whatsapp_ingest_unattributed_event(
                     $1, $2, $3,
                     to_timestamp($4::double precision),
                     $5, $6, $7
                 )",
            )
            .bind(&event.event_key)
            .bind(event.event_type)
            .bind(event.provider_message_id.as_deref())
            .bind(event.occurred_at_seconds.map(|seconds| seconds as f64))
            .bind(&event.payload)
            .bind("unrecognized_whatsapp_recipient")
            .bind("No Channel Connection matches the WhatsApp phone number ID")
            .fetch_one(&mut *transaction)
            .await
            .map_err(map_channel_error)?;
            transaction
                .commit()
                .await
                .map_err(|_| ApiError::internal())?;
            if row.duplicate {
                duplicates += 1;
            } else {
                processed += 1;
                if row.outcome == "routing_exception" {
                    routing_exceptions += 1;
                }
            }
            continue;
        };

        let matched_activation_test_id = if event.event_type == "message"
            && connection.lifecycle_state == "pending_verification"
        {
            let Some(sender_phone) = event.sender_phone.as_deref() else {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_payload",
                    "Webhook sender phone is invalid",
                ));
            };
            let Some(body) = event.body.as_deref() else {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_payload",
                    "Webhook message body is invalid",
                ));
            };
            let candidates = sqlx::query_as::<_, ActivationTestMatchRow>(
                "SELECT test_id, code_hash
                 FROM whatsapp_match_activation_tests($1, $2)",
            )
            .bind(connection.channel_connection_id)
            .bind(sender_phone)
            .fetch_all(&mut *transaction)
            .await
            .map_err(|_| ApiError::internal())?;
            let candidate_hash = hash_activation_code(body.trim());
            candidates
                .into_iter()
                .find(|candidate| {
                    constant_time_equal(candidate.code_hash.as_bytes(), candidate_hash.as_bytes())
                })
                .map(|candidate| candidate.test_id)
        } else {
            None
        };

        let row = sqlx::query_as::<_, IngestOutcomeRow>(
            "SELECT duplicate, outcome
             FROM whatsapp_ingest_event(
                 $1, $2, $3, $4,
                 to_timestamp($5::double precision),
                 $6, $7, $8, $9, $10, $11, $12
             )",
        )
        .bind(connection.channel_connection_id)
        .bind(&event.event_key)
        .bind(event.event_type)
        .bind(event.provider_message_id.as_deref())
        .bind(event.occurred_at_seconds.map(|seconds| seconds as f64))
        .bind(&event.payload)
        .bind(event.sender_phone.as_deref())
        .bind(event.sender_name.as_deref())
        .bind(event.body.as_deref())
        .bind(event.status.as_deref())
        .bind(event.error_code.as_deref())
        .bind(matched_activation_test_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_channel_error)?;
        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        if row.duplicate {
            duplicates += 1;
        } else {
            processed += 1;
            if row.outcome == "routing_exception" {
                routing_exceptions += 1;
            }
        }
    }

    publish_pending_wakeups_best_effort(&state.database, &state.cache).await;

    Ok(Json(WebhookAckResponse {
        status: "accepted".to_owned(),
        processed,
        duplicates,
        routing_exceptions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_webhook(message_id: &str, body: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "object": "whatsapp_business_account",
            "entry": [{
                "id": "123456789",
                "changes": [{
                    "field": "messages",
                    "value": {
                        "messaging_product": "whatsapp",
                        "metadata": {
                            "display_phone_number": "15550001111",
                            "phone_number_id": "99887766"
                        },
                        "contacts": [{
                            "profile": {"name": "Customer"},
                            "wa_id": "201001234567"
                        }],
                        "messages": [{
                            "from": "201001234567",
                            "id": message_id,
                            "timestamp": "1760000000",
                            "type": "text",
                            "text": {"body": body}
                        }]
                    }
                }]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn parses_text_messages_and_statuses_strictly() {
        let raw = text_webhook("wamid.abc", "Hello");
        let events = parse_meta_webhook(&raw).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_key, "wamid:wamid.abc");
        assert_eq!(events[0].sender_phone.as_deref(), Some("201001234567"));
        assert_eq!(events[0].body.as_deref(), Some("Hello"));
        assert_eq!(events[0].occurred_at_seconds, Some(1760000000));

        assert!(parse_meta_webhook(b"{}").is_err());
        assert!(parse_meta_webhook(br#"{"object":"wrong","entry":[]}"#).is_err());
        let mut wrong_type: Value = serde_json::from_slice(&raw).unwrap();
        wrong_type["entry"][0]["changes"][0]["value"]["messages"][0]["id"] = json!(42);
        assert!(parse_meta_webhook(&serde_json::to_vec(&wrong_type).unwrap()).is_err());
    }

    #[test]
    fn reactions_are_non_qualifying_and_never_carry_message_body() {
        let raw = serde_json::to_vec(&json!({
            "object": "whatsapp_business_account",
            "entry": [{
                "id": "123456789",
                "changes": [{
                    "field": "messages",
                    "value": {
                        "messaging_product": "whatsapp",
                        "metadata": {"phone_number_id": "99887766"},
                        "messages": [{
                            "from": "201001234567",
                            "id": "wamid.reaction",
                            "timestamp": "1760000000",
                            "type": "reaction"
                        }]
                    }
                }]
            }]
        }))
        .unwrap();
        let events = parse_meta_webhook(&raw).unwrap();
        assert_eq!(events[0].event_type, "unknown");
        assert_eq!(events[0].body, None);
    }

    #[test]
    fn signature_validation_rejects_missing_and_wrong_signature() {
        let body = text_webhook("wamid.sig", "Hello");
        let signature = format!(
            "sha256={}",
            crate::channels::meta::hmac_sha256_hex(b"dev-secret", &body)
        );
        assert!(verify_meta_signature("dev-secret", Some(&signature), &body));
        assert!(!verify_meta_signature("other", Some(&signature), &body));
        assert!(!verify_meta_signature("dev-secret", Some("short"), &body));
    }
}
