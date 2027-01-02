use std::collections::HashMap;

use axum::Json;
use axum::extract::{Extension, Query, State};
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthContext;
use crate::authorization::{Permission, load_actor_context};
use crate::error::ApiError;
use crate::identity::begin_user_transaction;
use crate::operations::{
    AgentWorkloadResponse, ClientBusinessSummaryResponse, OperationsConversationResponse,
    OperationsLiveResponse, OperationsPeriodResponse, OperationsQueueResponse,
    OperationsSummaryResponse,
};

const MAX_SUMMARY_RANGE_DAYS: i64 = 366;
const MIN_DATE_YEAR: i32 = 2000;
const MAX_DATE_YEAR: i32 = 2100;

const LIVE_QUEUES_SQL: &str = "SELECT
    client_business_id,
    client_business_name,
    client_business_timezone,
    team_id,
    team_name,
    open_count,
    pending_count,
    unassigned_open_count,
    delayed_open_count
 FROM operations_live_queues(NOW())";

const LIVE_CONVERSATIONS_SQL: &str = "SELECT
    client_business_id,
    client_business_name,
    client_business_timezone,
    team_id,
    team_name,
    conversation_id,
    channel_type,
    assigned_membership_id,
    assigned_to_email,
    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
    CASE WHEN unassigned_since IS NULL THEN NULL
         ELSE to_char(unassigned_since AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END
         AS unassigned_since,
    CASE WHEN latest_qualifying_inbound_at IS NULL THEN NULL
         ELSE to_char(latest_qualifying_inbound_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END
         AS latest_qualifying_inbound_at,
    is_unassigned,
    is_delayed,
    delayed_unassigned,
    delayed_unanswered,
    total_matching
 FROM operations_live_conversations(500, NOW())";

const LIVE_WORKLOAD_SQL: &str = "SELECT
    client_business_id,
    client_business_name,
    membership_id,
    email,
    role,
    open_count,
    pending_count,
    total_count
 FROM operations_live_workload()";

const SUMMARY_SQL: &str = "SELECT
    client_business_id,
    client_business_name,
    client_business_timezone AS timezone,
    lifecycle_state,
    to_char(period_start AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS period_start,
    to_char(period_end AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS period_end,
    conversation_count,
    answered_conversation_count,
    unanswered_conversation_count,
    average_first_response_time_seconds,
    delayed_conversation_count
 FROM operations_summary($1::DATE, $2::DATE, NOW())";

#[derive(Debug, FromRow)]
struct QueueRow {
    client_business_id: Uuid,
    client_business_name: String,
    client_business_timezone: String,
    team_id: Uuid,
    team_name: String,
    open_count: i64,
    pending_count: i64,
    unassigned_open_count: i64,
    delayed_open_count: i64,
}

impl From<QueueRow> for OperationsQueueResponse {
    fn from(row: QueueRow) -> Self {
        Self {
            client_business_id: row.client_business_id,
            client_business_name: row.client_business_name,
            client_business_timezone: row.client_business_timezone,
            team_id: row.team_id,
            team_name: row.team_name,
            open_count: row.open_count,
            pending_count: row.pending_count,
            unassigned_open_count: row.unassigned_open_count,
            delayed_open_count: row.delayed_open_count,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
struct ConversationRow {
    client_business_id: Uuid,
    client_business_name: String,
    client_business_timezone: String,
    team_id: Uuid,
    team_name: String,
    conversation_id: Uuid,
    channel_type: String,
    assigned_membership_id: Option<Uuid>,
    assigned_to_email: Option<String>,
    created_at: String,
    unassigned_since: Option<String>,
    latest_qualifying_inbound_at: Option<String>,
    is_unassigned: bool,
    is_delayed: bool,
    delayed_unassigned: bool,
    delayed_unanswered: bool,
    total_matching: i64,
}

impl From<ConversationRow> for OperationsConversationResponse {
    fn from(row: ConversationRow) -> Self {
        Self {
            conversation_id: row.conversation_id,
            client_business_id: row.client_business_id,
            client_business_name: row.client_business_name,
            client_business_timezone: row.client_business_timezone,
            team_id: row.team_id,
            team_name: row.team_name,
            channel_type: row.channel_type,
            assigned_membership_id: row.assigned_membership_id,
            assigned_to_email: row.assigned_to_email,
            created_at: row.created_at,
            unassigned_since: row.unassigned_since,
            latest_qualifying_inbound_at: row.latest_qualifying_inbound_at,
            is_unassigned: row.is_unassigned,
            is_delayed: row.is_delayed,
            delayed_unassigned: row.delayed_unassigned,
            delayed_unanswered: row.delayed_unanswered,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
struct AgentWorkloadRow {
    client_business_id: Uuid,
    client_business_name: String,
    membership_id: Uuid,
    email: String,
    role: String,
    open_count: i64,
    pending_count: i64,
    total_count: i64,
}

impl From<AgentWorkloadRow> for AgentWorkloadResponse {
    fn from(row: AgentWorkloadRow) -> Self {
        Self {
            client_business_id: row.client_business_id,
            client_business_name: row.client_business_name,
            membership_id: row.membership_id,
            email: row.email,
            role: row.role,
            open_count: row.open_count,
            pending_count: row.pending_count,
            total_count: row.total_count,
        }
    }
}

#[derive(Debug, FromRow)]
struct SummaryRow {
    client_business_id: Uuid,
    client_business_name: String,
    timezone: String,
    lifecycle_state: String,
    period_start: String,
    period_end: String,
    conversation_count: i64,
    answered_conversation_count: i64,
    unanswered_conversation_count: i64,
    average_first_response_time_seconds: Option<f64>,
    delayed_conversation_count: i64,
}

async fn begin_operations_transaction<'a>(
    state: &'a AppState,
    user_account_id: Uuid,
) -> Result<
    (
        sqlx::Transaction<'a, sqlx::Postgres>,
        crate::authorization::ActorContext,
    ),
    ApiError,
> {
    let mut transaction = begin_user_transaction(&state.database, user_account_id)
        .await
        .map_err(|_| ApiError::internal())?;
    let actor = load_actor_context(&mut transaction, user_account_id).await?;
    actor.authorize(Permission::ViewOperations)?;
    Ok((transaction, actor))
}

async fn database_now_iso(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<String, ApiError> {
    sqlx::query_scalar::<_, String>(
        "SELECT to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| ApiError::internal())
}

#[utoipa::path(
    get,
    path = "/api/v1/operations/live",
    tag = "operations",
    security(("cookieAuth" = [])),
    responses(
        (status = 200, description = "Current authorized queues, unassigned and delayed Conversations, and Agent workload", body = OperationsLiveResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Operations reporting is not permitted for this Membership", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_live_operations(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> Result<Json<OperationsLiveResponse>, ApiError> {
    let (mut transaction, _actor) =
        begin_operations_transaction(&state, context.user_account_id).await?;

    let generated_at = database_now_iso(&mut transaction).await?;
    let queues = sqlx::query_as::<_, QueueRow>(LIVE_QUEUES_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?
        .into_iter()
        .map(OperationsQueueResponse::from)
        .collect::<Vec<_>>();
    let conversation_rows = sqlx::query_as::<_, ConversationRow>(LIVE_CONVERSATIONS_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?;
    let total_matching = conversation_rows
        .first()
        .map(|row| row.total_matching)
        .unwrap_or(0);
    let returned_matching = conversation_rows.len() as i64;
    let unassigned_conversations = conversation_rows
        .iter()
        .filter(|row| row.is_unassigned)
        .cloned()
        .map(OperationsConversationResponse::from)
        .collect::<Vec<_>>();
    let delayed_conversations = conversation_rows
        .iter()
        .filter(|row| row.is_delayed)
        .cloned()
        .map(OperationsConversationResponse::from)
        .collect::<Vec<_>>();
    let agent_workload = sqlx::query_as::<_, AgentWorkloadRow>(LIVE_WORKLOAD_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?
        .into_iter()
        .map(AgentWorkloadResponse::from)
        .collect::<Vec<_>>();

    let unassigned_total: i64 = queues.iter().map(|queue| queue.unassigned_open_count).sum();
    let delayed_total: i64 = queues.iter().map(|queue| queue.delayed_open_count).sum();
    let truncated = returned_matching < total_matching
        || (unassigned_conversations.len() as i64) < unassigned_total
        || (delayed_conversations.len() as i64) < delayed_total;

    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    Ok(Json(OperationsLiveResponse {
        generated_at,
        queues,
        unassigned_conversations,
        delayed_conversations,
        agent_workload,
        truncated,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/operations/summary",
    tag = "operations",
    security(("cookieAuth" = [])),
    params(
        ("from" = String, Query, description = "Inclusive start date as YYYY-MM-DD, interpreted in each Client Business's IANA timezone"),
        ("to" = String, Query, description = "Inclusive end date as YYYY-MM-DD, interpreted in each Client Business's IANA timezone; the range may not exceed 366 days")
    ),
    responses(
        (status = 200, description = "Standard operational summary for the authorized Client Business scope", body = OperationsSummaryResponse),
        (status = 400, description = "Invalid selected period", body = crate::error::ErrorResponse),
        (status = 401, description = "Authentication required", body = crate::error::ErrorResponse),
        (status = 403, description = "Operations reporting is not permitted for this Membership", body = crate::error::ErrorResponse)
    )
)]
pub async fn get_operations_summary(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<OperationsSummaryResponse>, ApiError> {
    let from = parse_selected_date(&query, "from")?;
    let to = parse_selected_date(&query, "to")?;
    let from_days = days_from_civil(from);
    let to_days = days_from_civil(to);
    if from_days > to_days {
        return Err(ApiError::validation(
            "The selected period must have from on or before to",
        ));
    }
    if to_days - from_days + 1 > MAX_SUMMARY_RANGE_DAYS {
        return Err(ApiError::validation(
            "The selected period must not exceed 366 days",
        ));
    }
    let from_text = format_iso_date(from);
    let to_text = format_iso_date(to);

    let (mut transaction, _actor) =
        begin_operations_transaction(&state, context.user_account_id).await?;

    let generated_at = database_now_iso(&mut transaction).await?;
    let summary_rows = sqlx::query_as::<_, SummaryRow>(SUMMARY_SQL)
        .bind(&from_text)
        .bind(&to_text)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?;
    let workload_rows = sqlx::query_as::<_, AgentWorkloadRow>(LIVE_WORKLOAD_SQL)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| ApiError::internal())?;

    let mut workload_by_business: HashMap<Uuid, Vec<AgentWorkloadResponse>> = HashMap::new();
    for row in workload_rows {
        let response = AgentWorkloadResponse::from(row);
        workload_by_business
            .entry(response.client_business_id)
            .or_default()
            .push(response);
    }

    let client_businesses = summary_rows
        .into_iter()
        .map(|row| ClientBusinessSummaryResponse {
            client_business_id: row.client_business_id,
            client_business_name: row.client_business_name,
            timezone: row.timezone,
            lifecycle_state: row.lifecycle_state,
            period_start: row.period_start,
            period_end: row.period_end,
            conversation_count: row.conversation_count,
            answered_conversation_count: row.answered_conversation_count,
            unanswered_conversation_count: row.unanswered_conversation_count,
            average_first_response_time_seconds: row.average_first_response_time_seconds,
            delayed_conversation_count: row.delayed_conversation_count,
            agent_workload: workload_by_business
                .remove(&row.client_business_id)
                .unwrap_or_default(),
        })
        .collect();

    transaction
        .commit()
        .await
        .map_err(|_| ApiError::internal())?;

    Ok(Json(OperationsSummaryResponse {
        period: OperationsPeriodResponse {
            from: from_text,
            to: to_text,
        },
        generated_at,
        client_businesses,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CivilDate {
    year: i32,
    month: u32,
    day: u32,
}

fn parse_selected_date(query: &HashMap<String, String>, name: &str) -> Result<CivilDate, ApiError> {
    let value = query
        .get(name)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::validation(format!("{name} is required as YYYY-MM-DD")))?;
    parse_iso_date(value).map_err(|_| {
        ApiError::validation(format!(
            "{name} must be a valid date between 2000-01-01 and 2100-12-31 as YYYY-MM-DD"
        ))
    })
}

fn parse_iso_date(value: &str) -> Result<CivilDate, ()> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(());
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return Err(());
    }
    let year = value[0..4].parse::<i32>().map_err(|_| ())?;
    let month = value[5..7].parse::<u32>().map_err(|_| ())?;
    let day = value[8..10].parse::<u32>().map_err(|_| ())?;
    if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return Err(());
    }
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return Err(()),
    };
    if day == 0 || day > days_in_month {
        return Err(());
    }
    Ok(CivilDate { year, month, day })
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn format_iso_date(date: CivilDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(date: CivilDate) -> i64 {
    let year = i64::from(date.year) - i64::from(date.month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(date.month);
    let day = i64::from(date.day);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_calendar_dates_and_rejects_invalid_values() {
        assert!(parse_iso_date("2026-12-31").is_ok());
        assert!(parse_iso_date("2028-02-29").is_ok());
        assert!(parse_iso_date("2027-02-29").is_err());
        assert!(parse_iso_date("2026-1-01").is_err());
        assert!(parse_iso_date("1999-12-31").is_err());
        assert!(parse_iso_date("2026-13-01").is_err());
    }

    #[test]
    fn computes_inclusive_day_ranges() {
        let start = parse_iso_date("2026-01-01").expect("valid date");
        let end = parse_iso_date("2026-12-31").expect("valid date");
        assert_eq!(days_from_civil(end) - days_from_civil(start) + 1, 365);
        let leap_start = parse_iso_date("2028-01-01").expect("valid date");
        let leap_end = parse_iso_date("2028-12-31").expect("valid date");
        assert_eq!(
            days_from_civil(leap_end) - days_from_civil(leap_start) + 1,
            366
        );
    }
}
