mod support;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use omicx_api::email::{CapturingEmailSender, EmailError, EmailSender};
use omicx_api::outbox::{
    OUTBOX_KIND_EMAIL_VERIFICATION, OutboxJob, OutboxPayload, process_outbox_batch,
    run_outbox_maintenance,
};
use serde_json::json;
use sqlx::{Acquire, Row};
use support::{
    TestApp, login, outbox_cipher, register_and_verify, response_error_code, response_json,
    response_json_with_status, unique_email,
};
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-Battery-42!";
const NEW_PASSWORD: &str = "New-Correct-Horse-Battery-42!";

struct FailingEmailSender;

#[async_trait]
impl EmailSender for FailingEmailSender {
    async fn send_verification_email(&self, _to: &str, _token: &str) -> Result<(), EmailError> {
        Err(EmailError::DeliveryFailed)
    }

    async fn send_password_reset_email(&self, _to: &str, _token: &str) -> Result<(), EmailError> {
        Err(EmailError::DeliveryFailed)
    }
}

async fn setup_org_owner(app: &TestApp, prefix: &str) -> (String, String, Uuid) {
    let email = unique_email(prefix);
    register_and_verify(app, &email, PASSWORD).await;
    let (cookie, _) = login(app, &email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": format!("{prefix} BPO") })),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let id = Uuid::parse_str(
        response_json(response).await["organization"]["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    (email, cookie, id)
}

async fn take_email_token(app: &TestApp, recipient: &str) -> String {
    app.deliver_outbox_for(recipient).await;
    app.email
        .take_messages()
        .await
        .into_iter()
        .find(|message| message.to.eq_ignore_ascii_case(recipient))
        .expect("captured email should exist")
        .token
}

async fn enqueue_test_verification(
    app: &TestApp,
    context_id: Uuid,
    recipient: &str,
    token: &str,
) -> Uuid {
    let cipher = outbox_cipher();
    let payload = OutboxPayload {
        recipient: recipient.to_owned(),
        token: token.to_owned(),
        organization_name: None,
    };
    let (nonce, ciphertext) = cipher
        .encrypt(OUTBOX_KIND_EMAIL_VERIFICATION, context_id, &payload)
        .unwrap();
    let id: Uuid =
        sqlx::query_scalar("SELECT email_outbox_enqueue($1, $2, $3, $4, $5, $6, $7, $8)")
            .bind(OUTBOX_KIND_EMAIL_VERIFICATION)
            .bind(context_id)
            .bind(Option::<Uuid>::None)
            .bind(Option::<Uuid>::None)
            .bind(ciphertext)
            .bind(nonce)
            .bind(cipher.key_id())
            .bind(3600_i32)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    // Put test rows at the front of the claim order so a batch of one is
    // deterministic even while other integration tests run concurrently.
    sqlx::query(
        "UPDATE email_outbox
            SET created_at = TIMESTAMPTZ '1970-01-01 00:00:00+00',
                available_at = TIMESTAMPTZ '1970-01-01 00:00:00+00'
          WHERE id = $1",
    )
    .bind(id)
    .execute(&app.admin)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn least_privilege_role_security_definer_and_rls_schema_invariants() {
    let app = TestApp::new().await;

    let role = sqlx::query(
        "SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb, rolcanlogin
         FROM pg_roles WHERE rolname = 'omicx_app'",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(!role.get::<bool, _>("rolsuper"));
    assert!(!role.get::<bool, _>("rolbypassrls"));
    assert!(!role.get::<bool, _>("rolcreaterole"));
    assert!(!role.get::<bool, _>("rolcreatedb"));
    assert!(role.get::<bool, _>("rolcanlogin"));

    let tables = vec![
        "user_accounts",
        "auth_tokens",
        "sessions",
        "organizations",
        "organization_memberships",
        "email_outbox",
        "audit_events",
        "client_businesses",
        "teams",
        "team_memberships",
        "supervisor_client_business_assignments",
        "organization_invitations",
        "organization_invitation_client_businesses",
        "organization_invitation_teams",
    ];
    for table in &tables {
        let owned_by_runtime: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1
                FROM pg_class object
                JOIN pg_namespace namespace ON namespace.oid = object.relnamespace
                JOIN pg_roles owner_role ON owner_role.oid = object.relowner
                WHERE namespace.nspname = 'public'
                  AND object.relname = $1
                  AND owner_role.rolname = 'omicx_app'
            )",
        )
        .bind(table)
        .fetch_one(&app.admin)
        .await
        .unwrap();
        assert!(
            !owned_by_runtime,
            "{table} must not be owned by runtime role"
        );

        let rls_enabled: bool = sqlx::query_scalar(
            "SELECT relrowsecurity
             FROM pg_class object
             JOIN pg_namespace namespace ON namespace.oid = object.relnamespace
             WHERE namespace.nspname = 'public' AND object.relname = $1",
        )
        .bind(table)
        .fetch_one(&app.admin)
        .await
        .unwrap();
        assert!(rls_enabled, "{table} must have RLS enabled");
    }

    let unpinned_definer_functions: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_proc function
         JOIN pg_namespace namespace ON namespace.oid = function.pronamespace
         WHERE namespace.nspname = 'public'
           AND function.prosecdef
           AND NOT EXISTS (
               SELECT 1
               FROM unnest(COALESCE(function.proconfig, ARRAY[]::TEXT[])) setting
               WHERE setting LIKE 'search_path=%'
           )",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(unpinned_definer_functions, 0);

    let public_execute_functions: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM pg_proc function
         JOIN pg_namespace namespace ON namespace.oid = function.pronamespace
         CROSS JOIN LATERAL aclexplode(
             COALESCE(function.proacl, acldefault('f', function.proowner))
         ) privilege
         WHERE namespace.nspname = 'public'
           AND privilege.grantee = 0",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(public_execute_functions, 0);

    for (table, privilege) in [
        ("audit_events", "INSERT"),
        ("audit_events", "UPDATE"),
        ("audit_events", "DELETE"),
        ("audit_events", "TRUNCATE"),
        ("email_outbox", "SELECT"),
        ("email_outbox", "INSERT"),
        ("email_outbox", "UPDATE"),
        ("organization_invitations", "INSERT"),
        ("organization_invitations", "UPDATE"),
        ("organization_invitation_client_businesses", "INSERT"),
        ("organization_invitation_teams", "UPDATE"),
        ("team_memberships", "INSERT"),
        ("team_memberships", "UPDATE"),
        ("client_businesses", "INSERT"),
    ] {
        let allowed: bool = sqlx::query_scalar("SELECT has_table_privilege('omicx_app', $1, $2)")
            .bind(table)
            .bind(privilege)
            .fetch_one(&app.admin)
            .await
            .unwrap();
        assert!(
            !allowed,
            "runtime role must not have {privilege} on {table}"
        );
    }
    for (table, column) in [
        ("user_accounts", "password_hash"),
        ("auth_tokens", "token_hash"),
        ("sessions", "token_hash"),
        ("organization_invitations", "token_hash"),
    ] {
        let allowed: bool =
            sqlx::query_scalar("SELECT has_column_privilege('omicx_app', $1, $2, 'SELECT')")
                .bind(table)
                .bind(column)
                .fetch_one(&app.admin)
                .await
                .unwrap();
        assert!(!allowed, "runtime role must not read {table}.{column}");
    }

    let lookup_result: String = sqlx::query_scalar(
        "SELECT pg_get_function_result(function.oid)
         FROM pg_proc function
         WHERE function.proname = 'auth_find_account_by_email'
           AND function.proargtypes = '25'::oidvector",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(!lookup_result.contains("password_hash"));
    let login_result: String = sqlx::query_scalar(
        "SELECT pg_get_function_result(function.oid)
         FROM pg_proc function
         WHERE function.proname = 'auth_find_login_account_by_email'
           AND function.proargtypes = '25'::oidvector",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(login_result.contains("password_hash"));
}

#[tokio::test]
async fn tenant_context_is_transaction_local_and_database_links_are_org_bound() {
    let app = TestApp::new().await;
    let (owner_email, owner_cookie, owner_org) = setup_org_owner(&app, "rls-a").await;
    let (other_email, _other_cookie, other_org) = setup_org_owner(&app, "rls-b").await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Owner A Client" })),
            Some(&owner_cookie),
        )
        .await;
    let business = response_json_with_status(response, StatusCode::CREATED).await;
    let business_id = Uuid::parse_str(
        business["id"]
            .as_str()
            .expect("created Client Business should include an id"),
    )
    .expect("created Client Business id should be a UUID");

    // Without transaction-local context, runtime role sees no tenant rows.
    let visible_counts = sqlx::query(
        "SELECT 'organizations' AS table_name, count(*) AS row_count FROM organizations
         UNION ALL
         SELECT 'organization_memberships', count(*) FROM organization_memberships
         UNION ALL
         SELECT 'user_accounts', count(*) FROM user_accounts
         UNION ALL
         SELECT 'client_businesses', count(*) FROM client_businesses
         UNION ALL
         SELECT 'teams', count(*) FROM teams
         UNION ALL
         SELECT 'organization_invitations', count(*) FROM organization_invitations",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap();
    for row in visible_counts {
        let table: String = row.get("table_name");
        let count: i64 = row.get("row_count");
        assert_eq!(count, 0, "table {table} leaked rows without context");
    }

    // With Owner A's context only A's organization and business are visible.
    let owner_user_id: Uuid = sqlx::query_scalar("SELECT id FROM user_accounts WHERE email = $1")
        .bind(&owner_email)
        .fetch_one(&app.admin)
        .await
        .unwrap();
    let mut transaction = app.pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
        .bind(owner_user_id.to_string())
        .execute(&mut *transaction)
        .await
        .unwrap();
    let visible_orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert_eq!(visible_orgs, vec![owner_org]);
    let visible_businesses: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM client_businesses")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert_eq!(visible_businesses, vec![business_id]);
    let visible_other_users: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_accounts WHERE normalized_email = lower($1)")
            .bind(&other_email)
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
    assert_eq!(visible_other_users, 0);
    let visible_other_org: i64 =
        sqlx::query_scalar("SELECT count(*) FROM organizations WHERE id = $1")
            .bind(other_org)
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
    assert_eq!(visible_other_org, 0);
    transaction.rollback().await.unwrap();

    // Transaction-local context does not leak through the pooled connection.
    let mut connection = app.pool.acquire().await.unwrap();
    {
        let mut transaction = connection.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
            .bind(owner_user_id.to_string())
            .execute(&mut *transaction)
            .await
            .unwrap();
        transaction.rollback().await.unwrap();
    }
    let leaked: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!(
        leaked, 0,
        "transaction-local context must reset after rollback"
    );
    drop(connection);

    // Composite foreign keys reject cross-Organization links even for the owner.
    let cross_org_team = sqlx::query(
        "INSERT INTO teams (organization_id, client_business_id, name)
         VALUES ($1, $2, 'Cross Tenant Team')",
    )
    .bind(other_org)
    .bind(business_id)
    .execute(&app.admin)
    .await;
    assert!(cross_org_team.is_err());

    let owner_membership_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM organization_memberships WHERE organization_id = $1 LIMIT 1",
    )
    .bind(owner_org)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    let cross_org_assignment = sqlx::query(
        "INSERT INTO supervisor_client_business_assignments
             (organization_id, membership_id, client_business_id)
         VALUES ($1, $2, $3)",
    )
    .bind(other_org)
    .bind(owner_membership_id)
    .bind(business_id)
    .execute(&app.admin)
    .await;
    assert!(cross_org_assignment.is_err());

    // Audit history is append-only, including against the schema owner, and has
    // no direct runtime write path.
    let audit_update = sqlx::query("UPDATE audit_events SET outcome = 'failure'")
        .execute(&app.admin)
        .await;
    assert!(audit_update.is_err());
    let audit_delete = sqlx::query("DELETE FROM audit_events")
        .execute(&app.admin)
        .await;
    assert!(audit_delete.is_err());
    let direct_runtime_insert = sqlx::query(
        "INSERT INTO audit_events (organization_id, action)
         VALUES ($1, 'forged_event')",
    )
    .bind(owner_org)
    .execute(&app.pool)
    .await;
    assert!(direct_runtime_insert.is_err());
}

#[tokio::test]
async fn outbox_encrypts_payloads_and_survives_retry_claim_crash_and_restart() {
    let app = TestApp::new().await;
    let email = unique_email("outbox-encrypted");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(
        app.email.take_messages().await.is_empty(),
        "request handling must not send synchronously"
    );

    let row = sqlx::query(
        "SELECT outbox.id, outbox.context_id, outbox.payload_ciphertext, outbox.nonce,
                outbox.key_id, outbox.status, outbox.attempt_count, account.id AS user_id
         FROM email_outbox outbox
         JOIN user_accounts account ON account.id = outbox.user_account_id
         WHERE outbox.kind = 'email_verification'
           AND account.normalized_email = lower($1)
         ORDER BY outbox.created_at DESC
         LIMIT 1",
    )
    .bind(&email)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    let ciphertext: Vec<u8> = row.get("payload_ciphertext");
    let nonce: Vec<u8> = row.get("nonce");
    let context_id: Uuid = row.get("context_id");
    let key_id: String = row.get("key_id");
    assert_eq!(row.get::<String, _>("status"), "pending");
    assert_eq!(nonce.len(), 12);
    assert_eq!(key_id, outbox_cipher().key_id());
    let cipher = outbox_cipher();
    let decrypted = cipher
        .decrypt(
            &key_id,
            OUTBOX_KIND_EMAIL_VERIFICATION,
            context_id,
            &nonce,
            &ciphertext,
        )
        .unwrap();
    assert_eq!(decrypted.recipient, email);
    assert!(!decrypted.token.is_empty());
    assert!(
        !ciphertext
            .windows(email.len())
            .any(|window| window == email.as_bytes())
    );
    assert!(
        !ciphertext
            .windows(decrypted.token.len())
            .any(|window| window == decrypted.token.as_bytes())
    );

    // Runtime role cannot read ciphertext or move outbox state directly.
    let runtime_read = sqlx::query("SELECT payload_ciphertext FROM email_outbox LIMIT 1")
        .execute(&app.pool)
        .await;
    assert!(runtime_read.is_err());

    // A failure schedules bounded backoff rather than terminal failure.
    let retry_id = enqueue_test_verification(
        &app,
        Uuid::new_v4(),
        &unique_email("outbox-retry"),
        "retry-token-secret",
    )
    .await;
    let retry_stats = process_outbox_batch(
        &app.pool,
        &FailingEmailSender,
        cipher.as_ref(),
        "worker-fail",
        1,
        60,
    )
    .await
    .unwrap();
    assert_eq!(retry_stats.claimed, 1);
    assert_eq!(retry_stats.retry_scheduled, 1);
    let retry_row = sqlx::query(
        "SELECT status, attempt_count, last_error_code, available_at > NOW() AS delayed
         FROM email_outbox WHERE id = $1",
    )
    .bind(retry_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(retry_row.get::<String, _>("status"), "pending");
    assert_eq!(retry_row.get::<i32, _>("attempt_count"), 1);
    assert_eq!(
        retry_row.get::<String, _>("last_error_code"),
        "smtp_delivery_failed"
    );
    assert!(retry_row.get::<bool, _>("delayed"));

    // Claim is exclusive while leased; an expired lease is reclaimable by a
    // restarted worker, and only the current lease owner can acknowledge.
    let crash_id = enqueue_test_verification(
        &app,
        Uuid::new_v4(),
        &unique_email("outbox-crash"),
        "crash-token-secret",
    )
    .await;
    let first_claim: OutboxJob =
        sqlx::query_as("SELECT * FROM email_outbox_claim('worker-a', 1, 60)")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(first_claim.id, crash_id);
    assert_eq!(first_claim.attempt_count, 1);
    let concurrent =
        sqlx::query_as::<_, OutboxJob>("SELECT * FROM email_outbox_claim('worker-b', 50, 60)")
            .fetch_all(&app.pool)
            .await
            .unwrap();
    assert!(concurrent.iter().all(|job| job.id != crash_id));

    sqlx::query(
        "UPDATE email_outbox
            SET lease_expires_at = NOW() - INTERVAL '1 second'
          WHERE id = $1",
    )
    .bind(crash_id)
    .execute(&app.admin)
    .await
    .unwrap();
    let recovered: OutboxJob =
        sqlx::query_as("SELECT * FROM email_outbox_claim('worker-b', 1, 60)")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(recovered.id, crash_id);
    assert_eq!(recovered.attempt_count, 2);
    let stale_mark: bool = sqlx::query_scalar("SELECT email_outbox_mark_delivered($1, 'worker-a')")
        .bind(crash_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(!stale_mark);
    let delivered_mark: bool =
        sqlx::query_scalar("SELECT email_outbox_mark_delivered($1, 'worker-b')")
            .bind(crash_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(delivered_mark);
    let duplicate_mark: bool =
        sqlx::query_scalar("SELECT email_outbox_mark_delivered($1, 'worker-b')")
            .bind(crash_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(!duplicate_mark);

    // Terminal failure is recorded explicitly and is not claimed again.
    let terminal_id = enqueue_test_verification(
        &app,
        Uuid::new_v4(),
        &unique_email("outbox-terminal"),
        "terminal-token-secret",
    )
    .await;
    let claimed: OutboxJob = sqlx::query_as("SELECT * FROM email_outbox_claim('worker-c', 1, 60)")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(claimed.id, terminal_id);
    let marked_terminal: bool = sqlx::query_scalar(
        "SELECT email_outbox_mark_failed($1, 'worker-c', 'decryption_failed', 30, TRUE)",
    )
    .bind(terminal_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert!(marked_terminal);
    let terminal_row = sqlx::query(
        "SELECT status, terminal_failed_at IS NOT NULL AS has_terminal_timestamp,
                lease_owner IS NULL AS lease_cleared
         FROM email_outbox WHERE id = $1",
    )
    .bind(terminal_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(terminal_row.get::<String, _>("status"), "terminal_failed");
    assert!(terminal_row.get::<bool, _>("has_terminal_timestamp"));
    assert!(terminal_row.get::<bool, _>("lease_cleared"));

    // A dead worker whose attempts are already exhausted is recovered into a
    // terminal failure instead of a poisoned processing row.
    let exhausted_id = enqueue_test_verification(
        &app,
        Uuid::new_v4(),
        &unique_email("outbox-exhausted"),
        "exhausted-token-secret",
    )
    .await;
    sqlx::query(
        "UPDATE email_outbox
            SET status = 'processing',
                attempt_count = max_attempts,
                lease_owner = 'dead-worker',
                lease_expires_at = NOW() - INTERVAL '10 seconds'
          WHERE id = $1",
    )
    .bind(exhausted_id)
    .execute(&app.admin)
    .await
    .unwrap();
    let _: Vec<OutboxJob> = sqlx::query_as("SELECT * FROM email_outbox_claim('worker-d', 1, 60)")
        .fetch_all(&app.pool)
        .await
        .unwrap();
    let exhausted = sqlx::query("SELECT status, last_error_code FROM email_outbox WHERE id = $1")
        .bind(exhausted_id)
        .fetch_one(&app.admin)
        .await
        .unwrap();
    assert_eq!(exhausted.get::<String, _>("status"), "terminal_failed");
    assert_eq!(
        exhausted.get::<String, _>("last_error_code"),
        "lease_expired_attempts_exhausted"
    );

    // Successful delivery is idempotent across a worker restart: once the row
    // is delivered it is never claimed or sent again.
    let success_id = enqueue_test_verification(
        &app,
        Uuid::new_v4(),
        &unique_email("outbox-success"),
        "success-token-secret",
    )
    .await;
    let sender = CapturingEmailSender::new("https://localhost:5173");
    let first_run =
        process_outbox_batch(&app.pool, &sender, cipher.as_ref(), "worker-success", 1, 60)
            .await
            .unwrap();
    assert_eq!(first_run.claimed, 1);
    assert_eq!(first_run.delivered, 1);
    let captured = sender.take_messages().await;
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].token, "success-token-secret");
    let second_run =
        process_outbox_batch(&app.pool, &sender, cipher.as_ref(), "worker-restart", 1, 60)
            .await
            .unwrap();
    assert!(sender.messages().await.is_empty());
    let success_status: String =
        sqlx::query_scalar("SELECT status FROM email_outbox WHERE id = $1")
            .bind(success_id)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(success_status, "delivered");
    assert!(second_run.claimed <= 1);

    // Terminal rows are removed only after retention; invitation expiry is
    // processed by the same worker maintenance pass.
    sqlx::query("UPDATE email_outbox SET updated_at = NOW() - INTERVAL '30 days' WHERE id = $1")
        .bind(terminal_id)
        .execute(&app.admin)
        .await
        .unwrap();
    let (_expired, deleted) = run_outbox_maintenance(&app.pool, 7).await.unwrap();
    assert!(deleted >= 1);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM email_outbox WHERE id = $1")
        .bind(terminal_id)
        .fetch_one(&app.admin)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn invitation_expiry_is_persisted_and_scope_cleanup_preserves_history() {
    let app = TestApp::new().await;
    let (_owner_email, owner_cookie, organization_id) = setup_org_owner(&app, "lifecycle").await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Lifecycle Client" })),
            Some(&owner_cookie),
        )
        .await;
    let client_business = response_json_with_status(response, StatusCode::CREATED).await;
    let client_business_id = client_business["id"]
        .as_str()
        .expect("created Client Business should include an id")
        .to_owned();
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            Some(json!({ "name": "Lifecycle Team" })),
            Some(&owner_cookie),
        )
        .await;
    let team = response_json_with_status(response, StatusCode::CREATED).await;
    let team_id = team["id"]
        .as_str()
        .expect("created Team should include an id")
        .to_owned();

    let invited_email = unique_email("expired-invite");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({ "email": invited_email, "role": "administrator" })),
            Some(&owner_cookie),
        )
        .await;
    let invitation = response_json_with_status(response, StatusCode::CREATED).await;
    let invitation_id = Uuid::parse_str(
        invitation["id"]
            .as_str()
            .expect("created invitation should include an id"),
    )
    .expect("created invitation id should be a UUID");
    let token = take_email_token(&app, &invited_email).await;

    sqlx::query(
        "UPDATE organization_invitations
            SET expires_at = NOW() - INTERVAL '1 minute',
                created_at = NOW() - INTERVAL '8 days'
          WHERE id = $1",
    )
    .bind(invitation_id)
    .execute(&app.admin)
    .await
    .unwrap();

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/preview",
            Some(json!({ "token": token })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["status"], "expired");
    let persisted_status: String =
        sqlx::query_scalar("SELECT status FROM organization_invitations WHERE id = $1")
            .bind(invitation_id)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(persisted_status, "expired");

    // A failed acceptance attempt keeps the persisted expiry transition and
    // audit event rather than rolling it back.
    let expired_accept = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await;
    assert_eq!(
        response_error_code(expired_accept).await,
        "invitation_expired"
    );
    let persisted_status: String =
        sqlx::query_scalar("SELECT status FROM organization_invitations WHERE id = $1")
            .bind(invitation_id)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(persisted_status, "expired");
    let expired_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE organization_id = $1
           AND action = 'invitation_expired'
           AND target_id = $2",
    )
    .bind(organization_id)
    .bind(invitation_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(expired_audits, 1);

    // Resending an expired invitation rotates the token; the old token remains
    // invalid and duplicate pending invitations are rejected.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/invitations/{invitation_id}/resend"),
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let rotated_token = take_email_token(&app, &invited_email).await;
    assert_ne!(token, rotated_token);
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/preview",
                Some(json!({ "token": token })),
                None,
            )
            .await
        )
        .await,
        "invalid_token"
    );
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations",
                Some(json!({ "email": invited_email.to_uppercase(), "role": "administrator" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "invitation_pending_exists"
    );

    // Revocation blocks acceptance and resend.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/invitations/{invitation_id}/revoke"),
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/accept",
                Some(json!({ "token": rotated_token, "new_password": NEW_PASSWORD })),
                None,
            )
            .await
        )
        .await,
        "invitation_revoked"
    );
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                &format!("/api/v1/invitations/{invitation_id}/resend"),
                None,
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "invitation_not_resendable"
    );

    // Suspending a Support Agent deactivates active Team Memberships while
    // preserving the historical row and recording an audit event.
    let support_email = unique_email("scope-support");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": support_email,
                "role": "support_agent",
                "team_ids": [team_id]
            })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let support_token = take_email_token(&app, &support_email).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": support_token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await
        .status(),
        StatusCode::OK
    );
    let memberships = response_json(
        app.request(
            Method::GET,
            "/api/v1/memberships",
            None,
            None,
            Some(&owner_cookie),
        )
        .await,
    )
    .await;
    let support_membership_id = Uuid::parse_str(
        memberships
            .as_array()
            .unwrap()
            .iter()
            .find(|membership| membership["email"] == support_email)
            .unwrap()["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{support_membership_id}/state"),
            Some(json!({ "state": "suspended" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let team_row = sqlx::query(
        "SELECT id, state, ended_at IS NOT NULL AS has_ended_at, end_reason
         FROM team_memberships WHERE membership_id = $1",
    )
    .bind(support_membership_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(team_row.get::<String, _>("state"), "inactive");
    assert!(team_row.get::<bool, _>("has_ended_at"));
    assert_eq!(team_row.get::<String, _>("end_reason"), "deactivated");
    let team_membership_id = team_row.get::<Uuid, _>("id");
    let cleanup_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events
         WHERE organization_id = $1
           AND action = 'team_membership_deactivated'
           AND target_id = $2",
    )
    .bind(organization_id)
    .bind(team_membership_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(cleanup_audit, 1);

    // Supervisor removal cleans active assignment without destroying history.
    let supervisor_email = unique_email("scope-supervisor");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": supervisor_email,
                "role": "supervisor",
                "client_business_ids": [client_business_id]
            })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let supervisor_token = take_email_token(&app, &supervisor_email).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": supervisor_token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await
        .status(),
        StatusCode::OK
    );
    let memberships = response_json(
        app.request(
            Method::GET,
            "/api/v1/memberships",
            None,
            None,
            Some(&owner_cookie),
        )
        .await,
    )
    .await;
    let supervisor_membership_id = Uuid::parse_str(
        memberships
            .as_array()
            .unwrap()
            .iter()
            .find(|membership| membership["email"] == supervisor_email)
            .unwrap()["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{supervisor_membership_id}/state"),
            Some(json!({ "state": "removed" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let assignment = sqlx::query(
        "SELECT removed_at IS NOT NULL AS removed,
                removed_by_user_account_id IS NOT NULL AS attributed
         FROM supervisor_client_business_assignments
         WHERE membership_id = $1",
    )
    .bind(supervisor_membership_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(assignment.get::<bool, _>("removed"));
    assert!(assignment.get::<bool, _>("attributed"));

    // Runtime does not have direct DML on the immutable invitation scope tables.
    let immutable_scope = sqlx::query(
        "UPDATE organization_invitation_teams SET team_id = $1
         WHERE invitation_id = $2",
    )
    .bind(Uuid::parse_str(&team_id).unwrap())
    .bind(invitation_id)
    .execute(&app.pool)
    .await;
    assert!(immutable_scope.is_err());
}

#[tokio::test]
async fn concurrent_owner_demotions_keep_at_least_one_active_owner() {
    let app = TestApp::new().await;
    let (first_email, first_cookie, organization_id) = setup_org_owner(&app, "owner-one").await;
    let second_email = unique_email("owner-two");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({ "email": second_email, "role": "administrator" })),
            Some(&first_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let token = take_email_token(&app, &second_email).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await
        .status(),
        StatusCode::OK
    );
    let (second_cookie, _) = login(&app, &second_email, NEW_PASSWORD).await;
    let memberships = response_json(
        app.request(
            Method::GET,
            "/api/v1/memberships",
            None,
            None,
            Some(&first_cookie),
        )
        .await,
    )
    .await;
    let second_membership_id = Uuid::parse_str(
        memberships
            .as_array()
            .unwrap()
            .iter()
            .find(|membership| membership["email"] == second_email)
            .unwrap()["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{second_membership_id}/role"),
            Some(json!({ "role": "owner" })),
            Some(&first_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let memberships = response_json(
        app.request(
            Method::GET,
            "/api/v1/memberships",
            None,
            None,
            Some(&first_cookie),
        )
        .await,
    )
    .await;
    let first_membership_id = Uuid::parse_str(
        memberships
            .as_array()
            .unwrap()
            .iter()
            .find(|membership| membership["email"] == first_email)
            .unwrap()["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();

    let first_membership_uri = format!("/api/v1/memberships/{first_membership_id}/role");
    let second_membership_uri = format!("/api/v1/memberships/{second_membership_id}/role");
    let first_request = app.api_json(
        Method::PATCH,
        &first_membership_uri,
        Some(json!({ "role": "administrator" })),
        Some(&first_cookie),
    );
    let second_request = app.api_json(
        Method::PATCH,
        &second_membership_uri,
        Some(json!({ "role": "administrator" })),
        Some(&second_cookie),
    );
    let (first_response, second_response) = tokio::join!(first_request, second_request);
    let statuses = [first_response.status(), second_response.status()];
    assert!(
        statuses.contains(&StatusCode::OK),
        "one demotion should succeed: {statuses:?}"
    );
    let conflict = if first_response.status() == StatusCode::CONFLICT {
        Some(first_response)
    } else if second_response.status() == StatusCode::CONFLICT {
        Some(second_response)
    } else {
        None
    };
    let conflict = conflict.unwrap_or_else(|| panic!("one demotion should conflict: {statuses:?}"));
    assert_eq!(response_error_code(conflict).await, "last_active_owner");

    let active_owners: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM organization_memberships
         WHERE organization_id = $1 AND role = 'owner' AND state = 'active'",
    )
    .bind(organization_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(active_owners, 1);
}

#[tokio::test]
async fn database_triggers_reject_invalid_team_membership_and_supervisor_rows() {
    let app = TestApp::new().await;
    let (_owner_email, owner_cookie, organization_id) = setup_org_owner(&app, "triggers").await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Trigger Client" })),
            Some(&owner_cookie),
        )
        .await;
    let business = response_json_with_status(response, StatusCode::CREATED).await;
    let business_id = Uuid::parse_str(
        business["id"]
            .as_str()
            .expect("created Client Business should include an id"),
    )
    .expect("created Client Business id should be a UUID");
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{business_id}/teams"),
            Some(json!({ "name": "Trigger Team" })),
            Some(&owner_cookie),
        )
        .await;
    let team = response_json_with_status(response, StatusCode::CREATED).await;
    let team_id = Uuid::parse_str(
        team["id"]
            .as_str()
            .expect("created Team should include an id"),
    )
    .expect("created Team id should be a UUID");

    let owner_membership_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM organization_memberships
         WHERE organization_id = $1 AND role = 'owner' LIMIT 1",
    )
    .bind(organization_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();

    // Inactive history rows cannot be inserted directly; they only arise by
    // deactivating an active member.
    let inactive_team_membership = sqlx::query(
        "INSERT INTO team_memberships
             (organization_id, team_id, membership_id, state, ended_at, end_reason)
         VALUES ($1, $2, $3, 'inactive', NOW(), 'deactivated')",
    )
    .bind(organization_id)
    .bind(team_id)
    .bind(owner_membership_id)
    .execute(&app.admin)
    .await;
    assert!(inactive_team_membership.is_err());

    // A non-Supervisor membership cannot hold a Supervisor assignment.
    let invalid_assignment = sqlx::query(
        "INSERT INTO supervisor_client_business_assignments
             (organization_id, membership_id, client_business_id)
         VALUES ($1, $2, $3)",
    )
    .bind(organization_id)
    .bind(owner_membership_id)
    .bind(business_id)
    .execute(&app.admin)
    .await;
    assert!(invalid_assignment.is_err());

    // Directly inserting an already-ended assignment is rejected.
    let pre_removed_assignment = sqlx::query(
        "INSERT INTO supervisor_client_business_assignments
             (organization_id, membership_id, client_business_id, removed_at)
         VALUES ($1, $2, $3, NOW())",
    )
    .bind(organization_id)
    .bind(owner_membership_id)
    .bind(business_id)
    .execute(&app.admin)
    .await;
    assert!(pre_removed_assignment.is_err());
}

#[allow(dead_code)]
fn _assert_public_types_used(_: OutboxPayload) {}
