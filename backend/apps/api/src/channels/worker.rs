use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::channels::credentials::ChannelCredentialCipher;
use crate::channels::meta::{
    MAX_PRE_ACCEPTANCE_ATTEMPTS, OutboundProviderRequest, ProviderOutcome, WhatsAppProvider,
    sanitize_provider_error_code,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboundRunStats {
    pub claimed: u32,
    pub accepted: u32,
    pub retry_scheduled: u32,
    pub failed: u32,
    pub delivery_unknown: u32,
    pub errors: u32,
}

#[derive(Debug, FromRow)]
struct OutboundClaimRow {
    message_id: Uuid,
    attempt_id: Uuid,
    attempt_no: i32,
    channel_connection_id: Uuid,
    body: String,
    recipient_phone: String,
    phone_number_id: Option<String>,
    credential_ciphertext: Vec<u8>,
    credential_nonce: Vec<u8>,
    credential_key_id: String,
}

pub async fn reap_expired_outbound_leases(pool: &PgPool) -> Result<i32, String> {
    sqlx::query_scalar::<_, i32>("SELECT outbound_reap_expired_leases()")
        .fetch_one(pool)
        .await
        .map_err(|error| {
            format!(
                "expired lease reaping failed: {}",
                database_error_code(&error)
            )
        })
}

pub async fn fail_ineligible_queued_outbound(pool: &PgPool) -> Result<i32, String> {
    sqlx::query_scalar::<_, i32>("SELECT outbound_fail_ineligible_queued()")
        .fetch_one(pool)
        .await
        .map_err(|error| {
            format!(
                "ineligible queue sweep failed: {}",
                database_error_code(&error)
            )
        })
}

pub async fn purge_expired_test_content(pool: &PgPool) -> Result<i32, String> {
    sqlx::query_scalar::<_, i32>("SELECT channels_purge_expired_test_content()")
        .fetch_one(pool)
        .await
        .map_err(|error| format!("test content purge failed: {}", database_error_code(&error)))
}

fn database_error_code(error: &sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(database_error) => database_error
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "unknown_database_error".to_owned()),
        _ => "database_unavailable".to_owned(),
    }
}

async fn mark_accepted(
    pool: &PgPool,
    row: &OutboundClaimRow,
    provider_message_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT outbound_mark_accepted($1, $2, $3)")
        .bind(row.message_id)
        .bind(row.attempt_id)
        .bind(provider_message_id)
        .fetch_one(pool)
        .await
        .map(|_| ())
}

async fn mark_retry(
    pool: &PgPool,
    row: &OutboundClaimRow,
    error_code: &str,
    delay_seconds: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT outbound_mark_retry_scheduled($1, $2, $3, $4)")
        .bind(row.message_id)
        .bind(row.attempt_id)
        .bind(error_code)
        .bind(delay_seconds)
        .fetch_one(pool)
        .await
        .map(|_| ())
}

async fn mark_failed(
    pool: &PgPool,
    row: &OutboundClaimRow,
    error_code: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT outbound_mark_failed($1, $2, $3)")
        .bind(row.message_id)
        .bind(row.attempt_id)
        .bind(error_code)
        .fetch_one(pool)
        .await
        .map(|_| ())
}

async fn mark_unknown(
    pool: &PgPool,
    row: &OutboundClaimRow,
    error_code: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT outbound_mark_unknown($1, $2, $3)")
        .bind(row.message_id)
        .bind(row.attempt_id)
        .bind(error_code)
        .fetch_one(pool)
        .await
        .map(|_| ())
}

fn pre_acceptance_retry_delay_seconds(attempt_no: i32) -> i32 {
    match attempt_no {
        1 => 15,
        2 => 60,
        _ => 300,
    }
}

/// Claims and dispatches at most `batch_size` eligible WhatsApp outbound
/// messages. Provider acceptance is persisted separately from later delivery
/// status webhooks. Ambiguous provider outcomes are never automatically
/// resent: they remain `delivery_unknown` until an authorized recovery decision.
pub async fn process_whatsapp_outbound_batch(
    pool: &PgPool,
    provider: &dyn WhatsAppProvider,
    cipher: &ChannelCredentialCipher,
    worker_id: &str,
    lease_seconds: i32,
    batch_size: i32,
) -> Result<OutboundRunStats, String> {
    if worker_id.trim().is_empty() || worker_id.len() > 128 {
        return Err("worker identifier is invalid".to_owned());
    }
    if !(1..=600).contains(&lease_seconds) {
        return Err("outbound lease seconds must be between 1 and 600".to_owned());
    }
    let batch_size = batch_size.clamp(1, 50);

    let rows = sqlx::query_as::<_, OutboundClaimRow>(
        "SELECT message_id, attempt_id, attempt_no, channel_connection_id,
                body, recipient_phone, phone_number_id,
                credential_ciphertext, credential_nonce, credential_key_id
         FROM outbound_claim_next($1, $2, $3)",
    )
    .bind(worker_id)
    .bind(lease_seconds)
    .bind(batch_size)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("outbound claim failed: {}", database_error_code(&error)))?;

    let mut stats = OutboundRunStats::default();
    for row in rows {
        stats.claimed += 1;

        let credentials = match cipher.decrypt(
            &row.credential_key_id,
            row.channel_connection_id,
            &row.credential_ciphertext,
            &row.credential_nonce,
        ) {
            Ok(credentials) => credentials,
            Err(_) => {
                // Decryption failure is a definitive local failure. The
                // credential must be re-entered by an authorized administrator.
                match mark_failed(pool, &row, "credential_decryption_failed").await {
                    Ok(()) => stats.failed += 1,
                    Err(error) => {
                        stats.errors += 1;
                        tracing::error!(
                            message_id = %row.message_id,
                            error = %database_error_code(&error),
                            "failed to record credential decryption failure"
                        );
                    }
                }
                continue;
            }
        };

        let Some(phone_number_id) = row
            .phone_number_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            match mark_failed(pool, &row, "channel_configuration_incomplete").await {
                Ok(()) => stats.failed += 1,
                Err(error) => {
                    stats.errors += 1;
                    tracing::error!(
                        message_id = %row.message_id,
                        error = %database_error_code(&error),
                        "failed to record missing WhatsApp phone number ID"
                    );
                }
            }
            continue;
        };

        let request = OutboundProviderRequest {
            message_id: row.message_id,
            attempt_id: row.attempt_id,
            phone_number_id,
            recipient_phone: &row.recipient_phone,
            body: &row.body,
            credentials: &credentials,
        };
        let outcome = provider.send_text(&request).await;

        match outcome {
            ProviderOutcome::Accepted {
                provider_message_id,
            } => match mark_accepted(pool, &row, &provider_message_id).await {
                Ok(()) => stats.accepted += 1,
                Err(error) => {
                    // The provider may have accepted the message even when the
                    // local status update failed. Never retry automatically.
                    let was_conflict = matches!(
                        &error,
                        sqlx::Error::Database(database_error)
                            if database_error.code().as_deref() == Some("23505")
                                    || database_error.code().as_deref() == Some("55000")
                    );
                    if was_conflict
                        && mark_unknown(pool, &row, "provider_message_id_conflict")
                            .await
                            .is_ok()
                    {
                        stats.delivery_unknown += 1;
                    } else {
                        stats.errors += 1;
                        tracing::error!(
                            message_id = %row.message_id,
                            error = %database_error_code(&error),
                            "provider accepted message but local acceptance persistence failed; lease recovery will mark it Delivery Unknown"
                        );
                    }
                }
            },
            ProviderOutcome::RetryableFailure { error_code } => {
                let error_code = sanitize_provider_error_code(&error_code);
                let result = if row.attempt_no < MAX_PRE_ACCEPTANCE_ATTEMPTS {
                    let delay = pre_acceptance_retry_delay_seconds(row.attempt_no);
                    match mark_retry(pool, &row, &error_code, delay).await {
                        Ok(()) => {
                            stats.retry_scheduled += 1;
                            Ok(())
                        }
                        Err(error) => Err(error),
                    }
                } else {
                    match mark_failed(pool, &row, &error_code).await {
                        Ok(()) => {
                            stats.failed += 1;
                            Ok(())
                        }
                        Err(error) => Err(error),
                    }
                };
                if let Err(error) = result {
                    stats.errors += 1;
                    tracing::error!(
                        message_id = %row.message_id,
                        error = %database_error_code(&error),
                        "failed to persist retryable provider outcome"
                    );
                }
            }
            ProviderOutcome::DefinitiveFailure { error_code } => {
                let error_code = sanitize_provider_error_code(&error_code);
                match mark_failed(pool, &row, &error_code).await {
                    Ok(()) => stats.failed += 1,
                    Err(error) => {
                        stats.errors += 1;
                        tracing::error!(
                            message_id = %row.message_id,
                            error = %database_error_code(&error),
                            "failed to persist definitive provider failure"
                        );
                    }
                }
            }
            ProviderOutcome::Ambiguous { error_code } => {
                let error_code = sanitize_provider_error_code(&error_code);
                match mark_unknown(pool, &row, &error_code).await {
                    Ok(()) => stats.delivery_unknown += 1,
                    Err(error) => {
                        stats.errors += 1;
                        tracing::error!(
                            message_id = %row.message_id,
                            error = %database_error_code(&error),
                            "failed to persist ambiguous provider outcome; lease recovery will mark it Delivery Unknown"
                        );
                    }
                }
            }
        }
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delays_are_bounded_and_grow() {
        assert_eq!(pre_acceptance_retry_delay_seconds(1), 15);
        assert_eq!(pre_acceptance_retry_delay_seconds(2), 60);
        assert!(pre_acceptance_retry_delay_seconds(3) <= 3600);
        assert_eq!(MAX_PRE_ACCEPTANCE_ATTEMPTS, 3);
    }
}
