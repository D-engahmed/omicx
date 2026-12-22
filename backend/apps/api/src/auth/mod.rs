pub mod handlers;
pub mod middleware;

use std::sync::Arc;

use axum::http::HeaderMap;
use omicx_runtime::cache::Cache;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::audit;
use crate::crypto::{generate_opaque_token, sha256_base64};
use crate::error::ApiError;
use crate::identity::password::PasswordService;
use crate::identity::validation::{normalize_email, validate_password};
use crate::identity::{
    self, AccountProfile, TOKEN_PURPOSE_EMAIL_VERIFICATION, TOKEN_PURPOSE_PASSWORD_RESET,
};
use crate::memberships::MembershipSummary;
use crate::outbox::{
    OUTBOX_KIND_EMAIL_VERIFICATION, OUTBOX_KIND_PASSWORD_RESET, OutboxCipher, OutboxPayload,
    enqueue_email,
};
use crate::rate_limit::{RateLimitAction, enforce_rate_limit};

pub const SESSION_COOKIE_NAME: &str = "__Host-omicx_session";
pub const EMAIL_VERIFICATION_TTL_SECONDS: i64 = 24 * 60 * 60;
pub const PASSWORD_RESET_TTL_SECONDS: i64 = 30 * 60;

#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub public_url: String,
    pub allowed_origins: Vec<String>,
    pub session_idle_timeout_seconds: u64,
    pub session_absolute_timeout_seconds: u64,
}

impl SecurityConfig {
    pub fn new(
        public_url: impl Into<String>,
        mut allowed_origins: Vec<String>,
        session_idle_timeout_seconds: u64,
        session_absolute_timeout_seconds: u64,
    ) -> Self {
        let public_url = public_url.into();
        if !allowed_origins.iter().any(|origin| origin == &public_url) {
            allowed_origins.push(public_url.clone());
        }
        allowed_origins.sort();
        allowed_origins.dedup();
        Self {
            public_url,
            allowed_origins,
            session_idle_timeout_seconds,
            session_absolute_timeout_seconds,
        }
    }

    pub fn is_allowed_origin(&self, origin: &str) -> bool {
        self.allowed_origins.iter().any(|allowed| allowed == origin)
    }
}

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_account_id: Uuid,
    pub session_id: Uuid,
    pub token_hash: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyEmailRequest {
    pub token: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResendVerificationRequest {
    pub email: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatusResponse {
    pub status: String,
}

impl StatusResponse {
    pub fn new(status: &str) -> Self {
        Self {
            status: status.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AcceptedResponse {
    pub status: String,
    pub message: String,
}

impl AcceptedResponse {
    fn generic(message: &str) -> Self {
        Self {
            status: "accepted".to_owned(),
            message: message.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccountSummary {
    pub id: Uuid,
    pub email: String,
    pub email_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MeResponse {
    pub account: AccountSummary,
    pub membership: Option<MembershipSummary>,
    /// Permissions evaluated by the server from the occupying Membership.
    /// The dashboard must use this list instead of trusting local role logic.
    pub permissions: Vec<crate::authorization::Permission>,
}

impl From<AccountProfile> for MeResponse {
    fn from(profile: AccountProfile) -> Self {
        let permissions = profile
            .membership
            .as_ref()
            .map(|membership| {
                use crate::authorization::Permission;
                [
                    Permission::ViewWorkspace,
                    Permission::ViewClientBusinesses,
                    Permission::ManageClientBusinesses,
                    Permission::ViewTeams,
                    Permission::ManageTeams,
                    Permission::ViewTeamMemberships,
                    Permission::ManageTeamMemberships,
                    Permission::ViewMemberships,
                    Permission::ManageMembershipRole,
                    Permission::ManageMembershipState,
                    Permission::ViewInvitations,
                    Permission::ManageInvitations,
                    Permission::ManageSupervisorAssignments,
                    Permission::AcceptInvitation,
                ]
                .into_iter()
                .filter(|permission| permission.is_allowed(membership.role))
                .collect()
            })
            .unwrap_or_default();
        Self {
            account: AccountSummary {
                id: profile.id,
                email: profile.email,
                email_verified: profile.email_verified,
            },
            membership: profile.membership,
            permissions,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoginOutcome {
    pub response: StatusResponse,
    pub session_token: String,
}

#[derive(Clone)]
pub struct AuthService {
    pool: PgPool,
    cache: Cache,
    password_service: PasswordService,
    outbox_cipher: Arc<OutboxCipher>,
    security: Arc<SecurityConfig>,
}

impl AuthService {
    pub fn new(
        pool: PgPool,
        cache: Cache,
        password_service: PasswordService,
        outbox_cipher: Arc<OutboxCipher>,
        security: Arc<SecurityConfig>,
    ) -> Self {
        Self {
            pool,
            cache,
            password_service,
            outbox_cipher,
            security,
        }
    }

    pub async fn register(
        &self,
        email_raw: &str,
        password: &str,
        source: &str,
    ) -> Result<AcceptedResponse, ApiError> {
        let normalized = normalize_email(email_raw);
        enforce_rate_limit(
            &self.cache,
            RateLimitAction::Register,
            normalized.as_ref().ok().map(|(_, value)| value.as_str()),
            source,
        )
        .await?;
        let (email, normalized_email) = normalized.map_err(ApiError::validation)?;
        validate_password(password).map_err(ApiError::validation)?;

        let password_hash = hash_password_offload(&self.password_service, password).await?;
        let user_account_id = Uuid::new_v4();
        let token = generate_opaque_token();
        let token_hash = sha256_base64(&token);

        let mut transaction = identity::begin_user_transaction(&self.pool, user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        match identity::insert_user_account(
            &mut transaction,
            user_account_id,
            &email,
            &normalized_email,
            &password_hash,
        )
        .await
        {
            Ok(()) => {
                identity::reissue_auth_token(
                    &mut transaction,
                    Uuid::new_v4(),
                    user_account_id,
                    TOKEN_PURPOSE_EMAIL_VERIFICATION,
                    &token_hash,
                    EMAIL_VERIFICATION_TTL_SECONDS,
                )
                .await
                .map_err(|_| ApiError::internal())?;

                enqueue_email(
                    &mut transaction,
                    &self.outbox_cipher,
                    OUTBOX_KIND_EMAIL_VERIFICATION,
                    user_account_id,
                    Some(user_account_id),
                    None,
                    &OutboxPayload {
                        recipient: email.clone(),
                        token,
                        organization_name: None,
                    },
                    i32::try_from(EMAIL_VERIFICATION_TTL_SECONDS)
                        .map_err(|_| ApiError::internal())?,
                )
                .await
                .map_err(|_| ApiError::internal())?;

                audit::record_event(
                    &mut transaction,
                    None,
                    "account_registration_accepted",
                    Some("user_account"),
                    Some(user_account_id),
                    "success",
                    serde_json::json!({}),
                )
                .await
                .map_err(|_| ApiError::internal())?;

                transaction
                    .commit()
                    .await
                    .map_err(|_| ApiError::internal())?;

                Ok(AcceptedResponse::generic(
                    "If this address can be registered, a verification email has been sent.",
                ))
            }
            Err(error) if is_unique_violation(&error) => {
                let _ = transaction.rollback().await;
                Ok(AcceptedResponse::generic(
                    "If this address can be registered, a verification email has been sent.",
                ))
            }
            Err(_) => {
                let _ = transaction.rollback().await;
                tracing::error!("registration transaction failed");
                Err(ApiError::internal())
            }
        }
    }

    pub async fn verify_email(
        &self,
        token: &str,
        source: &str,
    ) -> Result<StatusResponse, ApiError> {
        enforce_rate_limit(&self.cache, RateLimitAction::VerifyEmail, None, source).await?;

        if token.is_empty() || token.len() > 256 {
            return Err(ApiError::invalid_token());
        }

        let token_hash = sha256_base64(token);
        let verified = identity::consume_email_verification(&self.pool, &token_hash)
            .await
            .map_err(|_| ApiError::internal())?;

        if verified {
            Ok(StatusResponse::new("verified"))
        } else {
            Err(ApiError::invalid_token())
        }
    }

    pub async fn resend_verification(
        &self,
        email_raw: &str,
        source: &str,
    ) -> Result<AcceptedResponse, ApiError> {
        let normalized = normalize_email(email_raw);
        enforce_rate_limit(
            &self.cache,
            RateLimitAction::ResendVerification,
            normalized.as_ref().ok().map(|(_, value)| value.as_str()),
            source,
        )
        .await?;
        let (_, normalized_email) = normalized.map_err(ApiError::validation)?;

        let generic = AcceptedResponse::generic(
            "If an unverified account exists for this address, a new verification email has been sent.",
        );

        let Some(account) = identity::find_account_by_email(&self.pool, &normalized_email)
            .await
            .map_err(|_| ApiError::internal())?
        else {
            return Ok(generic);
        };

        if account.email_verified {
            return Ok(generic);
        }

        let token = generate_opaque_token();
        let token_hash = sha256_base64(&token);
        let mut transaction = identity::begin_user_transaction(&self.pool, account.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        identity::reissue_auth_token(
            &mut transaction,
            Uuid::new_v4(),
            account.user_account_id,
            TOKEN_PURPOSE_EMAIL_VERIFICATION,
            &token_hash,
            EMAIL_VERIFICATION_TTL_SECONDS,
        )
        .await
        .map_err(|_| ApiError::internal())?;

        enqueue_email(
            &mut transaction,
            &self.outbox_cipher,
            OUTBOX_KIND_EMAIL_VERIFICATION,
            account.user_account_id,
            Some(account.user_account_id),
            None,
            &OutboxPayload {
                recipient: account.email.clone(),
                token,
                organization_name: None,
            },
            i32::try_from(EMAIL_VERIFICATION_TTL_SECONDS).map_err(|_| ApiError::internal())?,
        )
        .await
        .map_err(|_| ApiError::internal())?;

        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        Ok(generic)
    }

    pub async fn login(
        &self,
        email_raw: &str,
        password: &str,
        source: &str,
    ) -> Result<LoginOutcome, ApiError> {
        let normalized_email = normalize_email(email_raw)
            .ok()
            .map(|(_, normalized)| normalized);

        enforce_rate_limit(
            &self.cache,
            RateLimitAction::Login,
            normalized_email.as_deref(),
            source,
        )
        .await?;

        if password.len() > 512 {
            return Err(ApiError::invalid_credentials());
        }

        let Some(normalized_email) = normalized_email else {
            verify_dummy_offload(&self.password_service, password).await?;
            return Err(ApiError::invalid_credentials());
        };

        if password.is_empty() {
            verify_dummy_offload(&self.password_service, password).await?;
            self.record_login_failure(None, &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        }

        let Some(account) = identity::find_login_account_by_email(&self.pool, &normalized_email)
            .await
            .map_err(|_| ApiError::internal())?
        else {
            verify_dummy_offload(&self.password_service, password).await?;
            self.record_login_failure(None, &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        };

        if !verify_password_offload(&self.password_service, password, &account.password_hash)
            .await?
        {
            self.record_login_failure(Some(account.user_account_id), &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        }

        if !account.email_verified {
            tracing::debug!(reason = "unverified", "login rejected");
            self.record_login_failure(Some(account.user_account_id), &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        }

        if matches!(account.membership_state.as_deref(), Some("suspended")) {
            tracing::debug!(reason = "suspended_membership", "login rejected");
            self.record_login_failure(Some(account.user_account_id), &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        }

        if let Some(state) = account.membership_state.as_deref()
            && state != "active"
        {
            tracing::debug!(reason = "invalid_membership_state", "login rejected");
            self.record_login_failure(Some(account.user_account_id), &normalized_email, source)
                .await;
            return Err(ApiError::invalid_credentials());
        }

        let session_token = generate_opaque_token();
        let token_hash = sha256_base64(&session_token);
        let absolute_seconds = i64::try_from(self.security.session_absolute_timeout_seconds)
            .map_err(|_| ApiError::internal())?;
        let mut transaction = identity::begin_user_transaction(&self.pool, account.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        identity::insert_session(
            &mut transaction,
            Uuid::new_v4(),
            account.user_account_id,
            &token_hash,
            absolute_seconds,
        )
        .await
        .map_err(|_| ApiError::internal())?;

        audit::record_event(
            &mut transaction,
            None,
            "login_succeeded",
            Some("user_account"),
            Some(account.user_account_id),
            "success",
            serde_json::json!({}),
        )
        .await
        .map_err(|_| ApiError::internal())?;

        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        Ok(LoginOutcome {
            response: StatusResponse::new("authenticated"),
            session_token,
        })
    }

    async fn record_login_failure(
        &self,
        account_id: Option<Uuid>,
        normalized_email: &str,
        source: &str,
    ) {
        let metadata = serde_json::json!({
            "email_hash": audit::hashed_identifier(normalized_email),
            "source_hash": audit::hashed_identifier(source)
        });
        if audit::record_unauthenticated_event(
            &self.pool,
            account_id,
            None,
            "login_failed",
            Some("user_account"),
            account_id,
            "failure",
            metadata,
        )
        .await
        .is_err()
        {
            tracing::error!("failed to write login failure audit event");
        }
    }

    pub async fn logout(&self, session_token: Option<&str>) -> Result<StatusResponse, ApiError> {
        if let Some(token) = session_token
            && !token.is_empty()
            && token.len() <= 256
        {
            let token_hash = sha256_base64(token);
            identity::revoke_session(&self.pool, &token_hash)
                .await
                .map_err(|_| ApiError::internal())?;
        }

        Ok(StatusResponse::new("logged_out"))
    }

    pub async fn current_account(&self, context: &AuthContext) -> Result<MeResponse, ApiError> {
        let mut transaction = identity::begin_user_transaction(&self.pool, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        let profile = identity::load_account_profile(&mut transaction, context.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        profile
            .map(MeResponse::from)
            .ok_or_else(ApiError::unauthorized)
    }

    pub async fn forgot_password(
        &self,
        email_raw: &str,
        source: &str,
    ) -> Result<AcceptedResponse, ApiError> {
        let normalized_email = normalize_email(email_raw)
            .ok()
            .map(|(_, normalized)| normalized);

        enforce_rate_limit(
            &self.cache,
            RateLimitAction::ForgotPassword,
            normalized_email.as_deref(),
            source,
        )
        .await?;

        let generic = AcceptedResponse::generic(
            "If an account exists for this address, a password reset email has been sent.",
        );

        let Some(normalized_email) = normalized_email else {
            return Ok(generic);
        };

        let Some(account) = identity::find_account_by_email(&self.pool, &normalized_email)
            .await
            .map_err(|_| ApiError::internal())?
        else {
            record_password_reset_request_failure(&self.pool, None, &normalized_email, source)
                .await;
            return Ok(generic);
        };

        if !account.email_verified {
            record_password_reset_request_failure(
                &self.pool,
                Some(account.user_account_id),
                &normalized_email,
                source,
            )
            .await;
            return Ok(generic);
        }

        let token = generate_opaque_token();
        let token_hash = sha256_base64(&token);
        let mut transaction = identity::begin_user_transaction(&self.pool, account.user_account_id)
            .await
            .map_err(|_| ApiError::internal())?;

        identity::reissue_auth_token(
            &mut transaction,
            Uuid::new_v4(),
            account.user_account_id,
            TOKEN_PURPOSE_PASSWORD_RESET,
            &token_hash,
            PASSWORD_RESET_TTL_SECONDS,
        )
        .await
        .map_err(|_| ApiError::internal())?;

        enqueue_email(
            &mut transaction,
            &self.outbox_cipher,
            OUTBOX_KIND_PASSWORD_RESET,
            account.user_account_id,
            Some(account.user_account_id),
            None,
            &OutboxPayload {
                recipient: account.email.clone(),
                token,
                organization_name: None,
            },
            i32::try_from(PASSWORD_RESET_TTL_SECONDS).map_err(|_| ApiError::internal())?,
        )
        .await
        .map_err(|_| ApiError::internal())?;

        audit::record_event(
            &mut transaction,
            None,
            "password_reset_requested",
            Some("user_account"),
            Some(account.user_account_id),
            "success",
            serde_json::json!({}),
        )
        .await
        .map_err(|_| ApiError::internal())?;

        transaction
            .commit()
            .await
            .map_err(|_| ApiError::internal())?;

        Ok(generic)
    }

    pub async fn reset_password(
        &self,
        token: &str,
        new_password: &str,
        source: &str,
    ) -> Result<StatusResponse, ApiError> {
        enforce_rate_limit(&self.cache, RateLimitAction::ResetPassword, None, source).await?;

        if token.is_empty() || token.len() > 256 {
            return Err(ApiError::invalid_token());
        }
        validate_password(new_password).map_err(ApiError::validation)?;

        let password_hash = hash_password_offload(&self.password_service, new_password).await?;
        let token_hash = sha256_base64(token);

        let reset = identity::reset_password_with_token(&self.pool, &token_hash, &password_hash)
            .await
            .map_err(|_| ApiError::internal())?;

        if reset {
            Ok(StatusResponse::new("password_reset"))
        } else {
            Err(ApiError::invalid_token())
        }
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(
        error,
        sqlx::Error::Database(database_error)
            if database_error.code().as_deref() == Some("23505")
    )
}

async fn record_password_reset_request_failure(
    pool: &PgPool,
    actor_account_id: Option<Uuid>,
    normalized_email: &str,
    source: &str,
) {
    let metadata = serde_json::json!({
        "email_hash": audit::hashed_identifier(normalized_email),
        "source_hash": audit::hashed_identifier(source)
    });
    if audit::record_unauthenticated_event(
        pool,
        actor_account_id,
        None,
        "password_reset_requested",
        Some("user_account"),
        actor_account_id,
        "failure",
        metadata,
    )
    .await
    .is_err()
    {
        tracing::error!("failed to write password reset request audit event");
    }
}

async fn hash_password_offload(
    service: &PasswordService,
    password: &str,
) -> Result<String, ApiError> {
    let service = service.clone();
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || service.hash_password(&password))
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(|_| ApiError::internal())
}

async fn verify_password_offload(
    service: &PasswordService,
    password: &str,
    stored_hash: &str,
) -> Result<bool, ApiError> {
    let service = service.clone();
    let password = password.to_owned();
    let stored_hash = stored_hash.to_owned();
    tokio::task::spawn_blocking(move || service.verify_password(&password, &stored_hash))
        .await
        .map_err(|_| ApiError::internal())
}

async fn verify_dummy_offload(service: &PasswordService, password: &str) -> Result<(), ApiError> {
    let service = service.clone();
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || service.verify_dummy(&password))
        .await
        .map_err(|_| ApiError::internal())
}

pub fn session_token_from_headers(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(axum::http::header::COOKIE) {
        let Ok(cookie_header) = value.to_str() else {
            continue;
        };
        for pair in cookie_header.split(';') {
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };
            if name.trim() == SESSION_COOKIE_NAME {
                let token = value.trim();
                if !token.is_empty() {
                    return Some(token.to_owned());
                }
            }
        }
    }
    None
}

pub fn build_session_cookie(token: &str, max_age_seconds: u64) -> String {
    format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={max_age_seconds}"
    )
}

pub fn build_clear_session_cookie() -> String {
    format!(
        "{SESSION_COOKIE_NAME}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT"
    )
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn session_cookie_uses_host_prefix_and_strict_attributes_without_domain() {
        let cookie = build_session_cookie("opaque-token", 43_200);

        assert_eq!(
            cookie,
            "__Host-omicx_session=opaque-token; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"
        );
        assert!(!cookie.to_ascii_lowercase().contains("domain="));
    }

    #[test]
    fn clear_session_cookie_preserves_security_attributes() {
        let cookie = build_clear_session_cookie();

        assert!(cookie.starts_with("__Host-omicx_session=;"));
        assert!(cookie.contains("Path=/"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Max-Age=0"));
        assert!(!cookie.to_ascii_lowercase().contains("domain="));
    }

    #[test]
    fn session_token_parser_reads_multiple_cookie_headers() {
        let mut headers = HeaderMap::new();
        headers.append(
            axum::http::header::COOKIE,
            HeaderValue::from_static("theme=dark; other=value"),
        );
        headers.append(
            axum::http::header::COOKIE,
            HeaderValue::from_static("__Host-omicx_session=token_123"),
        );

        assert_eq!(
            session_token_from_headers(&headers).as_deref(),
            Some("token_123")
        );
    }

    #[test]
    fn security_config_adds_public_url_and_deduplicates_origins() {
        let config = SecurityConfig::new(
            "https://app.omicx.example",
            vec![
                "https://app.omicx.example".to_owned(),
                "https://other.example".to_owned(),
            ],
            1_800,
            43_200,
        );

        assert_eq!(
            config.allowed_origins,
            vec![
                "https://app.omicx.example".to_owned(),
                "https://other.example".to_owned()
            ]
        );
        assert!(config.is_allowed_origin("https://app.omicx.example"));
        assert!(!config.is_allowed_origin("https://evil.example"));
    }
}
