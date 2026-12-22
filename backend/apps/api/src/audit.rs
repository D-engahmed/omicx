use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::crypto::sha256_base64;
use crate::identity;

/// Records an append-only audit event inside an existing transaction. The
/// authenticated actor is derived from the transaction-local database context,
/// never from a request field.
#[allow(clippy::too_many_arguments)]
pub async fn record_event(
    transaction: &mut Transaction<'_, Postgres>,
    organization_id: Option<Uuid>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<Uuid>,
    outcome: &str,
    metadata: Value,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar("SELECT audit_record_event($1, $2, $3, $4, $5, $6)")
        .bind(organization_id)
        .bind(action)
        .bind(target_type)
        .bind(target_id)
        .bind(outcome)
        .bind(metadata)
        .fetch_one(&mut **transaction)
        .await
}

/// Best-effort audit record for pre-authentication events where no session
/// exists. Only one-way hashes of identifiers are placed in metadata.
#[allow(clippy::too_many_arguments)]
pub async fn record_unauthenticated_event(
    pool: &PgPool,
    actor_user_account_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<Uuid>,
    outcome: &str,
    metadata: Value,
) -> Result<Uuid, sqlx::Error> {
    let mut transaction = match actor_user_account_id {
        Some(actor) => identity::begin_user_transaction(pool, actor).await?,
        None => pool.begin().await?,
    };
    let event_id = record_event(
        &mut transaction,
        organization_id,
        action,
        target_type,
        target_id,
        outcome,
        metadata,
    )
    .await?;
    transaction.commit().await?;
    Ok(event_id)
}

pub fn hashed_identifier(value: &str) -> String {
    sha256_base64(value)
}

/// Records an authorization denial without storing request bodies, tokens, or
/// raw email addresses.
pub async fn record_denied_event(
    pool: &PgPool,
    actor_user_account_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    attempted_action: &str,
) {
    let metadata = serde_json::json!({ "attempted_action": attempted_action });
    if record_unauthenticated_event(
        pool,
        actor_user_account_id,
        organization_id,
        "access_denied",
        Some("organization"),
        organization_id,
        "denied",
        metadata,
    )
    .await
    .is_err()
    {
        tracing::error!("failed to write denied authorization audit event");
    }
}
