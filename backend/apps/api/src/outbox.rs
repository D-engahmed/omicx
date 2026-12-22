use std::fmt;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use omicx_runtime::config::EmailPayloadKeyConfig;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

use crate::email::EmailSender;

pub const OUTBOX_KIND_EMAIL_VERIFICATION: &str = "email_verification";
pub const OUTBOX_KIND_PASSWORD_RESET: &str = "password_reset";
pub const OUTBOX_KIND_ORGANIZATION_INVITATION: &str = "organization_invitation";

const DEFAULT_OUTBOX_RETRY_SECONDS: i32 = 30;

#[derive(Debug, Error)]
pub enum OutboxCryptoError {
    #[error("outbox ciphertext is invalid")]
    InvalidCiphertext,
    #[error("outbox payload belongs to an unknown key version")]
    KeyMismatch,
    #[error("outbox payload is invalid")]
    InvalidPayload,
    #[error("outbox encryption failed")]
    EncryptionFailed,
}

impl OutboxCryptoError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidCiphertext => "decryption_failed",
            Self::KeyMismatch => "key_version_unavailable",
            Self::InvalidPayload => "invalid_payload",
            Self::EncryptionFailed => "encryption_failed",
        }
    }
}

#[derive(Debug, Error)]
pub enum OutboxWorkerError {
    #[error("outbox worker database operation failed")]
    Database(#[from] sqlx::Error),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutboxPayload {
    pub recipient: String,
    pub token: String,
    #[serde(default)]
    pub organization_name: Option<String>,
}

impl fmt::Debug for OutboxPayload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OutboxPayload")
            .field("recipient", &"<redacted>")
            .field("token", &"<redacted>")
            .field("organization_name", &self.organization_name)
            .finish()
    }
}

#[derive(Clone)]
pub struct OutboxCipher {
    key_id: String,
    key: [u8; 32],
}

impl fmt::Debug for OutboxCipher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OutboxCipher")
            .field("key_id", &self.key_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl OutboxCipher {
    pub fn from_config(config: &EmailPayloadKeyConfig) -> Self {
        Self {
            key_id: config.key_id.clone(),
            key: config.key,
        }
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    fn aad(&self, kind: &str, context_id: Uuid) -> Vec<u8> {
        format!(
            "omicx-email-outbox-v1|{}|{}|{context_id}",
            self.key_id, kind
        )
        .into_bytes()
    }

    fn cipher(&self) -> Result<Aes256Gcm, OutboxCryptoError> {
        Aes256Gcm::new_from_slice(&self.key).map_err(|_| OutboxCryptoError::EncryptionFailed)
    }

    pub fn encrypt(
        &self,
        kind: &str,
        context_id: Uuid,
        payload: &OutboxPayload,
    ) -> Result<(Vec<u8>, Vec<u8>), OutboxCryptoError> {
        let plaintext =
            serde_json::to_vec(payload).map_err(|_| OutboxCryptoError::EncryptionFailed)?;
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = self
            .cipher()?
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plaintext,
                    aad: &self.aad(kind, context_id),
                },
            )
            .map_err(|_| OutboxCryptoError::EncryptionFailed)?;
        Ok((nonce.to_vec(), ciphertext))
    }

    pub fn decrypt(
        &self,
        key_id: &str,
        kind: &str,
        context_id: Uuid,
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> Result<OutboxPayload, OutboxCryptoError> {
        if key_id != self.key_id {
            return Err(OutboxCryptoError::KeyMismatch);
        }
        if nonce.len() != 12 {
            return Err(OutboxCryptoError::InvalidCiphertext);
        }
        let plaintext = self
            .cipher()?
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &self.aad(kind, context_id),
                },
            )
            .map_err(|_| OutboxCryptoError::InvalidCiphertext)?;
        let payload: OutboxPayload =
            serde_json::from_slice(&plaintext).map_err(|_| OutboxCryptoError::InvalidPayload)?;
        if payload.recipient.trim().is_empty()
            || payload.token.is_empty()
            || payload.token.len() > 512
        {
            return Err(OutboxCryptoError::InvalidPayload);
        }
        Ok(payload)
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn enqueue_email(
    transaction: &mut Transaction<'_, Postgres>,
    cipher: &OutboxCipher,
    kind: &str,
    context_id: Uuid,
    user_account_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    payload: &OutboxPayload,
    expires_in_seconds: i32,
) -> Result<Uuid, OutboxCryptoError> {
    let (nonce, ciphertext) = cipher.encrypt(kind, context_id, payload)?;
    sqlx::query_scalar::<_, Uuid>("SELECT email_outbox_enqueue($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(kind)
        .bind(context_id)
        .bind(user_account_id)
        .bind(organization_id)
        .bind(ciphertext)
        .bind(nonce)
        .bind(cipher.key_id())
        .bind(expires_in_seconds)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| OutboxCryptoError::EncryptionFailed)
}

#[derive(Debug, Clone, FromRow)]
pub struct OutboxJob {
    pub id: Uuid,
    pub kind: String,
    pub user_account_id: Option<Uuid>,
    pub organization_id: Option<Uuid>,
    pub context_id: Uuid,
    pub payload_ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub key_id: String,
    pub attempt_count: i32,
    pub max_attempts: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboxRunStats {
    pub claimed: u64,
    pub delivered: u64,
    pub retry_scheduled: u64,
    pub terminal_failed: u64,
}

#[allow(clippy::too_many_arguments)]
pub async fn process_outbox_batch(
    pool: &PgPool,
    sender: &dyn EmailSender,
    cipher: &OutboxCipher,
    worker_id: &str,
    batch_size: i32,
    lease_seconds: i32,
) -> Result<OutboxRunStats, OutboxWorkerError> {
    let jobs = sqlx::query_as::<_, OutboxJob>(
        "SELECT id, kind, user_account_id, organization_id, context_id,
                payload_ciphertext, nonce, key_id, attempt_count, max_attempts
         FROM email_outbox_claim($1, $2, $3)",
    )
    .bind(worker_id)
    .bind(batch_size)
    .bind(lease_seconds)
    .fetch_all(pool)
    .await?;

    let mut stats = OutboxRunStats {
        claimed: jobs.len() as u64,
        ..OutboxRunStats::default()
    };

    for job in jobs {
        let payload = match cipher.decrypt(
            &job.key_id,
            &job.kind,
            job.context_id,
            &job.nonce,
            &job.payload_ciphertext,
        ) {
            Ok(payload) => payload,
            Err(error) => {
                let _ = sqlx::query_scalar::<_, bool>(
                    "SELECT email_outbox_mark_failed($1, $2, $3, $4, TRUE)",
                )
                .bind(job.id)
                .bind(worker_id)
                .bind(error.code())
                .bind(DEFAULT_OUTBOX_RETRY_SECONDS)
                .fetch_one(pool)
                .await;
                stats.terminal_failed += 1;
                tracing::error!(
                    outbox_id = %job.id,
                    kind = %job.kind,
                    attempt = job.attempt_count,
                    error_code = error.code(),
                    "outbox message cannot be decrypted"
                );
                continue;
            }
        };

        let delivery = match job.kind.as_str() {
            OUTBOX_KIND_EMAIL_VERIFICATION => {
                sender
                    .send_verification_email(&payload.recipient, &payload.token)
                    .await
            }
            OUTBOX_KIND_PASSWORD_RESET => {
                sender
                    .send_password_reset_email(&payload.recipient, &payload.token)
                    .await
            }
            OUTBOX_KIND_ORGANIZATION_INVITATION => {
                sender
                    .send_invitation_email(
                        &payload.recipient,
                        &payload.token,
                        payload
                            .organization_name
                            .as_deref()
                            .unwrap_or("your organization"),
                    )
                    .await
            }
            _ => {
                tracing::error!(
                    outbox_id = %job.id,
                    kind = %job.kind,
                    "outbox message has an unsupported kind"
                );
                let _ = sqlx::query_scalar::<_, bool>(
                    "SELECT email_outbox_mark_failed($1, $2, $3, $4, TRUE)",
                )
                .bind(job.id)
                .bind(worker_id)
                .bind("unsupported_kind")
                .bind(DEFAULT_OUTBOX_RETRY_SECONDS)
                .fetch_one(pool)
                .await;
                stats.terminal_failed += 1;
                continue;
            }
        };

        match delivery {
            Ok(()) => {
                let marked =
                    sqlx::query_scalar::<_, bool>("SELECT email_outbox_mark_delivered($1, $2)")
                        .bind(job.id)
                        .bind(worker_id)
                        .fetch_one(pool)
                        .await?;
                if marked {
                    stats.delivered += 1;
                    tracing::info!(
                        outbox_id = %job.id,
                        kind = %job.kind,
                        attempt = job.attempt_count,
                        "outbox message delivered"
                    );
                } else {
                    tracing::warn!(
                        outbox_id = %job.id,
                        kind = %job.kind,
                        "outbox message lease was lost before delivery acknowledgement"
                    );
                }
            }
            Err(error) => {
                let error_code = match error {
                    crate::email::EmailError::InvalidConfiguration => "email_configuration_invalid",
                    crate::email::EmailError::DeliveryFailed => "smtp_delivery_failed",
                };
                let will_be_terminal = job.attempt_count >= job.max_attempts;
                let marked = sqlx::query_scalar::<_, bool>(
                    "SELECT email_outbox_mark_failed($1, $2, $3, $4, FALSE)",
                )
                .bind(job.id)
                .bind(worker_id)
                .bind(error_code)
                .bind(DEFAULT_OUTBOX_RETRY_SECONDS)
                .fetch_one(pool)
                .await?;
                if marked {
                    if will_be_terminal {
                        stats.terminal_failed += 1;
                    } else {
                        stats.retry_scheduled += 1;
                    }
                }
                tracing::warn!(
                    outbox_id = %job.id,
                    kind = %job.kind,
                    attempt = job.attempt_count,
                    max_attempts = job.max_attempts,
                    error_code,
                    "outbox delivery attempt failed"
                );
            }
        }
    }

    Ok(stats)
}

pub async fn outbox_counts_by_status(pool: &PgPool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as::<_, (String, i64)>("SELECT status, count::BIGINT FROM email_outbox_stats()")
        .fetch_all(pool)
        .await
}

pub async fn run_outbox_maintenance(
    pool: &PgPool,
    retention_days: i32,
) -> Result<(i32, i64), sqlx::Error> {
    let expired_invitations: i32 = sqlx::query_scalar("SELECT expire_organization_invitations()")
        .fetch_one(pool)
        .await?;
    let deleted: i64 = sqlx::query_scalar("SELECT email_outbox_cleanup($1)")
        .bind(retention_days)
        .fetch_one(pool)
        .await?;
    Ok((expired_invitations, deleted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher() -> OutboxCipher {
        OutboxCipher::from_config(&EmailPayloadKeyConfig {
            key_id: "test-key-v1".to_owned(),
            key: [7u8; 32],
        })
    }

    #[test]
    fn encryption_round_trip_uses_unique_nonces_and_authenticates_metadata() {
        let cipher = cipher();
        let context_id = Uuid::new_v4();
        let payload = OutboxPayload {
            recipient: "owner@example.test".to_owned(),
            token: "super-secret-token".to_owned(),
            organization_name: None,
        };
        let (nonce_one, ciphertext_one) = cipher
            .encrypt(OUTBOX_KIND_EMAIL_VERIFICATION, context_id, &payload)
            .unwrap();
        let (nonce_two, ciphertext_two) = cipher
            .encrypt(OUTBOX_KIND_EMAIL_VERIFICATION, context_id, &payload)
            .unwrap();
        assert_ne!(nonce_one, nonce_two);
        assert_ne!(ciphertext_one, ciphertext_two);
        assert!(
            !ciphertext_one
                .windows(18)
                .any(|w| w == b"super-secret-token")
        );

        let decrypted = cipher
            .decrypt(
                "test-key-v1",
                OUTBOX_KIND_EMAIL_VERIFICATION,
                context_id,
                &nonce_one,
                &ciphertext_one,
            )
            .unwrap();
        assert_eq!(decrypted.recipient, payload.recipient);
        assert_eq!(decrypted.token, payload.token);

        assert!(matches!(
            cipher.decrypt(
                "test-key-v1",
                OUTBOX_KIND_PASSWORD_RESET,
                context_id,
                &nonce_one,
                &ciphertext_one,
            ),
            Err(OutboxCryptoError::InvalidCiphertext)
        ));
        assert!(matches!(
            cipher.decrypt(
                "other-key",
                OUTBOX_KIND_EMAIL_VERIFICATION,
                context_id,
                &nonce_one,
                &ciphertext_one,
            ),
            Err(OutboxCryptoError::KeyMismatch)
        ));
        let mut tampered = ciphertext_one.clone();
        tampered[0] ^= 0x01;
        assert!(matches!(
            cipher.decrypt(
                "test-key-v1",
                OUTBOX_KIND_EMAIL_VERIFICATION,
                context_id,
                &nonce_one,
                &tampered,
            ),
            Err(OutboxCryptoError::InvalidCiphertext)
        ));
    }
}
