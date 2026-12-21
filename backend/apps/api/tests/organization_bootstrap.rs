mod support;

use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::{Acquire, PgPool};
use support::{
    TestApp, login, register_and_verify, response_error_code, response_json, unique_email,
};
use uuid::Uuid;

const PASSWORD: &str = "Correct Password 42";

async fn seed_verified_user(app: &TestApp, prefix: &str) -> (String, Uuid) {
    let email = unique_email(prefix);
    register_and_verify(app, &email, PASSWORD).await;
    let account_id: Uuid =
        sqlx::query_scalar("SELECT id FROM user_accounts WHERE normalized_email = $1")
            .bind(email.to_ascii_lowercase())
            .fetch_one(&app.admin)
            .await
            .unwrap();
    (email, account_id)
}

async fn error_code(response: axum::response::Response, status: StatusCode) -> String {
    assert_eq!(response.status(), status);
    response_error_code(response).await
}

async fn create_org(app: &TestApp, cookie: &str, name: &str) -> axum::response::Response {
    app.api_json(
        Method::POST,
        "/api/v1/organizations",
        Some(json!({ "name": name })),
        Some(cookie),
    )
    .await
}

async fn count_organizations(admin: &PgPool, account_id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*)
         FROM organizations organization
         JOIN organization_memberships membership ON membership.organization_id = organization.id
         WHERE membership.user_account_id = $1",
    )
    .bind(account_id)
    .fetch_one(admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn organization_bootstrap_atomically_creates_owner_and_rejects_duplicate_or_injected_fields()
{
    let app = TestApp::new().await;
    let (email, account_id) = seed_verified_user(&app, "org-owner").await;
    let (cookie, _) = login(&app, &email, PASSWORD).await;

    assert_eq!(
        error_code(
            app.api_json(
                Method::POST,
                "/api/v1/organizations",
                Some(json!({ "name": "Unauthenticated Org" })),
                None,
            )
            .await,
            StatusCode::UNAUTHORIZED,
        )
        .await,
        "unauthorized"
    );

    assert_eq!(
        error_code(
            app.request(
                Method::POST,
                "/api/v1/organizations",
                Some(json!({ "name": "Wrong Origin Org" })),
                Some("https://evil.example"),
                Some(&cookie),
            )
            .await,
            StatusCode::FORBIDDEN,
        )
        .await,
        "origin_rejected"
    );

    for body in [
        json!({ "name": "Injected Owner", "owner_user_account_id": Uuid::new_v4() }),
        json!({ "name": "Injected Role", "role": "administrator" }),
        json!({ "name": "Injected Membership", "membership": { "state": "active" } }),
        json!({}),
    ] {
        let response = app
            .api_json(
                Method::POST,
                "/api/v1/organizations",
                Some(body),
                Some(&cookie),
            )
            .await;
        assert_eq!(
            error_code(response, StatusCode::BAD_REQUEST).await,
            "validation_error"
        );
    }

    for invalid_name in ["", " a ", "Bad\nName", &"x".repeat(121)] {
        let response = create_org(&app, &cookie, invalid_name).await;
        assert_eq!(
            error_code(response, StatusCode::BAD_REQUEST).await,
            "validation_error"
        );
    }
    assert_eq!(count_organizations(&app.admin, account_id).await, 0);

    let response = create_org(&app, &cookie, "  Acme BPO  ").await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = response_json(response).await;
    let organization_id = Uuid::parse_str(
        created["organization"]["id"]
            .as_str()
            .expect("organization id"),
    )
    .unwrap();
    let membership_id =
        Uuid::parse_str(created["membership"]["id"].as_str().expect("membership id")).unwrap();
    assert_eq!(created["organization"]["name"], "Acme BPO");
    assert_eq!(
        created["membership"]["organization"]["id"],
        organization_id.to_string()
    );
    assert_eq!(created["membership"]["organization"]["name"], "Acme BPO");
    assert_eq!(created["membership"]["role"], "owner");
    assert_eq!(created["membership"]["state"], "active");

    let (stored_org_id, stored_name, stored_account_id, stored_role, stored_state): (
        Uuid,
        String,
        Uuid,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT organization.id, organization.name, membership.user_account_id, membership.role, membership.state
         FROM organizations organization
         JOIN organization_memberships membership ON membership.organization_id = organization.id
         WHERE membership.id = $1",
    )
    .bind(membership_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(stored_org_id, organization_id);
    assert_eq!(stored_name, "Acme BPO");
    assert_eq!(stored_account_id, account_id);
    assert_eq!(stored_role, "owner");
    assert_eq!(stored_state, "active");

    let response = app
        .request(Method::GET, "/api/v1/me", None, None, Some(&cookie))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let me = response_json(response).await;
    assert_eq!(me["membership"]["id"], membership_id.to_string());
    assert_eq!(me["membership"]["role"], "owner");
    assert_eq!(me["membership"]["state"], "active");

    let duplicate = create_org(&app, &cookie, "Second Organization").await;
    assert_eq!(
        error_code(duplicate, StatusCode::CONFLICT).await,
        "organization_exists"
    );
    assert_eq!(count_organizations(&app.admin, account_id).await, 1);
    let memberships: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM organization_memberships WHERE user_account_id = $1",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(memberships, 1);
}

#[tokio::test]
async fn concurrent_organization_bootstrap_rolls_back_the_loser_without_orphans() {
    let app = TestApp::new().await;
    let (email, account_id) = seed_verified_user(&app, "concurrent-org").await;
    let (cookie, _) = login(&app, &email, PASSWORD).await;

    let (first, second) = tokio::join!(
        create_org(&app, &cookie, "Concurrent First"),
        create_org(&app, &cookie, "Concurrent Second"),
    );
    let statuses = [first.status(), second.status()];
    assert!(
        statuses.contains(&StatusCode::CREATED) && statuses.contains(&StatusCode::CONFLICT),
        "expected one created and one conflict, got {statuses:?}"
    );

    let winner_body = if first.status() == StatusCode::CREATED {
        response_json(first).await
    } else {
        response_json(second).await
    };
    let winner_name = winner_body["organization"]["name"]
        .as_str()
        .expect("winner organization name");

    let organizations: Vec<String> = sqlx::query_scalar(
        "SELECT organization.name
         FROM organizations organization
         JOIN organization_memberships membership ON membership.organization_id = organization.id
         WHERE membership.user_account_id = $1",
    )
    .bind(account_id)
    .fetch_all(&app.admin)
    .await
    .unwrap();
    assert_eq!(organizations, vec![winner_name.to_owned()]);
    let occupying: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM organization_memberships
         WHERE user_account_id = $1 AND state IN ('active', 'suspended')",
    )
    .bind(account_id)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(occupying, 1);
}

#[tokio::test]
async fn database_functions_require_verified_account_and_server_derived_owner_context() {
    let app = TestApp::new().await;
    let unverified_email = unique_email("unverified-org");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/auth/register",
            Some(json!({ "email": unverified_email, "password": PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let _ = app.email.take_messages().await;
    let unverified_id: Uuid =
        sqlx::query_scalar("SELECT id FROM user_accounts WHERE normalized_email = $1")
            .bind(&unverified_email)
            .fetch_one(&app.admin)
            .await
            .unwrap();

    let mut transaction = omicx_api::identity::begin_user_transaction(&app.pool, unverified_id)
        .await
        .unwrap();
    let error = sqlx::query(
        "SELECT organization_id, membership_id, organization_name, membership_role, membership_state
         FROM create_organization_with_owner($1)",
    )
    .bind("Unverified Organization")
    .execute(&mut *transaction)
    .await
    .unwrap_err();
    let code = match error {
        sqlx::Error::Database(database_error) => database_error.code().map(|code| code.to_string()),
        _ => None,
    };
    assert_eq!(code.as_deref(), Some("42501"));
    transaction.rollback().await.unwrap();
    assert_eq!(count_organizations(&app.admin, unverified_id).await, 0);

    let error = sqlx::query(
        "SELECT organization_id, membership_id, organization_name, membership_role, membership_state
         FROM create_organization_with_owner($1)",
    )
    .bind("No Context Organization")
    .execute(&app.pool)
    .await
    .unwrap_err();
    let code = match error {
        sqlx::Error::Database(database_error) => database_error.code().map(|code| code.to_string()),
        _ => None,
    };
    assert_eq!(code.as_deref(), Some("28000"));

    let (_, verified_id) = seed_verified_user(&app, "verified-context").await;
    let mut transaction = omicx_api::identity::begin_user_transaction(&app.pool, verified_id)
        .await
        .unwrap();
    let row: (Uuid, Uuid, String, String, String) = sqlx::query_as(
        "SELECT organization_id, membership_id, organization_name, membership_role, membership_state
         FROM create_organization_with_owner($1)",
    )
    .bind("Derived Owner Organization")
    .fetch_one(&mut *transaction)
    .await
    .unwrap();
    transaction.commit().await.unwrap();
    assert_eq!(row.2, "Derived Owner Organization");
    assert_eq!(row.3, "owner");
    assert_eq!(row.4, "active");

    let owner_id: Uuid =
        sqlx::query_scalar("SELECT user_account_id FROM organization_memberships WHERE id = $1")
            .bind(row.1)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(owner_id, verified_id);
}

#[tokio::test]
async fn runtime_role_uses_rls_transaction_context_and_least_privilege_grants() {
    let app = TestApp::new().await;
    let (email_a, account_a) = seed_verified_user(&app, "rls-account-a").await;
    let (cookie_a, _) = login(&app, &email_a, PASSWORD).await;
    let response = create_org(&app, &cookie_a, "RLS Organization A").await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let (email_b, account_b) = seed_verified_user(&app, "rls-account-b").await;
    let (cookie_b, _) = login(&app, &email_b, PASSWORD).await;
    let response = create_org(&app, &cookie_b, "RLS Organization B").await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let role: (bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolbypassrls, rolcanlogin FROM pg_roles WHERE rolname = 'omicx_app'",
    )
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_eq!(role, (false, false, true));

    let mut connection = app.pool.acquire().await.unwrap();

    for (table, query) in [
        ("user_accounts", "SELECT count(*) FROM user_accounts"),
        ("auth_tokens", "SELECT count(*) FROM auth_tokens"),
        ("sessions", "SELECT count(*) FROM sessions"),
        ("organizations", "SELECT count(*) FROM organizations"),
        (
            "organization_memberships",
            "SELECT count(*) FROM organization_memberships",
        ),
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .fetch_one(&mut *connection)
            .await
            .unwrap_or_else(|error| panic!("count {table} without context failed: {error}"));
        assert_eq!(count, 0, "{table} leaked rows without tenant context");
    }

    let mut transaction = connection.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
        .bind(account_a.to_string())
        .execute(&mut *transaction)
        .await
        .unwrap();

    let visible_accounts: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM user_accounts")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert_eq!(visible_accounts, vec![account_a]);
    let visible_orgs: Vec<String> = sqlx::query_scalar("SELECT name FROM organizations")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert_eq!(visible_orgs, vec!["RLS Organization A"]);
    let visible_memberships: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_account_id FROM organization_memberships")
            .fetch_all(&mut *transaction)
            .await
            .unwrap();
    assert_eq!(visible_memberships, vec![account_a]);
    let visible_tokens: Vec<Uuid> = sqlx::query_scalar("SELECT user_account_id FROM auth_tokens")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert!(!visible_tokens.is_empty());
    assert!(visible_tokens.iter().all(|id| *id == account_a));
    let visible_sessions: Vec<Uuid> = sqlx::query_scalar("SELECT user_account_id FROM sessions")
        .fetch_all(&mut *transaction)
        .await
        .unwrap();
    assert!(!visible_sessions.is_empty());
    assert!(visible_sessions.iter().all(|id| *id == account_a));
    transaction.commit().await.unwrap();

    // Transaction-local context is cleared on the same pooled connection after commit.
    let organizations_after_commit: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!(organizations_after_commit, 0);

    let mut wrong_context = connection.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
        .bind(Uuid::new_v4().to_string())
        .execute(&mut *wrong_context)
        .await
        .unwrap();
    let visible_wrong: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations")
        .fetch_one(&mut *wrong_context)
        .await
        .unwrap();
    assert_eq!(visible_wrong, 0);
    wrong_context.rollback().await.unwrap();

    let organization_b = sqlx::query_scalar::<_, Uuid>(
        "SELECT organization.id
         FROM organizations organization
         JOIN organization_memberships membership ON membership.organization_id = organization.id
         WHERE membership.user_account_id = $1",
    )
    .bind(account_b)
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert_ne!(organization_b, Uuid::nil());

    // The runtime role has column-limited read grants and cannot read secrets.
    for query in [
        "SELECT password_hash FROM user_accounts",
        "SELECT token_hash FROM auth_tokens",
        "SELECT token_hash FROM sessions",
    ] {
        let error = sqlx::query(query)
            .fetch_all(&mut *connection)
            .await
            .unwrap_err();
        let code = match error {
            sqlx::Error::Database(database_error) => {
                database_error.code().map(|code| code.to_string())
            }
            _ => None,
        };
        assert_eq!(
            code.as_deref(),
            Some("42501"),
            "query should be denied: {query}"
        );
    }

    // The runtime role cannot directly set verification or write organizations.
    for (query, bind_verified) in [
        (
            "UPDATE user_accounts SET email_verified_at = NOW() WHERE id = $1",
            false,
        ),
        (
            "INSERT INTO user_accounts (id, email, normalized_email, password_hash, email_verified_at)
             VALUES (gen_random_uuid(), 'x@example.com', 'x@example.com', 'hash', NOW())",
            true,
        ),
    ] {
        let error = if bind_verified {
            sqlx::query(query).execute(&mut *connection).await.unwrap_err()
        } else {
            sqlx::query(query)
                .bind(account_a)
                .execute(&mut *connection)
                .await
                .unwrap_err()
        };
        let code = match error {
            sqlx::Error::Database(database_error) => {
                database_error.code().map(|code| code.to_string())
            }
            _ => None,
        };
        assert_eq!(code.as_deref(), Some("42501"));
    }

    let error = sqlx::query(
        "INSERT INTO organizations (id, name) VALUES (gen_random_uuid(), 'Direct Insert')",
    )
    .execute(&mut *connection)
    .await
    .unwrap_err();
    let code = match error {
        sqlx::Error::Database(database_error) => database_error.code().map(|code| code.to_string()),
        _ => None,
    };
    assert_eq!(code.as_deref(), Some("42501"));
}
