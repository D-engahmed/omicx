mod support;

use std::collections::HashSet;

use axum::http::{Method, StatusCode};
use omicx_api::identity::set_user_context;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{TestApp, login, register_and_verify, response_json_with_status, unique_email};
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-Battery-42!";

struct OrgFixture {
    app: TestApp,
    owner_cookie: String,
    owner_user_id: Uuid,
    owner_membership_id: Uuid,
    organization_id: Uuid,
}

struct MemberFixture {
    membership_id: Uuid,
    user_account_id: Uuid,
    email: String,
    cookie: String,
}

fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().expect("expected UUID string")).expect("valid UUID")
}

fn uuid_set(value: &Value, field: &str) -> HashSet<Uuid> {
    value[field]
        .as_array()
        .expect("expected array")
        .iter()
        .map(|item| uuid(&item["conversation_id"]))
        .collect()
}

fn random_digits(length: usize) -> String {
    let value = Uuid::new_v4().as_u128();
    let modulus = 10u128.pow(length as u32);
    format!("{:0width$}", value % modulus, width = length)
}

async fn new_org(prefix: &str) -> OrgFixture {
    let app = TestApp::new().await;
    let owner_email = unique_email(prefix);
    register_and_verify(&app, &owner_email, PASSWORD).await;
    let (owner_cookie, _) = login(&app, &owner_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": format!("Step 06 BPO {prefix}") })),
            Some(&owner_cookie),
        )
        .await;
    let organization = response_json_with_status(response, StatusCode::CREATED).await;
    let organization_id = uuid(&organization["organization"]["id"]);
    let me = me(&app, &owner_cookie).await;
    OrgFixture {
        app,
        owner_cookie,
        owner_user_id: uuid(&me["account"]["id"]),
        owner_membership_id: uuid(&me["membership"]["id"]),
        organization_id,
    }
}

async fn me(app: &TestApp, cookie: &str) -> Value {
    let response = app
        .request(Method::GET, "/api/v1/me", None, None, Some(cookie))
        .await;
    response_json_with_status(response, StatusCode::OK).await
}

async fn create_client_business(org: &OrgFixture, name: &str, timezone: &str) -> Uuid {
    let response = org
        .app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": name, "timezone": timezone })),
            Some(&org.owner_cookie),
        )
        .await;
    let body = response_json_with_status(response, StatusCode::CREATED).await;
    uuid(&body["id"])
}

async fn create_team(org: &OrgFixture, client_business_id: Uuid, name: &str) -> Uuid {
    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            Some(json!({ "name": name })),
            Some(&org.owner_cookie),
        )
        .await;
    let body = response_json_with_status(response, StatusCode::CREATED).await;
    uuid(&body["id"])
}

async fn invite_member(
    org: &OrgFixture,
    prefix: &str,
    role: &str,
    team_ids: &[Uuid],
    client_business_ids: &[Uuid],
) -> MemberFixture {
    let app = &org.app;
    let email = unique_email(prefix);
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": email,
                "role": role,
                "team_ids": team_ids,
                "client_business_ids": client_business_ids
            })),
            Some(&org.owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    app.deliver_outbox_for(&email).await;
    let token = app
        .email
        .take_messages()
        .await
        .into_iter()
        .find(|message| message.to.eq_ignore_ascii_case(&email))
        .expect("invitation email")
        .token;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token, "new_password": PASSWORD })),
            None,
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let (cookie, _) = login(app, &email, PASSWORD).await;
    let me = me(app, &cookie).await;
    MemberFixture {
        membership_id: uuid(&me["membership"]["id"]),
        user_account_id: uuid(&me["account"]["id"]),
        email,
        cookie,
    }
}

async fn seed_channel(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    team_id: Uuid,
    channel_type: &str,
) -> Uuid {
    let (phone_number_id, waba_id) = if channel_type == "whatsapp" {
        (Some(random_digits(15)), Some(random_digits(15)))
    } else {
        (None, None)
    };
    let display_name = if channel_type == "whatsapp" {
        "WhatsApp Channel"
    } else {
        "Website Channel"
    };
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO channel_connections (
             organization_id, client_business_id, channel_type, display_name,
             default_team_id, lifecycle_state, whatsapp_phone_number_id, whatsapp_waba_id
         ) VALUES ($1, $2, $3, $4, $5, 'active', $6, $7)
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_type)
    .bind(display_name)
    .bind(team_id)
    .bind(phone_number_id)
    .bind(waba_id)
    .fetch_one(admin)
    .await
    .expect("seed channel connection")
}

async fn seed_customer(admin: &PgPool, organization_id: Uuid, client_business_id: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO customers (organization_id, client_business_id)
         VALUES ($1, $2) RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .fetch_one(admin)
    .await
    .expect("seed customer")
}

#[allow(clippy::too_many_arguments)]
async fn seed_relative_conversation(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    team_id: Uuid,
    assigned_membership_id: Option<Uuid>,
    status: &str,
    created_ago_seconds: f64,
    unassigned_ago_seconds: Option<f64>,
) -> Uuid {
    let customer_id = seed_customer(admin, organization_id, client_business_id).await;
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO conversations (
             organization_id, client_business_id, channel_connection_id, team_id,
             assigned_membership_id, customer_id, status, created_at, updated_at,
             unassigned_since
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7,
             NOW() - make_interval(secs => $8::double precision),
             NOW(),
             CASE WHEN $9::double precision IS NULL THEN NULL
                  ELSE NOW() - make_interval(secs => $9::double precision) END
         )
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(team_id)
    .bind(assigned_membership_id)
    .bind(customer_id)
    .bind(status)
    .bind(created_ago_seconds)
    .bind(unassigned_ago_seconds)
    .fetch_one(admin)
    .await
    .expect("seed relative conversation")
}

#[allow(clippy::too_many_arguments)]
async fn seed_historical_conversation(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    team_id: Uuid,
    created_at: &str,
) -> Uuid {
    let customer_id = seed_customer(admin, organization_id, client_business_id).await;
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO conversations (
             organization_id, client_business_id, channel_connection_id, team_id,
             customer_id, status, created_at, updated_at
         ) VALUES ($1, $2, $3, $4, $5, 'open', $6::timestamptz, $6::timestamptz)
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(team_id)
    .bind(customer_id)
    .bind(created_at)
    .fetch_one(admin)
    .await
    .expect("seed historical conversation")
}

async fn seed_test_conversation(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    team_id: Uuid,
    creator_membership_id: Uuid,
) -> Uuid {
    let activation_test_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO channel_activation_tests (
             organization_id, client_business_id, channel_connection_id, channel_type,
             test_recipient_phone, code_hash, status, created_by_membership_id, expires_at
         ) VALUES ($1, $2, $3, 'website_chat', NULL, NULL, 'pending', $4,
                   NOW() + INTERVAL '1 hour')
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(creator_membership_id)
    .fetch_one(admin)
    .await
    .expect("seed activation test");
    let test_identity_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO test_identities (
             organization_id, client_business_id, channel_connection_id,
             activation_test_id, provider_identity
         ) VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(activation_test_id)
    .bind(random_digits(12))
    .fetch_one(admin)
    .await
    .expect("seed test identity");
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO conversations (
             organization_id, client_business_id, channel_connection_id, team_id,
             test_identity_id, status, is_activation_test, activation_test_id,
             created_at, updated_at
         ) VALUES ($1, $2, $3, $4, $5, 'open', TRUE, $6,
                   NOW() - INTERVAL '2 hours', NOW() - INTERVAL '2 hours')
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(team_id)
    .bind(test_identity_id)
    .bind(activation_test_id)
    .fetch_one(admin)
    .await
    .expect("seed test conversation")
}

#[allow(clippy::too_many_arguments)]
async fn insert_inbound(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    conversation_id: Uuid,
    author_type: &str,
    timestamp_iso: Option<&str>,
    ago_seconds: Option<f64>,
    body: &str,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO messages (
             organization_id, client_business_id, channel_connection_id, conversation_id,
             direction, author_type, body, provider_message_id, created_at, updated_at
         ) VALUES (
             $1, $2, $3, $4, 'inbound', $5, $6, $7,
             COALESCE($8::timestamptz, NOW() - make_interval(secs => $9::double precision)),
             COALESCE($8::timestamptz, NOW() - make_interval(secs => $9::double precision))
         )
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(conversation_id)
    .bind(author_type)
    .bind(body)
    .bind(format!("in-{}", Uuid::new_v4()))
    .bind(timestamp_iso)
    .bind(ago_seconds)
    .fetch_one(admin)
    .await
    .expect("insert inbound message")
}

#[allow(clippy::too_many_arguments)]
async fn insert_outbound(
    admin: &PgPool,
    organization_id: Uuid,
    client_business_id: Uuid,
    channel_connection_id: Uuid,
    conversation_id: Uuid,
    author_membership_id: Uuid,
    delivery_status: &str,
    created_iso: Option<&str>,
    created_ago_seconds: Option<f64>,
    status_iso: Option<&str>,
    status_ago_seconds: Option<f64>,
    body: &str,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO messages (
             organization_id, client_business_id, channel_connection_id, conversation_id,
             direction, author_type, author_membership_id, body, delivery_status,
             queued_at, accepted_at, sent_at, delivered_at, read_at, failed_at,
             created_at, updated_at
         ) VALUES (
             $1, $2, $3, $4, 'outbound', 'agent', $5, $6, $7,
             CASE WHEN $7 = 'queued' THEN
                 COALESCE($8::timestamptz, NOW() - make_interval(secs => $9::double precision))
                 ELSE NULL END,
             CASE WHEN $7 = 'accepted' THEN
                 COALESCE($10::timestamptz, NOW() - make_interval(secs => $11::double precision))
                 ELSE NULL END,
             CASE WHEN $7 = 'sent' THEN
                 COALESCE($10::timestamptz, NOW() - make_interval(secs => $11::double precision))
                 ELSE NULL END,
             CASE WHEN $7 = 'delivered' THEN
                 COALESCE($10::timestamptz, NOW() - make_interval(secs => $11::double precision))
                 ELSE NULL END,
             CASE WHEN $7 = 'read' THEN
                 COALESCE($10::timestamptz, NOW() - make_interval(secs => $11::double precision))
                 ELSE NULL END,
             CASE WHEN $7 = 'failed' THEN
                 COALESCE($10::timestamptz, NOW() - make_interval(secs => $11::double precision))
                 ELSE NULL END,
             COALESCE($8::timestamptz, NOW() - make_interval(secs => $9::double precision)),
             COALESCE($8::timestamptz, NOW() - make_interval(secs => $9::double precision))
         )
         RETURNING id",
    )
    .bind(organization_id)
    .bind(client_business_id)
    .bind(channel_connection_id)
    .bind(conversation_id)
    .bind(author_membership_id)
    .bind(body)
    .bind(delivery_status)
    .bind(created_iso)
    .bind(created_ago_seconds)
    .bind(status_iso)
    .bind(status_ago_seconds)
    .fetch_one(admin)
    .await
    .expect("insert outbound message")
}

async fn resolve_conversation(admin: &PgPool, conversation_id: Uuid, resolver: Uuid) {
    sqlx::query(
        "UPDATE conversations
            SET status = 'resolved', resolved_at = NOW(), resolved_by_membership_id = $2,
                updated_at = NOW()
          WHERE id = $1",
    )
    .bind(conversation_id)
    .bind(resolver)
    .execute(admin)
    .await
    .expect("resolve seeded conversation");
}

async fn archive_client_business(admin: &PgPool, client_business_id: Uuid) {
    sqlx::query(
        "UPDATE client_businesses
            SET lifecycle_state = 'archived', updated_at = NOW()
          WHERE id = $1",
    )
    .bind(client_business_id)
    .execute(admin)
    .await
    .expect("archive client business");
}

async fn get_live(app: &TestApp, cookie: &str) -> Value {
    let response = app
        .request(
            Method::GET,
            "/api/v1/operations/live",
            None,
            None,
            Some(cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await
}

async fn get_summary(app: &TestApp, cookie: &str, query: &str) -> Value {
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/operations/summary{query}"),
            None,
            None,
            Some(cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await
}

fn by_id<'a>(items: &'a Value, field: &str, id: Uuid) -> Option<&'a Value> {
    items.as_array().and_then(|array| {
        array
            .iter()
            .find(|item| item[field].as_str() == Some(&id.to_string()))
    })
}

#[tokio::test]
async fn operations_reporting_enforces_roles_scope_organization_validation_and_rls() {
    let org = new_org("scope").await;
    let cb1 = create_client_business(&org, "Cairo Care", "Africa/Cairo").await;
    let cb2 = create_client_business(&org, "Tokyo Care", "Asia/Tokyo").await;
    let team1 = create_team(&org, cb1, "Cairo Team").await;
    let team2 = create_team(&org, cb2, "Tokyo Team").await;
    let admin = invite_member(&org, "step06-admin", "administrator", &[], &[]).await;
    let supervisor = invite_member(&org, "step06-supervisor", "supervisor", &[], &[cb1]).await;
    let unassigned_supervisor =
        invite_member(&org, "step06-supervisor-empty", "supervisor", &[], &[cb1]).await;
    let support = invite_member(&org, "step06-support", "support_agent", &[team1], &[]).await;
    let response = org
        .app
        .api_json(
            Method::DELETE,
            &format!(
                "/api/v1/supervisor-assignments/{}/{}",
                unassigned_supervisor.membership_id, cb1
            ),
            None,
            Some(&org.owner_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;

    let channel1 = seed_channel(
        &org.app.admin,
        org.organization_id,
        cb1,
        team1,
        "website_chat",
    )
    .await;
    let channel2 = seed_channel(
        &org.app.admin,
        org.organization_id,
        cb2,
        team2,
        "website_chat",
    )
    .await;
    let cb1_conversation = seed_relative_conversation(
        &org.app.admin,
        org.organization_id,
        cb1,
        channel1,
        team1,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    let cb2_conversation = seed_relative_conversation(
        &org.app.admin,
        org.organization_id,
        cb2,
        channel2,
        team2,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;

    let other_org = new_org("scope-other").await;
    let other_cb = create_client_business(&other_org, "Other Org Care", "UTC").await;
    let other_team = create_team(&other_org, other_cb, "Other Team").await;
    let other_channel = seed_channel(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_team,
        "website_chat",
    )
    .await;
    let other_conversation = seed_relative_conversation(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_channel,
        other_team,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;

    // Permission projection: Owner/Administrator/Supervisor only.
    for (cookie, expected) in [
        (&org.owner_cookie, true),
        (&admin.cookie, true),
        (&supervisor.cookie, true),
        (&support.cookie, false),
        (&unassigned_supervisor.cookie, true),
    ] {
        let me = me(&org.app, cookie).await;
        let has_permission = me["permissions"]
            .as_array()
            .expect("permissions")
            .iter()
            .any(|item| item == "view_operations");
        assert_eq!(has_permission, expected);
    }

    // Unauthenticated calls are rejected.
    for uri in [
        "/api/v1/operations/live",
        "/api/v1/operations/summary?from=2026-03-08&to=2026-03-08",
    ] {
        let response = org.app.request(Method::GET, uri, None, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    // Support Agents are always denied, even when they can view the Inbox.
    for uri in [
        "/api/v1/operations/live",
        "/api/v1/operations/summary?from=2026-03-08&to=2026-03-08",
    ] {
        let response = org
            .app
            .request(Method::GET, uri, None, None, Some(&support.cookie))
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = response_json_with_status(response, StatusCode::FORBIDDEN).await;
        assert_eq!(body["error"]["code"], "forbidden");
    }

    // Owner and Administrator see every Client Business in their Organization.
    for cookie in [&org.owner_cookie, &admin.cookie] {
        let live = get_live(&org.app, cookie).await;
        let queue_businesses: HashSet<Uuid> = live["queues"]
            .as_array()
            .expect("queues")
            .iter()
            .map(|queue| uuid(&queue["client_business_id"]))
            .collect();
        assert_eq!(queue_businesses, HashSet::from([cb1, cb2]));
        assert!(uuid_set(&live, "unassigned_conversations").contains(&cb1_conversation));
        assert!(uuid_set(&live, "unassigned_conversations").contains(&cb2_conversation));
        assert!(!uuid_set(&live, "unassigned_conversations").contains(&other_conversation));

        let summary = get_summary(&org.app, cookie, "?from=2026-03-08&to=2026-03-08").await;
        let summary_businesses: HashSet<Uuid> = summary["client_businesses"]
            .as_array()
            .expect("client_businesses")
            .iter()
            .map(|business| uuid(&business["client_business_id"]))
            .collect();
        assert_eq!(summary_businesses, HashSet::from([cb1, cb2]));
    }

    // Supervisor is restricted to assigned Client Businesses.
    let supervisor_live = get_live(&org.app, &supervisor.cookie).await;
    assert_eq!(
        uuid_set(&supervisor_live, "unassigned_conversations"),
        HashSet::from([cb1_conversation])
    );
    assert_eq!(
        uuid_set(&supervisor_live, "delayed_conversations"),
        HashSet::from([cb1_conversation])
    );
    assert!(
        supervisor_live["queues"]
            .as_array()
            .expect("queues")
            .iter()
            .all(|queue| uuid(&queue["client_business_id"]) == cb1)
    );
    let supervisor_summary = get_summary(
        &org.app,
        &supervisor.cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    let supervisor_businesses: Vec<Uuid> = supervisor_summary["client_businesses"]
        .as_array()
        .expect("client_businesses")
        .iter()
        .map(|business| uuid(&business["client_business_id"]))
        .collect();
    assert_eq!(supervisor_businesses, vec![cb1]);

    // An unassigned Supervisor receives empty, non-leaking results.
    let empty_live = get_live(&org.app, &unassigned_supervisor.cookie).await;
    assert_eq!(empty_live["queues"], json!([]));
    assert_eq!(empty_live["unassigned_conversations"], json!([]));
    assert_eq!(empty_live["delayed_conversations"], json!([]));
    assert_eq!(empty_live["agent_workload"], json!([]));
    assert_eq!(empty_live["truncated"].as_bool(), Some(false));
    let empty_summary = get_summary(
        &org.app,
        &unassigned_supervisor.cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    assert_eq!(empty_summary["client_businesses"], json!([]));

    // Organization isolation: Org B sees only its own Client Business.
    let other_live = get_live(&other_org.app, &other_org.owner_cookie).await;
    assert_eq!(
        uuid_set(&other_live, "unassigned_conversations"),
        HashSet::from([other_conversation])
    );
    assert!(
        other_live["queues"]
            .as_array()
            .expect("queues")
            .iter()
            .all(|queue| uuid(&queue["client_business_id"]) == other_cb)
    );
    let other_summary = get_summary(
        &other_org.app,
        &other_org.owner_cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    let other_businesses: Vec<Uuid> = other_summary["client_businesses"]
        .as_array()
        .expect("client_businesses")
        .iter()
        .map(|business| uuid(&business["client_business_id"]))
        .collect();
    assert_eq!(other_businesses, vec![other_cb]);

    // Selected-period validation is bounded and rejects malformed input.
    for query in [
        "",
        "?from=2026-03-08",
        "?to=2026-03-08",
        "?from=2026-02-30&to=2026-03-08",
        "?from=2026-03-09&to=2026-03-08",
        "?from=2024-01-01&to=2025-01-01",
        "?from=1999-12-31&to=2000-01-01",
    ] {
        let response = org
            .app
            .request(
                Method::GET,
                &format!("/api/v1/operations/summary{query}"),
                None,
                None,
                Some(&org.owner_cookie),
            )
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "query: {query}");
        let body = response_json_with_status(response, StatusCode::BAD_REQUEST).await;
        assert_eq!(body["error"]["code"], "validation_error");
    }
    // A full leap year is exactly 366 inclusive days and is accepted.
    get_summary(
        &org.app,
        &org.owner_cookie,
        "?from=2028-01-01&to=2028-12-31",
    )
    .await;

    // Runtime DB role remains constrained by RLS even if application scoping
    // were bypassed.
    let mut transaction = org.app.pool.begin().await.expect("runtime transaction");
    set_user_context(&mut transaction, org.owner_user_id)
        .await
        .expect("set owner context");
    let visible: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM conversations
          WHERE id = ANY($1)
          ORDER BY id",
    )
    .bind(vec![cb1_conversation, cb2_conversation, other_conversation])
    .fetch_all(&mut *transaction)
    .await
    .expect("owner RLS query");
    assert!(visible.contains(&cb1_conversation));
    assert!(visible.contains(&cb2_conversation));
    assert!(!visible.contains(&other_conversation));
    transaction.commit().await.expect("commit owner RLS");

    let mut transaction = org
        .app
        .pool
        .begin()
        .await
        .expect("supervisor runtime transaction");
    set_user_context(&mut transaction, supervisor.user_account_id)
        .await
        .expect("set supervisor context");
    let visible: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM conversations
          WHERE id = ANY($1)
          ORDER BY id",
    )
    .bind(vec![cb1_conversation, cb2_conversation, other_conversation])
    .fetch_all(&mut *transaction)
    .await
    .expect("supervisor RLS query");
    assert_eq!(visible, vec![cb1_conversation]);
    transaction.commit().await.expect("commit supervisor RLS");

    // Only the narrowly scoped reporting entry points are executable by the
    // runtime role; internal helpers and the tracking trigger remain revoked.
    for (signature, expected) in [
        ("app_track_conversation_unassigned_since()", false),
        ("app_operations_authorized_businesses()", false),
        (
            "app_operations_open_conversation_metrics(timestamp with time zone)",
            false,
        ),
        ("operations_live_queues(timestamp with time zone)", true),
        (
            "operations_live_conversations(integer, timestamp with time zone)",
            true,
        ),
        ("operations_live_workload()", true),
        (
            "operations_summary(date, date, timestamp with time zone)",
            true,
        ),
    ] {
        let allowed: bool =
            sqlx::query_scalar("SELECT has_function_privilege('omicx_app', $1, 'EXECUTE')")
                .bind(signature)
                .fetch_one(&org.app.admin)
                .await
                .expect("function privilege lookup");
        assert_eq!(
            allowed, expected,
            "unexpected EXECUTE grant for {signature}"
        );
    }

    // The SQL reporting functions independently deny Support Agents even if
    // called directly with an authenticated transaction context.
    let mut transaction = org
        .app
        .pool
        .begin()
        .await
        .expect("support runtime transaction");
    set_user_context(&mut transaction, support.user_account_id)
        .await
        .expect("set support context");
    let support_live_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM operations_live_queues(NOW())")
            .fetch_one(&mut *transaction)
            .await
            .expect("support direct live function");
    let support_summary_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operations_summary(DATE '2026-03-08', DATE '2026-03-08', NOW())",
    )
    .fetch_one(&mut *transaction)
    .await
    .expect("support direct summary function");
    assert_eq!(support_live_count, 0);
    assert_eq!(support_summary_count, 0);
    transaction.commit().await.expect("commit support query");

    // The SQL summary function also guards its own maximum inclusive range.
    let mut transaction = org.app.pool.begin().await.expect("owner range transaction");
    set_user_context(&mut transaction, org.owner_user_id)
        .await
        .expect("set owner range context");
    let oversized_summary_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operations_summary(DATE '2024-01-01', DATE '2025-01-01', NOW())",
    )
    .fetch_one(&mut *transaction)
    .await
    .expect("oversized direct summary function");
    assert_eq!(oversized_summary_count, 0);
    transaction.commit().await.expect("commit range query");

    // The queue-clock consistency constraint rejects an unassigned Open
    // Conversation with no unassigned_since.
    let invalid_update =
        sqlx::query("UPDATE conversations SET unassigned_since = NULL WHERE id = $1")
            .bind(cb1_conversation)
            .execute(&org.app.admin)
            .await;
    assert!(invalid_update.is_err());
}

#[tokio::test]
async fn live_operations_reports_delays_workload_statuses_and_queue_resets() {
    let org = new_org("live").await;
    let cb1 = create_client_business(&org, "Cairo Care", "Africa/Cairo").await;
    let cb2 = create_client_business(&org, "Tokyo Care", "Asia/Tokyo").await;
    let cb3 = create_client_business(&org, "Archive Care", "UTC").await;
    let team1 = create_team(&org, cb1, "Cairo Team").await;
    let escalations = create_team(&org, cb1, "Escalations Team").await;
    let team2 = create_team(&org, cb2, "Tokyo Team").await;
    let team3 = create_team(&org, cb3, "Archive Team").await;
    let support = invite_member(&org, "step06-live-agent", "support_agent", &[team1], &[]).await;
    let supervisor = invite_member(&org, "step06-live-supervisor", "supervisor", &[], &[cb1]).await;

    let admin = &org.app.admin;
    let website1 = seed_channel(admin, org.organization_id, cb1, team1, "website_chat").await;
    let whatsapp1 = seed_channel(admin, org.organization_id, cb1, team1, "whatsapp").await;

    let unassigned_delayed = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    let unassigned_recent = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        1800.0,
        Some(600.0),
    )
    .await;
    let unassigned_just_over = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        1800.0,
        Some(902.0),
    )
    .await;

    let assigned_unanswered_delayed = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        10800.0,
        None,
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        assigned_unanswered_delayed,
        "visitor",
        None,
        Some(3660.0),
        "Old visitor message",
    )
    .await;

    let assigned_replied_recent = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        7200.0,
        None,
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        assigned_replied_recent,
        "visitor",
        None,
        Some(4200.0),
        "Please help",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        assigned_replied_recent,
        support.membership_id,
        "delivered",
        None,
        Some(3900.0),
        None,
        Some(3900.0),
        "Help is on the way",
    )
    .await;

    let mut whatsapp_status_conversations = Vec::new();
    for status in ["queued", "accepted", "failed", "sent", "delivered", "read"] {
        let conversation_id = seed_relative_conversation(
            admin,
            org.organization_id,
            cb1,
            whatsapp1,
            team1,
            Some(support.membership_id),
            "open",
            10800.0,
            None,
        )
        .await;
        insert_inbound(
            admin,
            org.organization_id,
            cb1,
            whatsapp1,
            conversation_id,
            "customer",
            None,
            Some(7200.0),
            "WhatsApp customer message",
        )
        .await;
        insert_outbound(
            admin,
            org.organization_id,
            cb1,
            whatsapp1,
            conversation_id,
            support.membership_id,
            status,
            None,
            Some(3600.0),
            None,
            if status == "queued" {
                None
            } else {
                Some(3500.0)
            },
            "WhatsApp reply",
        )
        .await;
        whatsapp_status_conversations.push((status, conversation_id));
    }

    let assigned_recent_unanswered = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        7200.0,
        None,
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        assigned_recent_unanswered,
        "visitor",
        None,
        Some(3000.0),
        "Recent visitor message",
    )
    .await;

    let assigned_pending = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "pending",
        10800.0,
        None,
    )
    .await;
    let pending_unassigned = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "pending",
        10800.0,
        Some(1200.0),
    )
    .await;
    let resolved = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    resolve_conversation(admin, resolved, org.owner_membership_id).await;

    let test_conversation = seed_test_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        org.owner_membership_id,
    )
    .await;
    sqlx::query(
        "UPDATE conversations
            SET unassigned_since = NOW() - INTERVAL '20 minutes'
          WHERE id = $1",
    )
    .bind(test_conversation)
    .execute(admin)
    .await
    .expect("backdate test conversation queue clock");
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        test_conversation,
        "test_identity",
        None,
        Some(7200.0),
        "Activation test message",
    )
    .await;

    // Returning to queue and transferring to another Team both reset the
    // unassigned clock even when the Conversation is old.
    let return_flow = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        10800.0,
        None,
    )
    .await;
    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{return_flow}/return-to-queue"),
            None,
            Some(&support.cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let reset_after_return: bool = sqlx::query_scalar(
        "SELECT unassigned_since > NOW() - INTERVAL '1 minute'
         FROM conversations WHERE id = $1",
    )
    .bind(return_flow)
    .fetch_one(admin)
    .await
    .expect("returned conversation clock");
    assert!(reset_after_return);

    let mid_live = get_live(&org.app, &org.owner_cookie).await;
    let mid_return = by_id(
        &mid_live["unassigned_conversations"],
        "conversation_id",
        return_flow,
    )
    .expect("returned conversation appears unassigned");
    assert_eq!(mid_return["is_unassigned"].as_bool(), Some(true));
    assert_eq!(mid_return["is_delayed"].as_bool(), Some(false));
    assert_eq!(mid_return["delayed_unassigned"].as_bool(), Some(false));

    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{return_flow}/claim"),
            None,
            Some(&support.cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let claimed_live = get_live(&org.app, &org.owner_cookie).await;
    assert!(
        by_id(
            &claimed_live["unassigned_conversations"],
            "conversation_id",
            return_flow
        )
        .is_none()
    );
    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{return_flow}/return-to-queue"),
            None,
            Some(&support.cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;

    let team_transfer = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        10800.0,
        None,
    )
    .await;
    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{team_transfer}/transfer"),
            Some(json!({ "team_id": escalations })),
            Some(&org.owner_cookie),
        )
        .await;
    let transferred = response_json_with_status(response, StatusCode::OK).await;
    assert_eq!(transferred["team_id"], escalations.to_string());
    assert!(transferred["assigned_membership_id"].is_null());
    let reset_after_transfer: bool = sqlx::query_scalar(
        "SELECT unassigned_since > NOW() - INTERVAL '1 minute'
         FROM conversations WHERE id = $1",
    )
    .bind(team_transfer)
    .fetch_one(admin)
    .await
    .expect("transferred conversation clock");
    assert!(reset_after_transfer);

    // Second Client Business and archived Client Business.
    let website2 = seed_channel(admin, org.organization_id, cb2, team2, "website_chat").await;
    let cb2_unassigned = seed_relative_conversation(
        admin,
        org.organization_id,
        cb2,
        website2,
        team2,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    let website3 = seed_channel(admin, org.organization_id, cb3, team3, "website_chat").await;
    let _archived_conversation = seed_relative_conversation(
        admin,
        org.organization_id,
        cb3,
        website3,
        team3,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    archive_client_business(admin, cb3).await;

    let live = get_live(&org.app, &org.owner_cookie).await;
    assert_eq!(live["truncated"].as_bool(), Some(false));

    let queues = &live["queues"];
    let cb1_team1 = queues
        .as_array()
        .expect("queues")
        .iter()
        .find(|queue| uuid(&queue["client_business_id"]) == cb1 && uuid(&queue["team_id"]) == team1)
        .expect("CB1 Team1 queue");
    assert_eq!(cb1_team1["client_business_name"], "Cairo Care");
    assert_eq!(cb1_team1["client_business_timezone"], "Africa/Cairo");
    assert_eq!(cb1_team1["open_count"], 13);
    assert_eq!(cb1_team1["pending_count"], 2);
    assert_eq!(cb1_team1["unassigned_open_count"], 4);
    assert_eq!(cb1_team1["delayed_open_count"], 6);

    let cb1_escalations = queues
        .as_array()
        .expect("queues")
        .iter()
        .find(|queue| {
            uuid(&queue["client_business_id"]) == cb1 && uuid(&queue["team_id"]) == escalations
        })
        .expect("CB1 Escalations queue");
    assert_eq!(cb1_escalations["open_count"], 1);
    assert_eq!(cb1_escalations["pending_count"], 0);
    assert_eq!(cb1_escalations["unassigned_open_count"], 1);
    assert_eq!(cb1_escalations["delayed_open_count"], 0);

    assert!(
        queues
            .as_array()
            .expect("queues")
            .iter()
            .all(|queue| uuid(&queue["client_business_id"]) != cb3)
    );

    let unassigned_ids = uuid_set(&live, "unassigned_conversations");
    assert_eq!(
        unassigned_ids,
        HashSet::from([
            unassigned_delayed,
            unassigned_recent,
            unassigned_just_over,
            return_flow,
            team_transfer,
            cb2_unassigned,
        ])
    );
    let delayed_ids = uuid_set(&live, "delayed_conversations");
    assert_eq!(
        delayed_ids,
        HashSet::from([
            unassigned_delayed,
            unassigned_just_over,
            assigned_unanswered_delayed,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "queued")
                .expect("queued")
                .1,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "accepted")
                .expect("accepted")
                .1,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "failed")
                .expect("failed")
                .1,
            cb2_unassigned,
        ])
    );
    assert!(!delayed_ids.contains(&unassigned_recent));
    assert!(!delayed_ids.contains(&return_flow));
    assert!(!delayed_ids.contains(&team_transfer));
    assert!(!delayed_ids.contains(&assigned_replied_recent));
    assert!(!delayed_ids.contains(&assigned_recent_unanswered));
    for (status, conversation_id) in &whatsapp_status_conversations {
        let expected_delayed = matches!(*status, "queued" | "accepted" | "failed");
        assert_eq!(
            delayed_ids.contains(conversation_id),
            expected_delayed,
            "unexpected delay state for WhatsApp status {status}"
        );
    }
    assert!(!unassigned_ids.contains(&assigned_unanswered_delayed));
    assert!(!unassigned_ids.contains(&assigned_pending));
    assert!(!unassigned_ids.contains(&pending_unassigned));
    assert!(!unassigned_ids.contains(&resolved));
    assert!(!unassigned_ids.contains(&test_conversation));
    assert!(!delayed_ids.contains(&pending_unassigned));
    assert!(!delayed_ids.contains(&resolved));
    assert!(!delayed_ids.contains(&test_conversation));

    let returned = by_id(
        &live["unassigned_conversations"],
        "conversation_id",
        return_flow,
    )
    .expect("return-to-queue conversation");
    assert_eq!(returned["delayed_unassigned"].as_bool(), Some(false));
    assert_eq!(returned["is_delayed"].as_bool(), Some(false));
    let transferred_view = by_id(
        &live["unassigned_conversations"],
        "conversation_id",
        team_transfer,
    )
    .expect("transferred conversation");
    assert_eq!(uuid(&transferred_view["team_id"]), escalations);
    assert_eq!(
        transferred_view["delayed_unassigned"].as_bool(),
        Some(false)
    );
    assert_eq!(transferred_view["is_delayed"].as_bool(), Some(false));

    let unanswered = by_id(
        &live["delayed_conversations"],
        "conversation_id",
        assigned_unanswered_delayed,
    )
    .expect("unanswered delayed conversation");
    assert_eq!(unanswered["is_unassigned"].as_bool(), Some(false));
    assert_eq!(unanswered["delayed_unanswered"].as_bool(), Some(true));
    assert_eq!(unanswered["assigned_to_email"], support.email);

    assert_eq!(
        by_id(
            &live["unassigned_conversations"],
            "conversation_id",
            unassigned_delayed
        )
        .expect("unassigned delayed")["delayed_unassigned"]
            .as_bool(),
        Some(true)
    );
    assert_eq!(
        by_id(
            &live["unassigned_conversations"],
            "conversation_id",
            unassigned_recent
        )
        .expect("unassigned recent")["is_delayed"]
            .as_bool(),
        Some(false)
    );

    let cb1_workload: Vec<&Value> = live["agent_workload"]
        .as_array()
        .expect("agent_workload")
        .iter()
        .filter(|row| uuid(&row["client_business_id"]) == cb1)
        .collect();
    assert_eq!(cb1_workload.len(), 1);
    assert_eq!(
        cb1_workload[0]["membership_id"],
        support.membership_id.to_string()
    );
    assert_eq!(cb1_workload[0]["email"], support.email);
    assert_eq!(cb1_workload[0]["role"], "support_agent");
    assert_eq!(cb1_workload[0]["open_count"], 9);
    assert_eq!(cb1_workload[0]["pending_count"], 1);
    assert_eq!(cb1_workload[0]["total_count"], 10);

    // Supervisor scope on the live endpoint excludes CB2 and archived CB3.
    let supervisor_live = get_live(&org.app, &supervisor.cookie).await;
    assert_eq!(
        uuid_set(&supervisor_live, "unassigned_conversations"),
        HashSet::from([
            unassigned_delayed,
            unassigned_recent,
            unassigned_just_over,
            return_flow,
            team_transfer,
        ])
    );
    assert_eq!(
        uuid_set(&supervisor_live, "delayed_conversations"),
        HashSet::from([
            unassigned_delayed,
            unassigned_just_over,
            assigned_unanswered_delayed,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "queued")
                .expect("queued")
                .1,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "accepted")
                .expect("accepted")
                .1,
            whatsapp_status_conversations
                .iter()
                .find(|(status, _)| *status == "failed")
                .expect("failed")
                .1,
        ])
    );
    assert!(
        supervisor_live["queues"]
            .as_array()
            .expect("queues")
            .iter()
            .all(|queue| uuid(&queue["client_business_id"]) == cb1)
    );
    assert!(
        supervisor_live["agent_workload"]
            .as_array()
            .expect("workload")
            .iter()
            .all(|row| uuid(&row["client_business_id"]) == cb1)
    );

    // Transferring an already-unassigned Conversation to another Team starts a
    // fresh queue clock for the receiving Team.
    let unassigned_transfer = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        10800.0,
        Some(7200.0),
    )
    .await;
    let before_unassigned_transfer = get_live(&org.app, &org.owner_cookie).await;
    assert!(
        uuid_set(&before_unassigned_transfer, "delayed_conversations")
            .contains(&unassigned_transfer)
    );
    let response = org
        .app
        .api_json(
            Method::POST,
            &format!("/api/v1/conversations/{unassigned_transfer}/transfer"),
            Some(json!({ "team_id": escalations })),
            Some(&org.owner_cookie),
        )
        .await;
    response_json_with_status(response, StatusCode::OK).await;
    let reset_after_unassigned_transfer: bool = sqlx::query_scalar(
        "SELECT unassigned_since > NOW() - INTERVAL '1 minute'
         FROM conversations WHERE id = $1",
    )
    .bind(unassigned_transfer)
    .fetch_one(admin)
    .await
    .expect("transferred unassigned conversation clock");
    assert!(reset_after_unassigned_transfer);
    let after_unassigned_transfer = get_live(&org.app, &org.owner_cookie).await;
    assert!(
        !uuid_set(&after_unassigned_transfer, "delayed_conversations")
            .contains(&unassigned_transfer)
    );
    let transferred_unassigned = by_id(
        &after_unassigned_transfer["unassigned_conversations"],
        "conversation_id",
        unassigned_transfer,
    )
    .expect("transferred unassigned conversation remains queued");
    assert_eq!(
        transferred_unassigned["delayed_unassigned"].as_bool(),
        Some(false)
    );
    assert_eq!(transferred_unassigned["is_delayed"].as_bool(), Some(false));

    // A qualifying inbound reopens a Pending Conversation to Open and starts a
    // fresh unassigned clock rather than inheriting the Pending backlog age.
    sqlx::query("UPDATE conversations SET status = 'open' WHERE id = $1")
        .bind(pending_unassigned)
        .execute(admin)
        .await
        .expect("reopen pending conversation");
    let reset_after_reopen: bool = sqlx::query_scalar(
        "SELECT unassigned_since > NOW() - INTERVAL '1 minute'
         FROM conversations WHERE id = $1",
    )
    .bind(pending_unassigned)
    .fetch_one(admin)
    .await
    .expect("reopened conversation clock");
    assert!(reset_after_reopen);
    let after_reopen = get_live(&org.app, &org.owner_cookie).await;
    let reopened = by_id(
        &after_reopen["unassigned_conversations"],
        "conversation_id",
        pending_unassigned,
    )
    .expect("reopened unassigned conversation appears");
    assert_eq!(reopened["delayed_unassigned"].as_bool(), Some(false));
    assert_eq!(reopened["is_delayed"].as_bool(), Some(false));

    let response = org
        .app
        .request(
            Method::GET,
            "/api/v1/operations/live",
            None,
            None,
            Some(&support.cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn summary_respects_timezones_cohorts_first_response_channels_and_exclusions() {
    let org = new_org("summary").await;
    let cb1 = create_client_business(&org, "Cairo Care", "Africa/Cairo").await;
    let cb2 = create_client_business(&org, "New York Care", "America/New_York").await;
    let cb3 = create_client_business(&org, "Archive Care", "UTC").await;
    let team1 = create_team(&org, cb1, "Cairo Team").await;
    let team2 = create_team(&org, cb2, "New York Team").await;
    let team3 = create_team(&org, cb3, "Archive Team").await;
    let support = invite_member(&org, "step06-summary-agent", "support_agent", &[team1], &[]).await;
    let supervisor =
        invite_member(&org, "step06-summary-supervisor", "supervisor", &[], &[cb1]).await;

    let admin = &org.app.admin;
    let website1 = seed_channel(admin, org.organization_id, cb1, team1, "website_chat").await;
    let whatsapp1 = seed_channel(admin, org.organization_id, cb1, team1, "whatsapp").await;
    let website2 = seed_channel(admin, org.organization_id, cb2, team2, "website_chat").await;
    let whatsapp2 = seed_channel(admin, org.organization_id, cb2, team2, "whatsapp").await;
    let website3 = seed_channel(admin, org.organization_id, cb3, team3, "website_chat").await;

    // CB1 (Africa/Cairo, UTC+2 on 2026-03-08): inclusive local period
    // [2026-03-07T22:00:00Z, 2026-03-08T22:00:00Z).
    let c1 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        team1,
        "2026-03-07T22:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c1,
        "customer",
        Some("2026-03-07T22:00:00Z"),
        None,
        "Boundary start",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c1,
        support.membership_id,
        "failed",
        Some("2026-03-07T22:00:10Z"),
        None,
        Some("2026-03-07T22:00:20Z"),
        None,
        "Failed reply",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c1,
        support.membership_id,
        "queued",
        Some("2026-03-07T22:00:30Z"),
        None,
        None,
        None,
        "Queued reply",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c1,
        support.membership_id,
        "sent",
        Some("2026-03-07T22:00:40Z"),
        None,
        Some("2026-03-07T22:02:00Z"),
        None,
        "First successful sent reply",
    )
    .await;
    resolve_conversation(admin, c1, org.owner_membership_id).await;

    let c2 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        "2026-03-08T21:59:59Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        c2,
        "visitor",
        Some("2026-03-08T21:59:59Z"),
        None,
        "Boundary end",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        c2,
        support.membership_id,
        "delivered",
        Some("2026-03-08T22:00:00Z"),
        None,
        Some("2026-03-08T22:00:59Z"),
        None,
        "Website delivered reply",
    )
    .await;
    resolve_conversation(admin, c2, org.owner_membership_id).await;

    let c3 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        team1,
        "2026-03-07T21:59:59Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c3,
        "customer",
        Some("2026-03-07T21:59:59Z"),
        None,
        "Before boundary",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c3,
        support.membership_id,
        "sent",
        Some("2026-03-07T22:00:10Z"),
        None,
        Some("2026-03-07T22:01:59Z"),
        None,
        "Reply before period",
    )
    .await;
    resolve_conversation(admin, c3, org.owner_membership_id).await;

    let c4 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        team1,
        "2026-03-08T22:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c4,
        "customer",
        Some("2026-03-08T22:00:00Z"),
        None,
        "At exclusive end",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c4,
        support.membership_id,
        "sent",
        Some("2026-03-08T22:00:10Z"),
        None,
        Some("2026-03-08T22:02:00Z"),
        None,
        "Reply at end",
    )
    .await;
    resolve_conversation(admin, c4, org.owner_membership_id).await;

    let c5 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        team1,
        "2026-03-08T10:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c5,
        "customer",
        Some("2026-03-08T10:00:00Z"),
        None,
        "Needs a reply",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c5,
        support.membership_id,
        "accepted",
        Some("2026-03-08T10:00:10Z"),
        None,
        Some("2026-03-08T10:01:00Z"),
        None,
        "Accepted but not successful",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c5,
        support.membership_id,
        "failed",
        Some("2026-03-08T10:00:20Z"),
        None,
        Some("2026-03-08T10:02:00Z"),
        None,
        "Failed reply",
    )
    .await;
    resolve_conversation(admin, c5, org.owner_membership_id).await;

    let c6 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        team1,
        "2026-03-08T11:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c6,
        "customer",
        Some("2026-03-08T11:00:00Z"),
        None,
        "First inbound",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c6,
        "customer",
        Some("2026-03-08T11:00:30Z"),
        None,
        "Second inbound in same conversation",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c6,
        support.membership_id,
        "read",
        Some("2026-03-08T11:01:00Z"),
        None,
        Some("2026-03-08T11:03:00Z"),
        None,
        "Read-only success",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        whatsapp1,
        c6,
        support.membership_id,
        "sent",
        Some("2026-03-08T11:05:00Z"),
        None,
        Some("2026-03-08T11:10:00Z"),
        None,
        "Later successful reply",
    )
    .await;
    resolve_conversation(admin, c6, org.owner_membership_id).await;

    // Test Conversation in the same period must be excluded.
    let test_conversation = seed_test_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        org.owner_membership_id,
    )
    .await;
    sqlx::query(
        "UPDATE conversations SET created_at = $2::timestamptz, updated_at = $2::timestamptz
          WHERE id = $1",
    )
    .bind(test_conversation)
    .bind("2026-03-08T12:00:00Z")
    .execute(admin)
    .await
    .expect("backdate test conversation");
    insert_inbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        test_conversation,
        "test_identity",
        Some("2026-03-08T12:00:00Z"),
        None,
        "Activation test inbound",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb1,
        website1,
        test_conversation,
        support.membership_id,
        "delivered",
        Some("2026-03-08T12:00:10Z"),
        None,
        Some("2026-03-08T12:00:20Z"),
        None,
        "Activation test reply",
    )
    .await;
    resolve_conversation(admin, test_conversation, org.owner_membership_id).await;

    // Current state for CB1: one delayed open Conversation and current
    // support workload (open + pending).
    let _live_delayed = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        None,
        "open",
        7200.0,
        Some(1200.0),
    )
    .await;
    let _live_open_assigned = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "open",
        3600.0,
        None,
    )
    .await;
    let _live_pending_assigned = seed_relative_conversation(
        admin,
        org.organization_id,
        cb1,
        website1,
        team1,
        Some(support.membership_id),
        "pending",
        3600.0,
        None,
    )
    .await;

    // CB2 (America/New_York): 2026-03-08 is a 23-hour DST-start local day,
    // [2026-03-08T05:00:00Z, 2026-03-09T04:00:00Z).
    let n1 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb2,
        website2,
        team2,
        "2026-03-08T05:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n1,
        "visitor",
        Some("2026-03-08T05:00:00Z"),
        None,
        "NY start",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n1,
        support.membership_id,
        "delivered",
        Some("2026-03-08T05:00:10Z"),
        None,
        Some("2026-03-08T05:00:45Z"),
        None,
        "NY first response",
    )
    .await;
    resolve_conversation(admin, n1, org.owner_membership_id).await;

    let n2 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb2,
        whatsapp2,
        team2,
        "2026-03-09T03:59:59Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb2,
        whatsapp2,
        n2,
        "customer",
        Some("2026-03-09T03:59:59Z"),
        None,
        "NY end boundary",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb2,
        whatsapp2,
        n2,
        support.membership_id,
        "accepted",
        Some("2026-03-09T04:00:10Z"),
        None,
        Some("2026-03-09T04:00:20Z"),
        None,
        "NY accepted only",
    )
    .await;
    resolve_conversation(admin, n2, org.owner_membership_id).await;

    let n3 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb2,
        website2,
        team2,
        "2026-03-08T04:59:59Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n3,
        "visitor",
        Some("2026-03-08T04:59:59Z"),
        None,
        "NY before start",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n3,
        support.membership_id,
        "delivered",
        Some("2026-03-08T05:00:10Z"),
        None,
        Some("2026-03-08T05:00:59Z"),
        None,
        "NY excluded reply",
    )
    .await;
    resolve_conversation(admin, n3, org.owner_membership_id).await;

    let n4 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb2,
        website2,
        team2,
        "2026-03-09T04:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n4,
        "visitor",
        Some("2026-03-09T04:00:00Z"),
        None,
        "NY at exclusive end",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb2,
        website2,
        n4,
        support.membership_id,
        "delivered",
        Some("2026-03-09T04:00:10Z"),
        None,
        Some("2026-03-09T04:00:59Z"),
        None,
        "NY excluded reply at end",
    )
    .await;
    resolve_conversation(admin, n4, org.owner_membership_id).await;

    // CB3 archived Client Business: historical cohort remains in Summary,
    // while live operations exclude it.
    let a1 = seed_historical_conversation(
        admin,
        org.organization_id,
        cb3,
        website3,
        team3,
        "2026-03-08T12:00:00Z",
    )
    .await;
    insert_inbound(
        admin,
        org.organization_id,
        cb3,
        website3,
        a1,
        "visitor",
        Some("2026-03-08T12:00:00Z"),
        None,
        "Archived history",
    )
    .await;
    insert_outbound(
        admin,
        org.organization_id,
        cb3,
        website3,
        a1,
        support.membership_id,
        "delivered",
        Some("2026-03-08T12:00:10Z"),
        None,
        Some("2026-03-08T12:00:30Z"),
        None,
        "Archived reply",
    )
    .await;
    resolve_conversation(admin, a1, org.owner_membership_id).await;
    archive_client_business(admin, cb3).await;

    // Another Organization is completely isolated.
    let other_org = new_org("summary-other").await;
    let other_cb = create_client_business(&other_org, "Other Org Care", "UTC").await;
    let other_team = create_team(&other_org, other_cb, "Other Team").await;
    let other_channel = seed_channel(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_team,
        "website_chat",
    )
    .await;
    let other_conversation = seed_historical_conversation(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_channel,
        other_team,
        "2026-03-08T12:00:00Z",
    )
    .await;
    insert_inbound(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_channel,
        other_conversation,
        "visitor",
        Some("2026-03-08T12:00:00Z"),
        None,
        "Other org inbound",
    )
    .await;
    insert_outbound(
        &other_org.app.admin,
        other_org.organization_id,
        other_cb,
        other_channel,
        other_conversation,
        other_org.owner_membership_id,
        "delivered",
        Some("2026-03-08T12:00:10Z"),
        None,
        Some("2026-03-08T12:00:10Z"),
        None,
        "Other org reply",
    )
    .await;
    resolve_conversation(
        &other_org.app.admin,
        other_conversation,
        other_org.owner_membership_id,
    )
    .await;

    let summary = get_summary(
        &org.app,
        &org.owner_cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    assert_eq!(summary["period"]["from"], "2026-03-08");
    assert_eq!(summary["period"]["to"], "2026-03-08");
    assert!(summary["generated_at"].is_string());
    let businesses = &summary["client_businesses"];
    assert_eq!(businesses.as_array().expect("businesses").len(), 3);
    assert!(by_id(businesses, "client_business_id", other_cb).is_none());

    let cb1_summary = by_id(businesses, "client_business_id", cb1).expect("CB1 summary");
    assert_eq!(cb1_summary["client_business_name"], "Cairo Care");
    assert_eq!(cb1_summary["timezone"], "Africa/Cairo");
    assert_eq!(cb1_summary["lifecycle_state"], "active");
    assert_eq!(cb1_summary["period_start"], "2026-03-07T22:00:00Z");
    assert_eq!(cb1_summary["period_end"], "2026-03-08T22:00:00Z");
    assert_eq!(cb1_summary["conversation_count"], 4);
    assert_eq!(cb1_summary["answered_conversation_count"], 3);
    assert_eq!(cb1_summary["unanswered_conversation_count"], 1);
    assert!(
        (cb1_summary["average_first_response_time_seconds"]
            .as_f64()
            .expect("average FRT")
            - 120.0)
            .abs()
            < 1e-9
    );
    assert_eq!(cb1_summary["delayed_conversation_count"], 1);
    let workload = cb1_summary["agent_workload"]
        .as_array()
        .expect("CB1 workload");
    assert_eq!(workload.len(), 1);
    assert_eq!(
        workload[0]["membership_id"],
        support.membership_id.to_string()
    );
    assert_eq!(workload[0]["email"], support.email);
    assert_eq!(workload[0]["open_count"], 1);
    assert_eq!(workload[0]["pending_count"], 1);
    assert_eq!(workload[0]["total_count"], 2);

    let cb2_summary = by_id(businesses, "client_business_id", cb2).expect("CB2 summary");
    assert_eq!(cb2_summary["timezone"], "America/New_York");
    assert_eq!(cb2_summary["lifecycle_state"], "active");
    assert_eq!(cb2_summary["period_start"], "2026-03-08T05:00:00Z");
    assert_eq!(cb2_summary["period_end"], "2026-03-09T04:00:00Z");
    assert_eq!(cb2_summary["conversation_count"], 2);
    assert_eq!(cb2_summary["answered_conversation_count"], 1);
    assert_eq!(cb2_summary["unanswered_conversation_count"], 1);
    assert!(
        (cb2_summary["average_first_response_time_seconds"]
            .as_f64()
            .expect("average FRT")
            - 45.0)
            .abs()
            < 1e-9
    );
    assert_eq!(cb2_summary["delayed_conversation_count"], 0);
    assert_eq!(cb2_summary["agent_workload"], json!([]));

    let cb3_summary = by_id(businesses, "client_business_id", cb3).expect("CB3 summary");
    assert_eq!(cb3_summary["timezone"], "UTC");
    assert_eq!(cb3_summary["lifecycle_state"], "archived");
    assert_eq!(cb3_summary["period_start"], "2026-03-08T00:00:00Z");
    assert_eq!(cb3_summary["period_end"], "2026-03-09T00:00:00Z");
    assert_eq!(cb3_summary["conversation_count"], 1);
    assert_eq!(cb3_summary["answered_conversation_count"], 1);
    assert_eq!(cb3_summary["unanswered_conversation_count"], 0);
    assert!(
        (cb3_summary["average_first_response_time_seconds"]
            .as_f64()
            .expect("average FRT")
            - 30.0)
            .abs()
            < 1e-9
    );
    assert_eq!(cb3_summary["delayed_conversation_count"], 0);
    assert_eq!(cb3_summary["agent_workload"], json!([]));

    // Archived Client Business and Test Conversation do not leak into live view.
    let live = get_live(&org.app, &org.owner_cookie).await;
    assert!(
        live["queues"]
            .as_array()
            .expect("queues")
            .iter()
            .all(|queue| uuid(&queue["client_business_id"]) != cb3)
    );
    let live_unassigned = uuid_set(&live, "unassigned_conversations");
    assert!(!live_unassigned.contains(&test_conversation));
    assert!(live_unassigned.contains(&_live_delayed));
    assert_eq!(
        by_id(
            &live["unassigned_conversations"],
            "conversation_id",
            _live_delayed
        )
        .expect("live delayed")["delayed_unassigned"],
        true
    );

    // Supervisor sees the same CB1 summary and nothing from CB2/CB3.
    let supervisor_summary = get_summary(
        &org.app,
        &supervisor.cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    let supervisor_businesses = supervisor_summary["client_businesses"]
        .as_array()
        .expect("supervisor businesses");
    assert_eq!(supervisor_businesses.len(), 1);
    assert_eq!(uuid(&supervisor_businesses[0]["client_business_id"]), cb1);
    assert_eq!(
        supervisor_businesses[0]["conversation_count"],
        cb1_summary["conversation_count"]
    );

    // Other Organization sees only its own summary.
    let other_summary = get_summary(
        &other_org.app,
        &other_org.owner_cookie,
        "?from=2026-03-08&to=2026-03-08",
    )
    .await;
    let other_businesses = other_summary["client_businesses"]
        .as_array()
        .expect("other businesses");
    assert_eq!(other_businesses.len(), 1);
    assert_eq!(uuid(&other_businesses[0]["client_business_id"]), other_cb);
    assert_eq!(other_businesses[0]["conversation_count"], 1);
    assert!(
        (other_businesses[0]["average_first_response_time_seconds"]
            .as_f64()
            .expect("other average")
            - 10.0)
            .abs()
            < 1e-9
    );

    // Support Agent is denied Summary.
    let response = org
        .app
        .request(
            Method::GET,
            "/api/v1/operations/summary?from=2026-03-08&to=2026-03-08",
            None,
            None,
            Some(&support.cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn live_operations_caps_large_result_sets_and_signals_truncation() {
    let org = new_org("truncate").await;
    let cb = create_client_business(&org, "Large Volume Care", "UTC").await;
    let team = create_team(&org, cb, "Large Team").await;
    let channel = seed_channel(
        &org.app.admin,
        org.organization_id,
        cb,
        team,
        "website_chat",
    )
    .await;
    sqlx::query(
        "INSERT INTO customers (organization_id, client_business_id)
         SELECT $1, $2 FROM generate_series(1, 501)",
    )
    .bind(org.organization_id)
    .bind(cb)
    .execute(&org.app.admin)
    .await
    .expect("bulk seed customers");
    sqlx::query(
        "INSERT INTO conversations (
             organization_id, client_business_id, channel_connection_id, team_id,
             customer_id, status, created_at, updated_at, unassigned_since
         )
         SELECT $1, $2, $3, $4, customer.id, 'open',
                NOW() - INTERVAL '2 hours', NOW() - INTERVAL '2 hours',
                NOW() - INTERVAL '30 minutes'
         FROM customers customer
         WHERE customer.organization_id = $1
           AND customer.client_business_id = $2",
    )
    .bind(org.organization_id)
    .bind(cb)
    .bind(channel)
    .bind(team)
    .execute(&org.app.admin)
    .await
    .expect("bulk seed unassigned conversations");

    let live = get_live(&org.app, &org.owner_cookie).await;
    assert_eq!(live["truncated"].as_bool(), Some(true));
    assert_eq!(
        live["unassigned_conversations"]
            .as_array()
            .expect("unassigned")
            .len(),
        500
    );
    assert_eq!(
        live["delayed_conversations"]
            .as_array()
            .expect("delayed")
            .len(),
        500
    );
    assert_eq!(live["queues"][0]["open_count"], 501);
    assert_eq!(live["queues"][0]["unassigned_open_count"], 501);
    assert_eq!(live["queues"][0]["delayed_open_count"], 501);
}
