pub mod handlers;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConversationResponse {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub client_business_id: Uuid,
    pub channel_connection_id: Uuid,
    pub channel_type: String,
    pub channel_display_name: String,
    pub channel_lifecycle_state: String,
    pub team_id: Uuid,
    pub team_name: String,
    pub assigned_membership_id: Option<Uuid>,
    pub assigned_to_email: Option<String>,
    pub participant_type: String,
    pub participant_detail: Option<String>,
    pub status: String,
    pub is_activation_test: bool,
    pub last_inbound_at: Option<String>,
    pub whatsapp_reply_window_expires_at: Option<String>,
    pub whatsapp_window_open: bool,
    pub resolved_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub version: i64,
    pub last_message_body: Option<String>,
    pub last_message_direction: Option<String>,
    pub last_message_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MessageResponse {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub direction: String,
    pub author_type: String,
    pub author_email: Option<String>,
    pub body: String,
    pub provider_message_id: Option<String>,
    pub delivery_status: Option<String>,
    pub attempt_count: i32,
    pub queue_released_at: Option<String>,
    pub queue_release_reason: Option<String>,
    pub last_error_code: Option<String>,
    pub queued_at: Option<String>,
    pub accepted_at: Option<String>,
    pub sent_at: Option<String>,
    pub delivered_at: Option<String>,
    pub read_at: Option<String>,
    pub failed_at: Option<String>,
    pub delivery_unknown_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub can_retry: bool,
    pub can_skip: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutboundAttemptResponse {
    pub id: Uuid,
    pub message_id: Uuid,
    pub attempt_no: i32,
    pub state: String,
    pub provider_message_id: Option<String>,
    pub error_code: Option<String>,
    pub started_at: String,
    pub provider_accepted_at: Option<String>,
    pub finished_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EligibleHandlerResponse {
    pub membership_id: Uuid,
    pub email: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TransferableTeamResponse {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConversationDetailResponse {
    pub conversation: ConversationResponse,
    pub messages: Vec<MessageResponse>,
    pub attempts: Vec<OutboundAttemptResponse>,
    pub eligible_handlers: Vec<EligibleHandlerResponse>,
    pub transferable_teams: Vec<TransferableTeamResponse>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignConversationRequest {
    pub membership_id: Uuid,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TransferConversationRequest {
    pub team_id: Uuid,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetConversationStatusRequest {
    pub status: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SendReplyRequest {
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RoutingExceptionResponse {
    pub id: Uuid,
    pub organization_id: Option<Uuid>,
    pub client_business_id: Option<Uuid>,
    pub channel_connection_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
    pub reason_code: String,
    pub diagnostic: String,
    pub created_at: String,
    pub payload_purge_after: String,
}
