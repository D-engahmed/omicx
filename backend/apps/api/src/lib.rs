pub mod audit;
pub mod auth;
pub mod authorization;
pub mod channels;
pub mod conversations;
pub mod crypto;
pub mod email;
pub mod error;
pub mod identity;
pub mod memberships;
pub mod operations;
pub mod organizations;
pub mod outbox;
pub mod rate_limit;
pub mod realtime;
pub mod workspace;

use std::any::Any;
use std::future::{Future, IntoFuture};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use omicx_runtime::cache::Cache;
use omicx_runtime::config::WhatsAppConfig;
use omicx_runtime::database;
use serde::Serialize;
use sqlx::PgPool;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer, ExposeHeaders};
use tower_http::set_header::SetResponseHeaderLayer;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

pub use error::{ApiError, ErrorBody, ErrorResponse};

use crate::auth::SecurityConfig;
use crate::auth::handlers as auth_handlers;
use crate::auth::middleware as auth_middleware;
use crate::channels::credentials::ChannelCredentialCipher;
use crate::email::EmailSender;
use crate::identity::password::PasswordService;
use crate::outbox::OutboxCipher;

pub const REQUEST_ID_HEADER: &str = "x-request-id";
pub const CORRELATION_ID_HEADER: &str = "x-correlation-id";

#[derive(Clone)]
pub struct AppState {
    pub database: PgPool,
    pub cache: Cache,
    pub request_timeout: Duration,
    pub security: Arc<SecurityConfig>,
    pub email_sender: Arc<dyn EmailSender>,
    pub outbox_cipher: Arc<OutboxCipher>,
    pub channel_credential_cipher: Arc<ChannelCredentialCipher>,
    pub whatsapp_config: Arc<WhatsAppConfig>,
    pub password_service: PasswordService,
    pub realtime: Arc<realtime::RealtimeState>,
}

#[derive(Clone, Debug)]
pub struct RequestContext {
    pub request_id: String,
    pub correlation_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LiveResponse {
    pub status: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReadinessChecks {
    pub database: String,
    pub cache: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReadyResponse {
    pub status: String,
    pub checks: ReadinessChecks,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "OMICX API",
        version = "0.1.0",
        description = "OMICX API. Step 02 secured identity, authentication, server-managed sessions, password recovery, encrypted outbox, and BPO Organization bootstrap. Step 03 adds Organization Workspace and Access Management. Step 04 adds Website Chat, WhatsApp Cloud API channel lifecycle, public widget delivery, conversation operations, durable outbound attempts, and Routing Exceptions. Step 05 adds durable Notifications and Realtime events. Step 06 adds Supervisor Operations and operational reporting.",
        license(name = "UNLICENSED")
    ),
    paths(
        health_live,
        health_ready,
        crate::auth::handlers::register,
        crate::auth::handlers::verify_email,
        crate::auth::handlers::resend_verification,
        crate::auth::handlers::login,
        crate::auth::handlers::logout,
        crate::auth::handlers::me,
        crate::auth::handlers::forgot_password,
        crate::auth::handlers::reset_password,
        crate::organizations::create_organization,
        crate::workspace::client_businesses::list_client_businesses,
        crate::workspace::client_businesses::create_client_business,
        crate::workspace::client_businesses::get_client_business,
        crate::workspace::client_businesses::update_client_business,
        crate::workspace::teams::list_all_teams,
        crate::workspace::teams::list_teams,
        crate::workspace::teams::create_team,
        crate::workspace::teams::get_team,
        crate::workspace::teams::update_team,
        crate::workspace::memberships::list_memberships,
        crate::workspace::memberships::get_membership,
        crate::workspace::memberships::update_membership_role,
        crate::workspace::memberships::update_membership_state,
        crate::workspace::memberships::patch_membership,
        crate::workspace::team_memberships::list_team_memberships,
        crate::workspace::team_memberships::assign_team_membership,
        crate::workspace::team_memberships::deactivate_team_membership,
        crate::workspace::supervisor_assignments::list_supervisor_assignments,
        crate::workspace::supervisor_assignments::assign_supervisor_client_business,
        crate::workspace::supervisor_assignments::remove_supervisor_client_business,
        crate::workspace::invitations::list_invitations,
        crate::workspace::invitations::create_invitation,
        crate::workspace::invitations::resend_invitation,
        crate::workspace::invitations::revoke_invitation,
        crate::workspace::invitations::preview_invitation,
        crate::workspace::invitations::accept_invitation,
        crate::channels::handlers::list_channels,
        crate::channels::handlers::create_channel,
        crate::channels::handlers::get_channel,
        crate::channels::handlers::update_channel,
        crate::channels::handlers::configure_website_chat,
        crate::channels::handlers::configure_whatsapp,
        crate::channels::handlers::start_verification,
        crate::channels::handlers::activate_website_chat,
        crate::channels::handlers::suspend_channel,
        crate::channels::handlers::resume_channel,
        crate::channels::handlers::disconnect_channel,
        crate::channels::handlers::channel_health,
        crate::channels::webhook::verify_whatsapp_webhook,
        crate::channels::webhook::receive_whatsapp_webhook,
        crate::channels::handlers::public_widget_bootstrap,
        crate::channels::handlers::public_widget_session,
        crate::channels::handlers::public_widget_messages,
        crate::channels::handlers::public_widget_send_message,
        crate::channels::handlers::public_widget_realtime_ticket,
        crate::realtime::list_notifications,
        crate::realtime::notification_unread_count,
        crate::realtime::mark_notification_read,
        crate::realtime::mark_all_notifications_read,
        crate::realtime::get_realtime_events,
        crate::realtime::realtime_health,
        crate::realtime::ws::staff_realtime_ws,
        crate::realtime::ws::visitor_realtime_ws,
        crate::conversations::handlers::list_conversations,
        crate::conversations::handlers::get_conversation,
        crate::conversations::handlers::list_conversation_messages,
        crate::conversations::handlers::claim_conversation,
        crate::conversations::handlers::assign_conversation,
        crate::conversations::handlers::return_conversation_to_queue,
        crate::conversations::handlers::transfer_conversation,
        crate::conversations::handlers::set_conversation_status,
        crate::conversations::handlers::send_conversation_reply,
        crate::conversations::handlers::retry_outbound_message,
        crate::conversations::handlers::skip_outbound_message,
        crate::conversations::handlers::list_routing_exceptions,
        crate::operations::handlers::get_live_operations,
        crate::operations::handlers::get_operations_summary
    ),
    components(schemas(
        LiveResponse,
        ReadyResponse,
        ReadinessChecks,
        ErrorResponse,
        ErrorBody,
        crate::auth::RegisterRequest,
        crate::auth::VerifyEmailRequest,
        crate::auth::ResendVerificationRequest,
        crate::auth::LoginRequest,
        crate::auth::ForgotPasswordRequest,
        crate::auth::ResetPasswordRequest,
        crate::auth::StatusResponse,
        crate::auth::AcceptedResponse,
        crate::auth::AccountSummary,
        crate::auth::MeResponse,
        crate::memberships::MembershipSummary,
        crate::memberships::MembershipRole,
        crate::memberships::MembershipState,
        crate::organizations::OrganizationSummary,
        crate::organizations::CreateOrganizationRequest,
        crate::organizations::OrganizationBootstrapResponse,
        crate::authorization::Permission,
        crate::workspace::ClientBusinessResponse,
        crate::workspace::CreateClientBusinessRequest,
        crate::workspace::UpdateClientBusinessRequest,
        crate::workspace::TeamResponse,
        crate::workspace::CreateTeamRequest,
        crate::workspace::UpdateTeamRequest,
        crate::workspace::MembershipResponse,
        crate::workspace::UpdateMembershipRoleRequest,
        crate::workspace::UpdateMembershipStateRequest,
        crate::workspace::PatchMembershipRequest,
        crate::workspace::TeamMembershipResponse,
        crate::workspace::AssignTeamMembershipRequest,
        crate::workspace::SupervisorAssignmentResponse,
        crate::workspace::AssignSupervisorRequest,
        crate::workspace::InvitationResponse,
        crate::workspace::CreateInvitationRequest,
        crate::workspace::PreviewInvitationRequest,
        crate::workspace::InvitationPreviewResponse,
        crate::workspace::AcceptInvitationRequest,
        crate::workspace::AcceptInvitationResponse,
        crate::workspace::WorkspaceOverviewResponse,
        crate::channels::ActivationTestResponse,
        crate::channels::ChannelHealthResponse,
        crate::channels::ChannelConnectionResponse,
        crate::channels::CreateChannelRequest,
        crate::channels::UpdateChannelRequest,
        crate::channels::ConfigureWebsiteChatRequest,
        crate::channels::ConfigureWhatsAppRequest,
        crate::channels::StartVerificationRequest,
        crate::channels::StartVerificationResponse,
        crate::channels::ChannelReasonRequest,
        crate::channels::PublicWidgetBootstrapResponse,
        crate::channels::PublicWidgetSessionRequest,
        crate::channels::PublicWidgetSessionResponse,
        crate::channels::PublicWidgetMessage,
        crate::channels::PublicWidgetMessagesResponse,
        crate::channels::PublicWidgetSendMessageRequest,
        crate::channels::PublicWidgetSendMessageResponse,
        crate::channels::WebhookAckResponse,
        crate::conversations::ConversationResponse,
        crate::conversations::MessageResponse,
        crate::conversations::OutboundAttemptResponse,
        crate::conversations::EligibleHandlerResponse,
        crate::conversations::ConversationDetailResponse,
        crate::conversations::AssignConversationRequest,
        crate::conversations::TransferConversationRequest,
        crate::conversations::SetConversationStatusRequest,
        crate::conversations::SendReplyRequest,
        crate::conversations::RoutingExceptionResponse,
        crate::realtime::NotificationResponse,
        crate::realtime::NotificationListResponse,
        crate::realtime::UnreadCountResponse,
        crate::realtime::MarkAllReadResponse,
        crate::realtime::RealtimeEventResponse,
        crate::realtime::RealtimeSyncResponse,
        crate::realtime::RealtimeHealthResponse,
        crate::realtime::WebsiteChatRealtimeTicketResponse,
        crate::realtime::WebsiteChatRealtimeEventResponse,
        crate::operations::OperationsLiveResponse,
        crate::operations::OperationsQueueResponse,
        crate::operations::OperationsConversationResponse,
        crate::operations::AgentWorkloadResponse,
        crate::operations::OperationsSummaryResponse,
        crate::operations::OperationsPeriodResponse,
        crate::operations::ClientBusinessSummaryResponse
    ))
)]
pub struct ApiDoc;

/// Returns the OpenAPI document plus the cookie authentication scheme used by
/// protected dashboard endpoints.
pub fn openapi_document() -> utoipa::openapi::OpenApi {
    let mut document = ApiDoc::openapi();
    if let Some(components) = document.components.as_mut() {
        components.add_security_scheme(
            "cookieAuth",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(
                crate::auth::SESSION_COOKIE_NAME,
            ))),
        );
    }
    document
}

#[utoipa::path(
    get,
    path = "/health/live",
    tag = "health",
    responses((status = 200, description = "API process is alive", body = LiveResponse))
)]
pub async fn health_live() -> Json<LiveResponse> {
    Json(LiveResponse {
        status: "ok".to_owned(),
    })
}

#[utoipa::path(
    get,
    path = "/health/ready",
    tag = "health",
    responses(
        (status = 200, description = "API is ready: PostgreSQL is reachable; Redis may be healthy or degraded", body = ReadyResponse),
        (status = 503, description = "API is not ready: PostgreSQL is unavailable", body = ReadyResponse)
    )
)]
pub async fn health_ready(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    // Check both dependencies independently so a Redis outage is reported
    // without hiding a PostgreSQL failure.
    let database_ok = database::health_check(&state.database).await.is_ok();
    let cache = state.cache.health_check().await;

    let (status_code, status) = if database_ok {
        (StatusCode::OK, "ready")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    };

    (
        status_code,
        Json(ReadyResponse {
            status: status.to_owned(),
            checks: ReadinessChecks {
                database: if database_ok { "ok" } else { "unavailable" }.to_owned(),
                cache: cache.as_str().to_owned(),
            },
        }),
    )
}

pub async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(openapi_document())
}

pub async fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse::new("not_found", "Resource not found")),
    )
        .into_response()
}

pub async fn method_not_allowed() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        Json(ErrorResponse::new(
            "method_not_allowed",
            "Method not allowed for this resource",
        )),
    )
        .into_response()
}

fn sanitize_header_id(value: Option<&HeaderValue>) -> Option<String> {
    let raw = value?.to_str().ok()?.trim();

    if raw.is_empty() || raw.len() > 128 {
        return None;
    }

    let valid = raw
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));

    valid.then(|| raw.to_owned())
}

async fn request_context(mut request: Request, next: Next) -> Response {
    let request_id = sanitize_header_id(request.headers().get(REQUEST_ID_HEADER))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let correlation_id = sanitize_header_id(request.headers().get(CORRELATION_ID_HEADER))
        .unwrap_or_else(|| request_id.clone());

    request.extensions_mut().insert(RequestContext {
        request_id: request_id.clone(),
        correlation_id: correlation_id.clone(),
    });

    let method = request.method().clone();
    // Only the path is logged: query strings, headers, and bodies can contain secrets.
    let path = request.uri().path().to_owned();
    let started = Instant::now();

    let mut response = next.run(request).await;
    let status = response.status();

    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        headers.insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
    if let Ok(value) = HeaderValue::from_str(&correlation_id) {
        headers.insert(HeaderName::from_static(CORRELATION_ID_HEADER), value);
    }

    tracing::info!(
        request_id = %request_id,
        correlation_id = %correlation_id,
        method = %method,
        path = %path,
        status = status.as_u16(),
        latency_ms = started.elapsed().as_millis() as u64,
        "request completed"
    );

    response
}

async fn request_timeout(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let request_id = request
        .extensions()
        .get::<RequestContext>()
        .map(|context| context.request_id.clone());

    match tokio::time::timeout(state.request_timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_) => {
            tracing::warn!(
                request_id = request_id.as_deref().unwrap_or("unknown"),
                "request exceeded configured timeout"
            );
            (
                StatusCode::REQUEST_TIMEOUT,
                Json(ErrorResponse::new("request_timeout", "Request timed out")),
            )
                .into_response()
        }
    }
}

fn handle_panic(_panic: Box<dyn Any + Send + 'static>) -> Response {
    tracing::error!("request handler panicked");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse::new(
            "internal_error",
            "Internal server error",
        )),
    )
        .into_response()
}

fn build_cors(origins: &[String]) -> CorsLayer {
    let allowed_origins = origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect::<Vec<_>>();

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed_origins))
        .allow_methods(AllowMethods::list([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ]))
        .allow_headers(AllowHeaders::list([
            header::ACCEPT,
            header::CONTENT_TYPE,
            HeaderName::from_static(REQUEST_ID_HEADER),
            HeaderName::from_static(CORRELATION_ID_HEADER),
            HeaderName::from_static("x-omicx-host-origin"),
            HeaderName::from_static("x-omicx-visitor-token"),
        ]))
        .expose_headers(ExposeHeaders::list([
            HeaderName::from_static(REQUEST_ID_HEADER),
            HeaderName::from_static(CORRELATION_ID_HEADER),
        ]))
        .allow_credentials(false)
        .max_age(Duration::from_secs(600))
}

fn security_header_layer(
    name: &'static str,
    value: &'static str,
) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(
        HeaderName::from_static(name),
        HeaderValue::from_static(value),
    )
}

pub fn build_router(state: AppState, cors_allowed_origins: &[String]) -> Router {
    let public_api = Router::new()
        .route("/api/v1/auth/register", post(auth_handlers::register))
        .route(
            "/api/v1/auth/verify-email",
            post(auth_handlers::verify_email),
        )
        .route(
            "/api/v1/auth/resend-verification",
            post(auth_handlers::resend_verification),
        )
        .route("/api/v1/auth/login", post(auth_handlers::login))
        .route("/api/v1/auth/logout", post(auth_handlers::logout))
        .route(
            "/api/v1/auth/password/forgot",
            post(auth_handlers::forgot_password),
        )
        .route(
            "/api/v1/auth/password/reset",
            post(auth_handlers::reset_password),
        )
        .route(
            "/api/v1/invitations/preview",
            post(crate::workspace::invitations::preview_invitation),
        )
        .route(
            "/api/v1/invitations/accept",
            post(crate::workspace::invitations::accept_invitation),
        )
        .route(
            "/api/v1/public/website-chat/{public_id}/bootstrap",
            get(crate::channels::handlers::public_widget_bootstrap),
        )
        .route(
            "/api/v1/public/website-chat/{public_id}/session",
            post(crate::channels::handlers::public_widget_session)
                .layer(DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/v1/public/website-chat/{public_id}/messages",
            get(crate::channels::handlers::public_widget_messages)
                .post(crate::channels::handlers::public_widget_send_message)
                .layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/v1/public/website-chat/{public_id}/realtime-ticket",
            post(crate::channels::handlers::public_widget_realtime_ticket)
                .layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/v1/public/website-chat/realtime",
            get(crate::realtime::ws::visitor_realtime_ws),
        )
        .route(
            "/api/v1/webhooks/whatsapp",
            get(crate::channels::webhook::verify_whatsapp_webhook)
                .post(crate::channels::webhook::receive_whatsapp_webhook)
                .layer(DefaultBodyLimit::max(256 * 1024)),
        );

    let protected_api = Router::new()
        .route("/api/v1/me", get(auth_handlers::me))
        .route(
            "/api/v1/organizations",
            post(organizations::create_organization),
        )
        .route(
            "/api/v1/client-businesses",
            get(crate::workspace::client_businesses::list_client_businesses)
                .post(crate::workspace::client_businesses::create_client_business),
        )
        .route(
            "/api/v1/client-businesses/{client_business_id}",
            get(crate::workspace::client_businesses::get_client_business)
                .patch(crate::workspace::client_businesses::update_client_business),
        )
        .route(
            "/api/v1/client-businesses/{client_business_id}/teams",
            get(crate::workspace::teams::list_teams).post(crate::workspace::teams::create_team),
        )
        .route(
            "/api/v1/teams",
            get(crate::workspace::teams::list_all_teams),
        )
        .route(
            "/api/v1/teams/{team_id}",
            get(crate::workspace::teams::get_team).patch(crate::workspace::teams::update_team),
        )
        .route(
            "/api/v1/teams/{team_id}/memberships",
            get(crate::workspace::team_memberships::list_team_memberships)
                .post(crate::workspace::team_memberships::assign_team_membership),
        )
        .route(
            "/api/v1/team-memberships/{team_membership_id}/deactivate",
            post(crate::workspace::team_memberships::deactivate_team_membership),
        )
        .route(
            "/api/v1/team-memberships/{team_membership_id}",
            delete(crate::workspace::team_memberships::deactivate_team_membership),
        )
        .route(
            "/api/v1/memberships",
            get(crate::workspace::memberships::list_memberships),
        )
        .route(
            "/api/v1/memberships/{membership_id}",
            get(crate::workspace::memberships::get_membership)
                .patch(crate::workspace::memberships::patch_membership),
        )
        .route(
            "/api/v1/memberships/{membership_id}/role",
            patch(crate::workspace::memberships::update_membership_role),
        )
        .route(
            "/api/v1/memberships/{membership_id}/state",
            patch(crate::workspace::memberships::update_membership_state),
        )
        .route(
            "/api/v1/invitations",
            get(crate::workspace::invitations::list_invitations)
                .post(crate::workspace::invitations::create_invitation),
        )
        .route(
            "/api/v1/invitations/{invitation_id}/resend",
            post(crate::workspace::invitations::resend_invitation),
        )
        .route(
            "/api/v1/invitations/{invitation_id}/revoke",
            post(crate::workspace::invitations::revoke_invitation),
        )
        .route(
            "/api/v1/supervisor-assignments",
            get(crate::workspace::supervisor_assignments::list_supervisor_assignments)
                .post(crate::workspace::supervisor_assignments::assign_supervisor_client_business),
        )
        .route(
            "/api/v1/supervisor-assignments/{membership_id}/{client_business_id}",
            delete(crate::workspace::supervisor_assignments::remove_supervisor_client_business),
        )
        .route(
            "/api/v1/channels",
            get(crate::channels::handlers::list_channels)
                .post(crate::channels::handlers::create_channel),
        )
        .route(
            "/api/v1/channels/{channel_id}",
            get(crate::channels::handlers::get_channel)
                .patch(crate::channels::handlers::update_channel),
        )
        .route(
            "/api/v1/channels/{channel_id}/website-chat",
            put(crate::channels::handlers::configure_website_chat),
        )
        .route(
            "/api/v1/channels/{channel_id}/whatsapp",
            put(crate::channels::handlers::configure_whatsapp),
        )
        .route(
            "/api/v1/channels/{channel_id}/verification",
            post(crate::channels::handlers::start_verification),
        )
        .route(
            "/api/v1/channels/{channel_id}/activate",
            post(crate::channels::handlers::activate_website_chat),
        )
        .route(
            "/api/v1/channels/{channel_id}/suspend",
            post(crate::channels::handlers::suspend_channel),
        )
        .route(
            "/api/v1/channels/{channel_id}/resume",
            post(crate::channels::handlers::resume_channel),
        )
        .route(
            "/api/v1/channels/{channel_id}/disconnect",
            post(crate::channels::handlers::disconnect_channel),
        )
        .route(
            "/api/v1/channels/{channel_id}/health",
            get(crate::channels::handlers::channel_health),
        )
        .route(
            "/api/v1/conversations",
            get(crate::conversations::handlers::list_conversations),
        )
        .route(
            "/api/v1/conversations/{conversation_id}",
            get(crate::conversations::handlers::get_conversation),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/messages",
            get(crate::conversations::handlers::list_conversation_messages)
                .post(crate::conversations::handlers::send_conversation_reply),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/messages/{message_id}/retry",
            post(crate::conversations::handlers::retry_outbound_message),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/messages/{message_id}/skip",
            post(crate::conversations::handlers::skip_outbound_message),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/claim",
            post(crate::conversations::handlers::claim_conversation),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/assign",
            post(crate::conversations::handlers::assign_conversation),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/return-to-queue",
            post(crate::conversations::handlers::return_conversation_to_queue),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/transfer",
            post(crate::conversations::handlers::transfer_conversation),
        )
        .route(
            "/api/v1/conversations/{conversation_id}/status",
            patch(crate::conversations::handlers::set_conversation_status),
        )
        .route(
            "/api/v1/routing-exceptions",
            get(crate::conversations::handlers::list_routing_exceptions),
        )
        .route(
            "/api/v1/operations/live",
            get(crate::operations::handlers::get_live_operations),
        )
        .route(
            "/api/v1/operations/summary",
            get(crate::operations::handlers::get_operations_summary),
        )
        .route(
            "/api/v1/notifications",
            get(crate::realtime::list_notifications),
        )
        .route(
            "/api/v1/notifications/unread-count",
            get(crate::realtime::notification_unread_count),
        )
        .route(
            "/api/v1/notifications/{notification_id}/read",
            post(crate::realtime::mark_notification_read),
        )
        .route(
            "/api/v1/notifications/read-all",
            post(crate::realtime::mark_all_notifications_read),
        )
        .route(
            "/api/v1/realtime/events",
            get(crate::realtime::get_realtime_events),
        )
        .route(
            "/api/v1/realtime/health",
            get(crate::realtime::realtime_health),
        )
        .route(
            "/api/v1/realtime/ws",
            get(crate::realtime::ws::staff_realtime_ws),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware::require_auth,
        ));

    Router::new()
        .route("/health/live", get(health_live))
        .route("/health/ready", get(health_ready))
        .route("/api/v1/openapi.json", get(openapi_json))
        .merge(public_api)
        .merge(protected_api)
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            request_timeout,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware::origin_validation,
        ))
        .layer(security_header_layer("x-content-type-options", "nosniff"))
        .layer(security_header_layer("x-frame-options", "DENY"))
        .layer(security_header_layer("referrer-policy", "no-referrer"))
        .layer(security_header_layer(
            "permissions-policy",
            "camera=(), microphone=(), geolocation=()",
        ))
        .layer(security_header_layer(
            "content-security-policy",
            "default-src 'none'; frame-ancestors 'none'",
        ))
        .layer(security_header_layer("cache-control", "no-store"))
        .layer(CatchPanicLayer::custom(handle_panic))
        .layer(build_cors(cors_allowed_origins))
        .layer(middleware::from_fn(request_context))
        .with_state(state)
}

/// Serves the API and stops accepting new work when `shutdown` resolves,
/// allowing in-flight requests a bounded grace period.
pub async fn serve_with_shutdown(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
    grace: Duration,
) -> Result<(), std::io::Error> {
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    let graceful = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let mut receiver = shutdown_rx;
        let _ = receiver.wait_for(|value| *value).await;
    });

    let mut server = std::pin::pin!(graceful.into_future());
    let mut shutdown = std::pin::pin!(shutdown);

    tokio::select! {
        result = &mut server => result,
        _ = &mut shutdown => {
            let _ = shutdown_tx.send(true);
            match tokio::time::timeout(grace, &mut server).await {
                Ok(result) => result,
                Err(_) => {
                    tracing::warn!(
                        grace_seconds = grace.as_secs(),
                        "graceful shutdown grace period elapsed; closing server"
                    );
                    Ok(())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_ids_are_sanitized_and_bounded() {
        assert_eq!(
            sanitize_header_id(Some(&HeaderValue::from_static("abc-123_XYZ.9"))),
            Some("abc-123_XYZ.9".to_owned())
        );
        assert_eq!(
            sanitize_header_id(Some(&HeaderValue::from_static("bad value"))),
            None
        );
        assert_eq!(
            sanitize_header_id(Some(&HeaderValue::from_static(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            ))),
            None
        );
        assert_eq!(sanitize_header_id(None), None);
    }

    #[test]
    fn error_response_has_consistent_shape() {
        let response = ErrorResponse::new("not_found", "Resource not found");
        let value = serde_json::to_value(response).expect("error response should serialize");
        assert_eq!(
            value,
            serde_json::json!({
                "error": {
                    "code": "not_found",
                    "message": "Resource not found"
                }
            })
        );
    }
}
