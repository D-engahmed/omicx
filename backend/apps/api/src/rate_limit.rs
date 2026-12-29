use omicx_runtime::cache::Cache;

use crate::crypto::sha256_base64;
use crate::error::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitAction {
    Register,
    Login,
    VerifyEmail,
    ResendVerification,
    ForgotPassword,
    ResetPassword,
    InvitationPreview,
    InvitationAccept,
    WebsiteChatBootstrap,
    WebsiteChatSession,
    WebsiteChatMessage,
    WebsiteChatPoll,
    WebsiteChatRealtimeTicket,
}

impl RateLimitAction {
    fn key(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Login => "login",
            Self::VerifyEmail => "verify_email",
            Self::ResendVerification => "resend_verification",
            Self::ForgotPassword => "forgot_password",
            Self::ResetPassword => "reset_password",
            Self::InvitationPreview => "invitation_preview",
            Self::InvitationAccept => "invitation_accept",
            Self::WebsiteChatBootstrap => "website_chat_bootstrap",
            Self::WebsiteChatSession => "website_chat_session",
            Self::WebsiteChatMessage => "website_chat_message",
            Self::WebsiteChatPoll => "website_chat_poll",
            Self::WebsiteChatRealtimeTicket => "website_chat_realtime_ticket",
        }
    }

    fn limits(self) -> Vec<RateLimitRule> {
        match self {
            Self::Register => vec![
                RateLimitRule::source(60, 60 * 60),
                RateLimitRule::account(10, 60 * 60),
            ],
            Self::Login => vec![
                RateLimitRule::source(120, 15 * 60),
                RateLimitRule::account(20, 15 * 60),
            ],
            Self::VerifyEmail => vec![RateLimitRule::source(120, 15 * 60)],
            Self::ResendVerification => vec![
                RateLimitRule::source(60, 60 * 60),
                RateLimitRule::account(5, 60 * 60),
            ],
            Self::ForgotPassword => vec![
                RateLimitRule::source(60, 60 * 60),
                RateLimitRule::account(5, 60 * 60),
            ],
            Self::ResetPassword => vec![RateLimitRule::source(60, 15 * 60)],
            Self::InvitationPreview => vec![RateLimitRule::source(120, 15 * 60)],
            Self::InvitationAccept => vec![RateLimitRule::source(60, 15 * 60)],
            Self::WebsiteChatBootstrap => vec![
                RateLimitRule::source(300, 15 * 60),
                RateLimitRule::account(3_000, 15 * 60),
            ],
            Self::WebsiteChatSession => vec![
                RateLimitRule::source(120, 15 * 60),
                RateLimitRule::account(600, 60 * 60),
            ],
            Self::WebsiteChatMessage => vec![
                RateLimitRule::source(120, 15 * 60),
                RateLimitRule::account(300, 15 * 60),
            ],
            Self::WebsiteChatPoll => vec![
                RateLimitRule::source(600, 15 * 60),
                RateLimitRule::account(3_000, 15 * 60),
            ],
            Self::WebsiteChatRealtimeTicket => vec![
                RateLimitRule::source(120, 15 * 60),
                RateLimitRule::account(300, 15 * 60),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RateLimitDimension {
    Source,
    Account,
}

impl RateLimitDimension {
    fn key(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Account => "account",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RateLimitRule {
    dimension: RateLimitDimension,
    limit: u64,
    window_seconds: u64,
}

impl RateLimitRule {
    const fn source(limit: u64, window_seconds: u64) -> Self {
        Self {
            dimension: RateLimitDimension::Source,
            limit,
            window_seconds,
        }
    }

    const fn account(limit: u64, window_seconds: u64) -> Self {
        Self {
            dimension: RateLimitDimension::Account,
            limit,
            window_seconds,
        }
    }
}

/// Checks every policy dimension for a sensitive action. Redis errors are
/// deliberately converted into a temporary-service failure: authentication
/// and recovery must fail closed rather than bypass their rate limits.
pub async fn enforce_rate_limit(
    cache: &Cache,
    action: RateLimitAction,
    account_identifier: Option<&str>,
    source_identifier: &str,
) -> Result<(), ApiError> {
    for rule in action.limits() {
        let raw_value = match rule.dimension {
            RateLimitDimension::Source => source_identifier,
            RateLimitDimension::Account => match account_identifier {
                Some(value) => value,
                None => continue,
            },
        };

        let key = rate_limit_key(action, rule.dimension, raw_value);

        let count = cache
            .increment_with_expiry(&key, rule.window_seconds)
            .await
            .map_err(|_| ApiError::service_unavailable())?;

        if count > rule.limit {
            return Err(ApiError::rate_limited(rule.window_seconds));
        }
    }

    Ok(())
}

fn rate_limit_key(
    action: RateLimitAction,
    dimension: RateLimitDimension,
    raw_value: &str,
) -> String {
    format!(
        "omicx:ratelimit:{}:{}:{}",
        action.key(),
        dimension.key(),
        sha256_base64(raw_value)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_never_include_raw_email_or_source_identifiers() {
        let email = "owner@example.com";
        let key = rate_limit_key(RateLimitAction::Login, RateLimitDimension::Account, email);

        assert_eq!(
            key,
            format!("omicx:ratelimit:login:account:{}", sha256_base64(email))
        );
        assert!(!key.contains(email));
    }

    #[test]
    fn every_sensitive_action_has_bounded_limits_with_source_budget() {
        for action in [
            RateLimitAction::Register,
            RateLimitAction::Login,
            RateLimitAction::VerifyEmail,
            RateLimitAction::ResendVerification,
            RateLimitAction::ForgotPassword,
            RateLimitAction::ResetPassword,
            RateLimitAction::InvitationPreview,
            RateLimitAction::InvitationAccept,
            RateLimitAction::WebsiteChatBootstrap,
            RateLimitAction::WebsiteChatSession,
            RateLimitAction::WebsiteChatMessage,
            RateLimitAction::WebsiteChatPoll,
        ] {
            let rules = action.limits();
            assert!(!rules.is_empty());
            assert!(
                rules
                    .iter()
                    .all(|rule| rule.limit > 0 && rule.window_seconds > 0)
            );
            assert!(
                rules
                    .iter()
                    .any(|rule| rule.dimension == RateLimitDimension::Source)
            );
        }
    }
}
