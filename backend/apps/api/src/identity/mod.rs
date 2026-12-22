pub mod password;
pub mod validation;

use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::memberships::{MembershipRole, MembershipState, MembershipSummary};
use crate::organizations::OrganizationSummary;

pub const TOKEN_PURPOSE_EMAIL_VERIFICATION: &str = "email_verification";
pub const TOKEN_PURPOSE_PASSWORD_RESET: &str = "password_reset";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AccountLookup {
    pub user_account_id: Uuid,
    pub email: String,
    pub password_hash: String,
    pub email_verified: bool,
    pub membership_state: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct NonCredentialAccountLookup {
    pub user_account_id: Uuid,
    pub email: String,
    pub email_verified: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EmailLookup {
    pub user_account_id: Uuid,
    pub email: String,
    pub email_verified: bool,
}

#[derive(Debug, Clone)]
pub struct AccountProfile {
    pub id: Uuid,
    pub email: String,
    pub email_verified: bool,
    pub membership: Option<MembershipSummary>,
}

pub async fn set_user_context(
    transaction: &mut Transaction<'_, Postgres>,
    user_account_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
        .bind(user_account_id.to_string())
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

pub async fn begin_user_transaction(
    pool: &PgPool,
    user_account_id: Uuid,
) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    set_user_context(&mut transaction, user_account_id).await?;
    Ok(transaction)
}

/// Non-credential lookup used by verification resend and password recovery.
/// Its SQL function never reads `password_hash`.
pub async fn find_account_by_email(
    pool: &PgPool,
    normalized_email: &str,
) -> Result<Option<NonCredentialAccountLookup>, sqlx::Error> {
    sqlx::query_as::<_, NonCredentialAccountLookup>(
        "SELECT user_account_id, email, (email_verified_at IS NOT NULL) AS email_verified
         FROM auth_find_account_by_email($1)",
    )
    .bind(normalized_email)
    .fetch_optional(pool)
    .await
}

/// Login-only credential lookup. The returned hash must never be copied into a
/// response, log, audit event, or outbox payload.
pub async fn find_login_account_by_email(
    pool: &PgPool,
    normalized_email: &str,
) -> Result<Option<AccountLookup>, sqlx::Error> {
    sqlx::query_as::<_, AccountLookup>(
        "SELECT user_account_id, email, password_hash,
                (email_verified_at IS NOT NULL) AS email_verified, membership_state
         FROM auth_find_login_account_by_email($1)",
    )
    .bind(normalized_email)
    .fetch_optional(pool)
    .await
}

pub async fn insert_user_account(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    email: &str,
    normalized_email: &str,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_accounts (id, email, normalized_email, password_hash)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(email)
    .bind(normalized_email)
    .bind(password_hash)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn reissue_auth_token(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user_account_id: Uuid,
    purpose: &str,
    token_hash: &str,
    expires_in_seconds: i64,
) -> Result<(), sqlx::Error> {
    // Serializes token replacement for one account and purpose so concurrent
    // resend/recovery requests cannot leave two active tokens behind.
    let lock_key = format!("{user_account_id}:{purpose}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock_key)
        .execute(&mut **transaction)
        .await?;

    sqlx::query(
        "DELETE FROM auth_tokens
         WHERE user_account_id = $1
           AND purpose = $2
           AND consumed_at IS NULL",
    )
    .bind(user_account_id)
    .bind(purpose)
    .execute(&mut **transaction)
    .await?;

    sqlx::query(
        "INSERT INTO auth_tokens (id, user_account_id, purpose, token_hash, expires_at)
         VALUES ($1, $2, $3, $4, NOW() + make_interval(secs => $5))",
    )
    .bind(id)
    .bind(user_account_id)
    .bind(purpose)
    .bind(token_hash)
    .bind(expires_in_seconds)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn insert_session(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    user_account_id: Uuid,
    token_hash: &str,
    absolute_expiry_seconds: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sessions (id, user_account_id, token_hash, last_activity_at, expires_at)
         VALUES ($1, $2, $3, NOW(), NOW() + make_interval(secs => $4))",
    )
    .bind(id)
    .bind(user_account_id)
    .bind(token_hash)
    .bind(absolute_expiry_seconds)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn validate_session(
    pool: &PgPool,
    token_hash: &str,
    idle_timeout_seconds: i32,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT session_id, user_account_id FROM auth_validate_session($1, $2)",
    )
    .bind(token_hash)
    .bind(idle_timeout_seconds)
    .fetch_optional(pool)
    .await
}

pub async fn revoke_session(pool: &PgPool, token_hash: &str) -> Result<(), sqlx::Error> {
    let _: bool = sqlx::query_scalar("SELECT auth_revoke_session($1)")
        .bind(token_hash)
        .fetch_one(pool)
        .await?;
    Ok(())
}

pub async fn consume_email_verification(
    pool: &PgPool,
    token_hash: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT auth_consume_email_verification($1)")
        .bind(token_hash)
        .fetch_one(pool)
        .await
}

pub async fn reset_password_with_token(
    pool: &PgPool,
    token_hash: &str,
    new_password_hash: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT auth_reset_password($1, $2)")
        .bind(token_hash)
        .bind(new_password_hash)
        .fetch_one(pool)
        .await
}

pub async fn load_account_profile(
    transaction: &mut Transaction<'_, Postgres>,
    user_account_id: Uuid,
) -> Result<Option<AccountProfile>, sqlx::Error> {
    let account = sqlx::query_as::<_, (Uuid, String, bool)>(
        "SELECT id, email, (email_verified_at IS NOT NULL) AS email_verified
         FROM user_accounts
         WHERE id = $1",
    )
    .bind(user_account_id)
    .fetch_optional(&mut **transaction)
    .await?;

    let Some((id, email, email_verified)) = account else {
        return Ok(None);
    };

    let membership = sqlx::query_as::<_, (Uuid, String, String, Uuid, String)>(
        "SELECT membership.id, membership.role, membership.state, organization.id, organization.name
         FROM organization_memberships membership
         JOIN organizations organization ON organization.id = membership.organization_id
         WHERE membership.user_account_id = $1
           AND membership.state IN ('active', 'suspended')
         LIMIT 1",
    )
    .bind(user_account_id)
    .fetch_optional(&mut **transaction)
    .await?;

    let membership = match membership {
        Some((membership_id, role, state, organization_id, organization_name)) => {
            let role = MembershipRole::from_db(&role)
                .ok_or(sqlx::Error::Protocol("unknown membership role".to_owned()))?;
            let state = MembershipState::from_db(&state)
                .ok_or(sqlx::Error::Protocol("unknown membership state".to_owned()))?;
            Some(MembershipSummary {
                id: membership_id,
                organization: OrganizationSummary {
                    id: organization_id,
                    name: organization_name,
                },
                role,
                state,
            })
        }
        None => None,
    };

    Ok(Some(AccountProfile {
        id,
        email,
        email_verified,
        membership,
    }))
}
