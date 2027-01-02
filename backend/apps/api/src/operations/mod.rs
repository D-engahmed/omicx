pub mod handlers;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OperationsQueueResponse {
    pub client_business_id: Uuid,
    pub client_business_name: String,
    pub client_business_timezone: String,
    pub team_id: Uuid,
    pub team_name: String,
    pub open_count: i64,
    pub pending_count: i64,
    pub unassigned_open_count: i64,
    pub delayed_open_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OperationsConversationResponse {
    pub conversation_id: Uuid,
    pub client_business_id: Uuid,
    pub client_business_name: String,
    pub client_business_timezone: String,
    pub team_id: Uuid,
    pub team_name: String,
    pub channel_type: String,
    pub assigned_membership_id: Option<Uuid>,
    pub assigned_to_email: Option<String>,
    pub created_at: String,
    pub unassigned_since: Option<String>,
    pub latest_qualifying_inbound_at: Option<String>,
    pub is_unassigned: bool,
    pub is_delayed: bool,
    pub delayed_unassigned: bool,
    pub delayed_unanswered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AgentWorkloadResponse {
    pub client_business_id: Uuid,
    pub client_business_name: String,
    pub membership_id: Uuid,
    pub email: String,
    pub role: String,
    pub open_count: i64,
    pub pending_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OperationsLiveResponse {
    pub generated_at: String,
    pub queues: Vec<OperationsQueueResponse>,
    pub unassigned_conversations: Vec<OperationsConversationResponse>,
    pub delayed_conversations: Vec<OperationsConversationResponse>,
    pub agent_workload: Vec<AgentWorkloadResponse>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OperationsPeriodResponse {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ClientBusinessSummaryResponse {
    pub client_business_id: Uuid,
    pub client_business_name: String,
    pub timezone: String,
    pub lifecycle_state: String,
    pub period_start: String,
    pub period_end: String,
    pub conversation_count: i64,
    pub answered_conversation_count: i64,
    pub unanswered_conversation_count: i64,
    pub average_first_response_time_seconds: Option<f64>,
    pub delayed_conversation_count: i64,
    pub agent_workload: Vec<AgentWorkloadResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OperationsSummaryResponse {
    pub period: OperationsPeriodResponse,
    pub generated_at: String,
    pub client_businesses: Vec<ClientBusinessSummaryResponse>,
}
