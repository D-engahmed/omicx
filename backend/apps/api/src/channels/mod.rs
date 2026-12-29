pub mod credentials;
pub mod handlers;
pub mod meta;
pub mod validation;
pub mod webhook;
pub mod worker;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::ApiError;

pub const HOST_ORIGIN_HEADER: &str = "x-omicx-host-origin";
pub const VISITOR_TOKEN_HEADER: &str = "x-omicx-visitor-token";

#[derive(Debug, Clone, FromRow)]
pub struct ChannelRow {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub client_business_id: Uuid,
    pub channel_type: String,
    pub lifecycle_state: String,
    pub display_name: String,
    pub default_team_id: Uuid,
    pub public_id: Option<Uuid>,
    pub widget_display_name: Option<String>,
    pub widget_primary_color: Option<String>,
    pub widget_welcome_message: Option<String>,
    pub widget_logo_url: Option<String>,
    pub whatsapp_phone_number_id: Option<String>,
    pub whatsapp_waba_id: Option<String>,
    pub has_credentials: bool,
    pub activated_at: Option<String>,
    pub suspended_at: Option<String>,
    pub disconnected_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub const CHANNEL_SELECT_BY_ID_SQL: &str = "SELECT
    channel.id,
    channel.organization_id,
    channel.client_business_id,
    channel.channel_type,
    channel.lifecycle_state,
    channel.display_name,
    channel.default_team_id,
    channel.public_id,
    channel.widget_display_name,
    channel.widget_primary_color,
    channel.widget_welcome_message,
    channel.widget_logo_url,
    channel.whatsapp_phone_number_id,
    channel.whatsapp_waba_id,
    channel_has_credentials(channel.id) AS has_credentials,
    to_char(channel.activated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS activated_at,
    to_char(channel.suspended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS suspended_at,
    to_char(channel.disconnected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS disconnected_at,
    to_char(channel.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(channel.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
FROM channel_connections channel
WHERE channel.id = $1";

pub const CHANNEL_SELECT_LIST_SQL: &str = "SELECT
    channel.id,
    channel.organization_id,
    channel.client_business_id,
    channel.channel_type,
    channel.lifecycle_state,
    channel.display_name,
    channel.default_team_id,
    channel.public_id,
    channel.widget_display_name,
    channel.widget_primary_color,
    channel.widget_welcome_message,
    channel.widget_logo_url,
    channel.whatsapp_phone_number_id,
    channel.whatsapp_waba_id,
    channel_has_credentials(channel.id) AS has_credentials,
    to_char(channel.activated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS activated_at,
    to_char(channel.suspended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS suspended_at,
    to_char(channel.disconnected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS disconnected_at,
    to_char(channel.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    to_char(channel.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at
FROM channel_connections channel
ORDER BY channel.created_at DESC, channel.id DESC";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChannelHealthResponse {
    pub channel_id: Uuid,
    pub channel_type: String,
    pub lifecycle_state: String,
    pub health_state: String,
    pub checked_at: String,
    pub issues: Vec<String>,
    pub has_credentials: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ActivationTestResponse {
    pub id: Uuid,
    pub channel_type: String,
    pub test_recipient_phone: Option<String>,
    pub status: String,
    pub expires_at: String,
    pub code_received_at: Option<String>,
    pub completed_at: Option<String>,
    pub failure_code: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct ActivationTestRow {
    pub id: Uuid,
    pub channel_type: String,
    pub test_recipient_phone: Option<String>,
    pub status: String,
    pub expires_at: String,
    pub code_received_at: Option<String>,
    pub completed_at: Option<String>,
    pub failure_code: Option<String>,
    pub created_at: String,
}

impl From<ActivationTestRow> for ActivationTestResponse {
    fn from(row: ActivationTestRow) -> Self {
        Self {
            id: row.id,
            channel_type: row.channel_type,
            test_recipient_phone: row.test_recipient_phone,
            status: row.status,
            expires_at: row.expires_at,
            code_received_at: row.code_received_at,
            completed_at: row.completed_at,
            failure_code: row.failure_code,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChannelConnectionResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub client_business_id: Uuid,
    pub channel_type: String,
    pub lifecycle_state: String,
    pub display_name: String,
    pub default_team_id: Uuid,
    pub public_id: Option<Uuid>,
    pub widget_display_name: Option<String>,
    pub widget_primary_color: Option<String>,
    pub widget_welcome_message: Option<String>,
    pub widget_logo_url: Option<String>,
    pub whatsapp_phone_number_id: Option<String>,
    pub whatsapp_waba_id: Option<String>,
    pub has_credentials: bool,
    pub activated_at: Option<String>,
    pub suspended_at: Option<String>,
    pub disconnected_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub allowed_origins: Vec<String>,
    pub health_state: String,
    pub health_issues: Vec<String>,
    pub latest_activation_test: Option<ActivationTestResponse>,
}

pub fn compute_health(row: &ChannelRow, allowed_origins: &[String]) -> (String, Vec<String>) {
    let mut issues = Vec::new();
    let config_complete = if row.channel_type == "website_chat" {
        let widget_ready = row.widget_display_name.is_some()
            && row.widget_primary_color.is_some()
            && row.widget_welcome_message.is_some()
            && !allowed_origins.is_empty();
        if !widget_ready {
            issues.push("widget_configuration_incomplete".to_owned());
        }
        widget_ready
    } else {
        let credential_ready = row.has_credentials;
        let phone_ready = row.whatsapp_phone_number_id.is_some();
        let waba_ready = row.whatsapp_waba_id.is_some();
        if !credential_ready {
            issues.push("whatsapp_credentials_missing".to_owned());
        }
        if !phone_ready {
            issues.push("whatsapp_phone_number_id_missing".to_owned());
        }
        if !waba_ready {
            issues.push("whatsapp_waba_id_missing".to_owned());
        }
        credential_ready && phone_ready && waba_ready
    };

    let state = match row.lifecycle_state.as_str() {
        "disconnected" => "disconnected",
        "suspended" => "suspended",
        "pending_verification" => "pending_verification",
        "active" if config_complete => "healthy",
        "active" => "configuration_incomplete",
        "draft" if config_complete => "draft_ready",
        _ => "configuration_incomplete",
    };
    (state.to_owned(), issues)
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateChannelRequest {
    pub client_business_id: Uuid,
    pub channel_type: String,
    pub display_name: String,
    pub default_team_id: Uuid,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateChannelRequest {
    pub display_name: String,
    pub default_team_id: Uuid,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigureWebsiteChatRequest {
    pub widget_display_name: String,
    pub primary_color: String,
    pub welcome_message: String,
    #[serde(default)]
    pub logo_url: Option<String>,
    pub allowed_origins: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigureWhatsAppRequest {
    pub phone_number_id: String,
    pub waba_id: String,
    pub access_token: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StartVerificationRequest {
    #[serde(default)]
    pub test_recipient_phone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StartVerificationResponse {
    pub activation_test_id: Uuid,
    pub channel_type: String,
    pub expires_at: String,
    pub test_recipient_phone: Option<String>,
    pub activation_code: Option<String>,
    pub lifecycle_state: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChannelReasonRequest {
    pub reason_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicWidgetBootstrapResponse {
    pub public_id: Uuid,
    pub status: String,
    pub lifecycle_state: String,
    pub reason: Option<String>,
    pub display_name: Option<String>,
    pub primary_color: Option<String>,
    pub welcome_message: Option<String>,
    pub logo_url: Option<String>,
    pub allowed_origins: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicWidgetSessionRequest {
    #[serde(default)]
    pub visitor_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicWidgetSessionResponse {
    pub visitor_token: Option<String>,
    pub created: bool,
    pub is_test: bool,
    pub expires_at: String,
    pub conversation_id: Option<Uuid>,
    pub conversation_status: Option<String>,
    pub is_activation_test: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicWidgetMessage {
    pub id: Uuid,
    pub direction: String,
    pub author_type: String,
    pub body: String,
    pub delivery_status: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicWidgetMessagesResponse {
    pub conversation_id: Option<Uuid>,
    pub conversation_status: Option<String>,
    pub is_activation_test: bool,
    pub messages: Vec<PublicWidgetMessage>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicWidgetSendMessageRequest {
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicWidgetSendMessageResponse {
    pub conversation_id: Uuid,
    pub message: PublicWidgetMessage,
    pub conversation_status: String,
    pub is_activation_test: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebhookAckResponse {
    pub status: String,
    pub processed: u32,
    pub duplicates: u32,
    pub routing_exceptions: u32,
}

pub fn map_channel_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error {
        let code = database_error.code();
        let message = database_error.message();
        if message.contains("realtime_ticket_rate_limited") {
            return ApiError::rate_limited(60);
        }
        if let Some(mapped) = map_database_message(code.as_deref(), message) {
            return mapped;
        }
        return match code.as_deref() {
            Some("28000") => ApiError::unauthorized(),
            Some("42501") => ApiError::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "You do not have permission to perform this action",
            ),
            Some("P0002") => {
                ApiError::new(StatusCode::NOT_FOUND, "not_found", "Resource not found")
            }
            Some("23505") => ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "The request conflicts with existing data",
            ),
            Some("23514" | "22023") => {
                ApiError::validation("The request contains an invalid value")
            }
            Some("55000") => ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "The request conflicts with the current state",
            ),
            _ => ApiError::internal(),
        };
    }
    ApiError::internal()
}

fn map_database_message(code: Option<&str>, message: &str) -> Option<ApiError> {
    let (status, public_code, public_message) = match message {
        "invalid_session" => (
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Authentication is required",
        ),
        "active_membership_required" => (
            StatusCode::FORBIDDEN,
            "active_membership_required",
            "An active Organization Membership is required",
        ),
        "channel_management_forbidden" => (
            StatusCode::FORBIDDEN,
            "channel_management_forbidden",
            "Only an Owner or Administrator can configure channels",
        ),
        "client_business_not_found" => (
            StatusCode::NOT_FOUND,
            "not_found",
            "Client Business not found",
        ),
        "team_not_found" => (StatusCode::NOT_FOUND, "not_found", "Team not found"),
        "channel_not_found" => (StatusCode::NOT_FOUND, "not_found", "Channel not found"),
        "conversation_not_found" => (StatusCode::NOT_FOUND, "not_found", "Conversation not found"),
        "message_not_found" => (StatusCode::NOT_FOUND, "not_found", "Message not found"),
        "membership_not_found" => (StatusCode::NOT_FOUND, "not_found", "Membership not found"),
        "public_channel_not_found" => (
            StatusCode::NOT_FOUND,
            "not_found",
            "Website Chat connection not found",
        ),
        "origin_rejected" => (
            StatusCode::FORBIDDEN,
            "origin_rejected",
            "The Website Chat host origin is not allowed for this connection",
        ),
        "visitor_session_invalid" => (
            StatusCode::UNAUTHORIZED,
            "visitor_session_invalid",
            "The visitor session is invalid or expired",
        ),
        "channel_unavailable" => (
            StatusCode::CONFLICT,
            "channel_unavailable",
            "This Website Chat connection is currently unavailable",
        ),
        "channel_already_exists" => (
            StatusCode::CONFLICT,
            "channel_already_exists",
            "This Client Business already has a Channel Connection of this type",
        ),
        "whatsapp_number_already_connected" => (
            StatusCode::CONFLICT,
            "whatsapp_number_already_connected",
            "This WhatsApp phone number is already connected to another Channel Connection",
        ),
        "channel_configuration_incomplete" => (
            StatusCode::CONFLICT,
            "channel_configuration_incomplete",
            "Complete the channel configuration and active Client Business/Team requirements first",
        ),
        "channel_state_conflict" => (
            StatusCode::CONFLICT,
            "channel_state_conflict",
            "This action is not allowed in the channel's current lifecycle state",
        ),
        "channel_disconnected" => (
            StatusCode::CONFLICT,
            "channel_disconnected",
            "This Channel Connection is disconnected",
        ),
        "verification_required" => (
            StatusCode::CONFLICT,
            "verification_required",
            "Complete the channel activation test before activating",
        ),
        "channel_not_active" => (
            StatusCode::CONFLICT,
            "channel_not_active",
            "The Channel Connection is not active",
        ),
        "reply_window_closed" => (
            StatusCode::CONFLICT,
            "reply_window_closed",
            "The WhatsApp 24-hour customer service window is closed",
        ),
        "conversation_resolved" => (
            StatusCode::CONFLICT,
            "conversation_resolved",
            "Resolved conversations are terminal and cannot be changed",
        ),
        "conversation_already_assigned" => (
            StatusCode::CONFLICT,
            "conversation_already_assigned",
            "The conversation is already assigned to that handler",
        ),
        "conversation_already_unassigned" => (
            StatusCode::CONFLICT,
            "conversation_already_unassigned",
            "The conversation is already unassigned",
        ),
        "conversation_already_in_team" => (
            StatusCode::CONFLICT,
            "conversation_already_in_team",
            "The conversation already belongs to that Team",
        ),
        "message_not_retryable" => (
            StatusCode::CONFLICT,
            "message_not_retryable",
            "Only a failed or Delivery Unknown WhatsApp message can be retried",
        ),
        "message_not_skippable" => (
            StatusCode::CONFLICT,
            "message_not_skippable",
            "Only a failed or Delivery Unknown WhatsApp message can be skipped",
        ),
        "message_recovery_decision_recorded" => (
            StatusCode::CONFLICT,
            "message_recovery_decision_recorded",
            "This message already has a Skip and Continue decision and cannot be retried",
        ),
        "activation_test_reply_required" => (
            StatusCode::CONFLICT,
            "activation_test_reply_required",
            "Send an Agent reply in the activation test before resolving it",
        ),
        "invalid_conversation_handler" => (
            StatusCode::BAD_REQUEST,
            "invalid_conversation_handler",
            "The selected handler must be an active eligible member of the conversation Team",
        ),
        "conversation_claim_forbidden" => (
            StatusCode::FORBIDDEN,
            "conversation_claim_forbidden",
            "You need active Team Membership in this Team to claim this conversation",
        ),
        "conversation_management_forbidden" => (
            StatusCode::FORBIDDEN,
            "conversation_management_forbidden",
            "You are not authorized to manage this conversation",
        ),
        "conversation_reply_forbidden" => (
            StatusCode::FORBIDDEN,
            "conversation_reply_forbidden",
            "You are not an eligible active handler in this conversation Team",
        ),
        "assignment_required" => (
            StatusCode::FORBIDDEN,
            "assignment_required",
            "Claim or be assigned this conversation before sending or recovering messages",
        ),
        "invalid_message_body" => (
            StatusCode::BAD_REQUEST,
            "invalid_message_body",
            "Message text is required and must be at most 4096 characters",
        ),
        "client_business_inactive" => (
            StatusCode::CONFLICT,
            "client_business_inactive",
            "The Client Business is not active",
        ),
        "team_inactive" => (
            StatusCode::CONFLICT,
            "team_inactive",
            "The Team is not active",
        ),
        "invalid_reason_code" => (
            StatusCode::BAD_REQUEST,
            "validation_error",
            "A valid reason code is required",
        ),
        "invalid_allowed_origin"
        | "allowed_origin_required"
        | "duplicate_allowed_origin"
        | "channel_origin_limit"
        | "invalid_channel_display_name"
        | "invalid_widget_display_name"
        | "invalid_widget_primary_color"
        | "invalid_widget_welcome_message"
        | "invalid_widget_logo_url"
        | "invalid_whatsapp_phone_number_id"
        | "invalid_whatsapp_waba_id"
        | "invalid_channel_credentials"
        | "invalid_test_recipient_phone"
        | "invalid_activation_code"
        | "invalid_channel_type"
        | "invalid_conversation_status" => (
            StatusCode::BAD_REQUEST,
            "validation_error",
            "The request contains an invalid value",
        ),
        _ => return None,
    };
    let _ = code;
    Some(ApiError::new(status, public_code, public_message))
}
