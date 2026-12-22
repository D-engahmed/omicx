use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use lettre::message::Mailbox;
use lettre::{Message, SmtpTransport, Transport};
use omicx_runtime::config::EmailConfig;
use thiserror::Error;
use tokio::sync::Mutex;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum EmailError {
    #[error("email sender is not configured correctly")]
    InvalidConfiguration,
    #[error("email delivery failed")]
    DeliveryFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailKind {
    Verification,
    PasswordReset,
    Invitation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedEmail {
    pub kind: EmailKind,
    pub to: String,
    pub token: String,
    pub link: String,
}

#[async_trait]
pub trait EmailSender: Send + Sync {
    async fn send_verification_email(&self, to: &str, token: &str) -> Result<(), EmailError>;
    async fn send_password_reset_email(&self, to: &str, token: &str) -> Result<(), EmailError>;

    async fn send_invitation_email(
        &self,
        _to: &str,
        _token: &str,
        _organization_name: &str,
    ) -> Result<(), EmailError> {
        Err(EmailError::DeliveryFailed)
    }
}

fn build_link(public_url: &str, path: &str, token: &str) -> String {
    format!(
        "{}/{}?token={}",
        public_url.trim_end_matches('/'),
        path.trim_start_matches('/'),
        token
    )
}

pub struct SmtpEmailSender {
    mailer: SmtpTransport,
    from: Mailbox,
    public_url: String,
}

impl SmtpEmailSender {
    pub fn new(config: &EmailConfig, public_url: &str) -> Result<Self, EmailError> {
        let from = config
            .from
            .parse::<Mailbox>()
            .map_err(|_| EmailError::InvalidConfiguration)?;

        let builder = SmtpTransport::from_url(&config.smtp_url)
            .map_err(|_| EmailError::InvalidConfiguration)?
            .timeout(Some(Duration::from_secs(config.timeout_seconds)));

        Ok(Self {
            mailer: builder.build(),
            from,
            public_url: public_url.to_owned(),
        })
    }

    async fn deliver(&self, to: &str, subject: &str, body: String) -> Result<(), EmailError> {
        let recipient = to
            .parse::<Mailbox>()
            .map_err(|_| EmailError::InvalidConfiguration)?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(recipient)
            .subject(subject)
            .body(body)
            .map_err(|_| EmailError::DeliveryFailed)?;
        let mailer = self.mailer.clone();

        match tokio::task::spawn_blocking(move || mailer.send(&message)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(EmailError::DeliveryFailed),
        }
    }
}

#[async_trait]
impl EmailSender for SmtpEmailSender {
    async fn send_verification_email(&self, to: &str, token: &str) -> Result<(), EmailError> {
        let link = build_link(&self.public_url, "/verify-email", token);
        let body = format!(
            "Welcome to OMICX.\n\nVerify your email address by opening this link:\n{link}\n\nThis link expires in 24 hours and can be used once.\nIf you did not create an OMICX account, you can ignore this email.\n"
        );
        self.deliver(to, "Verify your OMICX email address", body)
            .await
    }

    async fn send_password_reset_email(&self, to: &str, token: &str) -> Result<(), EmailError> {
        let link = build_link(&self.public_url, "/reset-password", token);
        let body = format!(
            "An OMICX password reset was requested for this account.\n\nReset your password by opening this link:\n{link}\n\nThis link expires in 30 minutes and can be used once.\nIf you did not request a password reset, you can ignore this email.\n"
        );
        self.deliver(to, "Reset your OMICX password", body).await
    }

    async fn send_invitation_email(
        &self,
        to: &str,
        token: &str,
        organization_name: &str,
    ) -> Result<(), EmailError> {
        let link = build_link(&self.public_url, "/accept-invitation", token);
        let body = format!(
            "You have been invited to join {organization_name} on OMICX.\n\nAccept the invitation by opening this link:\n{link}\n\nThis invitation expires in 7 days and can be used once.\nIf you were not expecting this invitation, you can ignore this email.\n"
        );
        self.deliver(to, "You have been invited to OMICX", body)
            .await
    }
}

#[derive(Clone, Default)]
pub struct CapturingEmailSender {
    messages: Arc<Mutex<Vec<CapturedEmail>>>,
    public_url: String,
}

impl CapturingEmailSender {
    pub fn new(public_url: impl Into<String>) -> Self {
        Self {
            messages: Arc::new(Mutex::new(Vec::new())),
            public_url: public_url.into(),
        }
    }

    pub async fn take_messages(&self) -> Vec<CapturedEmail> {
        let mut guard = self.messages.lock().await;
        std::mem::take(&mut *guard)
    }

    pub async fn messages(&self) -> Vec<CapturedEmail> {
        self.messages.lock().await.clone()
    }

    async fn capture(&self, kind: EmailKind, to: &str, token: &str, path: &str) {
        let link = build_link(&self.public_url, path, token);
        self.messages.lock().await.push(CapturedEmail {
            kind,
            to: to.to_owned(),
            token: token.to_owned(),
            link,
        });
    }
}

#[async_trait]
impl EmailSender for CapturingEmailSender {
    async fn send_verification_email(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.capture(EmailKind::Verification, to, token, "/verify-email")
            .await;
        Ok(())
    }

    async fn send_password_reset_email(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.capture(EmailKind::PasswordReset, to, token, "/reset-password")
            .await;
        Ok(())
    }

    async fn send_invitation_email(
        &self,
        to: &str,
        token: &str,
        _organization_name: &str,
    ) -> Result<(), EmailError> {
        self.capture(EmailKind::Invitation, to, token, "/accept-invitation")
            .await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_links_are_built_from_public_url_without_double_slashes() {
        let sender = CapturingEmailSender::new("https://app.omicx.example/");

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async {
            sender
                .send_verification_email("owner@example.com", "verify-token")
                .await
                .unwrap();
            sender
                .send_password_reset_email("owner@example.com", "reset-token")
                .await
                .unwrap();

            let messages = sender.messages().await;
            assert_eq!(messages.len(), 2);
            assert_eq!(
                messages[0].link,
                "https://app.omicx.example/verify-email?token=verify-token"
            );
            assert_eq!(
                messages[1].link,
                "https://app.omicx.example/reset-password?token=reset-token"
            );
            assert_eq!(messages[0].kind, EmailKind::Verification);
            assert_eq!(messages[1].kind, EmailKind::PasswordReset);
        });
    }

    #[test]
    fn smtp_sender_validates_configuration_without_connecting() {
        let config = EmailConfig {
            smtp_url: "smtps://user:secret@smtp.example.test:465".to_owned(),
            from: "OMICX <no-reply@omicx.example>".to_owned(),
            timeout_seconds: 10,
        };
        assert!(SmtpEmailSender::new(&config, "https://app.omicx.example").is_ok());

        let starttls = EmailConfig {
            smtp_url: "smtp://smtp.example.test:587?tls=required".to_owned(),
            ..config.clone()
        };
        assert!(SmtpEmailSender::new(&starttls, "https://app.omicx.example").is_ok());

        let invalid_from = EmailConfig {
            from: "not-an-email".to_owned(),
            ..config
        };
        assert_eq!(
            SmtpEmailSender::new(&invalid_from, "https://app.omicx.example")
                .err()
                .unwrap(),
            EmailError::InvalidConfiguration
        );
    }
}
