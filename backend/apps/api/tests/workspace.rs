mod support;

use axum::http::{Method, StatusCode};
use omicx_api::email::EmailKind;
use serde_json::json;
use support::{
    TestApp, login, register_and_verify, response_error_code, response_json,
    response_json_with_status, unique_email,
};
use uuid::Uuid;

const PASSWORD: &str = "Correct-Horse-Battery-42!";
const NEW_PASSWORD: &str = "New-Correct-Horse-Battery-42!";

async fn owner_app() -> (TestApp, String, String, Uuid) {
    let app = TestApp::new().await;
    let email = unique_email("workspace-owner");
    register_and_verify(&app, &email, PASSWORD).await;
    let (cookie, _) = login(&app, &email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Workspace Test BPO" })),
            Some(&cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response_json(response).await;
    let organization_id = Uuid::parse_str(body["organization"]["id"].as_str().unwrap()).unwrap();
    (app, email, cookie, organization_id)
}

async fn take_invitation_email(app: &TestApp, email: &str) -> String {
    app.deliver_outbox_for(email).await;
    app.email
        .take_messages()
        .await
        .into_iter()
        .find(|message| {
            message.kind == EmailKind::Invitation && message.to.eq_ignore_ascii_case(email)
        })
        .expect("invitation email should be delivered through the encrypted outbox")
        .token
}

#[tokio::test]
async fn workspace_crud_invitation_acceptance_and_role_enforcement_end_to_end() {
    let (app, _owner_email, owner_cookie, organization_id) = owner_app().await;

    // Client Business creation with default IANA timezone.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Acme Client" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let client = response_json(response).await;
    let client_business_id = Uuid::parse_str(client["id"].as_str().unwrap()).unwrap();
    assert_eq!(client["organization_id"], organization_id.to_string());
    assert_eq!(client["timezone"], "Africa/Cairo");
    assert_eq!(client["lifecycle_state"], "active");

    // Invalid timezone is rejected.
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Bad TZ", "timezone": "Not/AZone" })),
            Some(&owner_cookie),
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );

    // Patch Client Business.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/client-businesses/{client_business_id}"),
            Some(json!({ "name": "Acme Client Updated" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["name"], "Acme Client Updated");

    // Nested Team creation and listing.
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            Some(json!({ "name": "Billing Support" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let team = response_json(response).await;
    let team_id = Uuid::parse_str(team["id"].as_str().unwrap()).unwrap();
    assert_eq!(team["client_business_id"], client_business_id.to_string());

    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            None,
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await.as_array().unwrap().len(), 1);

    // Invite Support Agent with required Team scope.
    let support_email = unique_email("support-agent");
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
    let invitation = response_json(response).await;
    assert_eq!(invitation["role"], "support_agent");
    assert_eq!(invitation["status"], "pending");
    assert_eq!(invitation["team_ids"][0], team_id.to_string());

    // No synchronous SMTP: token only exists encrypted in the outbox.
    assert!(app.email.take_messages().await.is_empty());
    let invitation_token = take_invitation_email(&app, &support_email).await;

    // Preview is public, token is not echoed, invalid tokens are generic.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/preview",
            Some(json!({ "token": invitation_token })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let preview = response_json(response).await;
    assert_eq!(preview["organization_name"], "Workspace Test BPO");
    assert_eq!(preview["invited_email"], support_email);
    assert_eq!(preview["role"], "support_agent");
    assert!(preview.get("token").is_none());

    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/preview",
                Some(json!({ "token": "not-a-real-token" })),
                None,
            )
            .await
        )
        .await,
        "invalid_token"
    );

    // Accept as a brand-new account: verified account + membership + scope atomically.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": invitation_token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let accepted = response_json(response).await;
    assert_eq!(accepted["status"], "accepted");
    assert_eq!(accepted["role"], "support_agent");
    assert_eq!(accepted["state"], "active");
    assert_eq!(accepted["organization_id"], organization_id.to_string());

    // Single-use: replay is rejected.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/accept",
                Some(json!({ "token": invitation_token, "new_password": NEW_PASSWORD })),
                None,
            )
            .await
        )
        .await,
        "invitation_already_accepted"
    );

    let (support_cookie, _) = login(&app, &support_email, NEW_PASSWORD).await;
    let response = app
        .request(Method::GET, "/api/v1/me", None, None, Some(&support_cookie))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let me = response_json(response).await;
    assert_eq!(
        me["membership"]["organization"]["id"],
        organization_id.to_string()
    );
    assert_eq!(me["membership"]["role"], "support_agent");

    // Support Agent sees assigned team and Client Business, cannot manage workspace.
    let response = app
        .request(
            Method::GET,
            "/api/v1/client-businesses",
            None,
            None,
            Some(&support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await.as_array().unwrap().len(), 1);
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/client-businesses",
                Some(json!({ "name": "Forbidden Client" })),
                Some(&support_cookie),
            )
            .await
        )
        .await,
        "forbidden"
    );

    // Owner lists memberships (includes the new Support Agent).
    let response = app
        .request(
            Method::GET,
            "/api/v1/memberships",
            None,
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let memberships = response_json(response).await;
    assert_eq!(memberships.as_array().unwrap().len(), 2);
    let support_membership = memberships
        .as_array()
        .unwrap()
        .iter()
        .find(|membership| membership["role"] == "support_agent")
        .unwrap();
    let support_membership_id =
        Uuid::parse_str(support_membership["id"].as_str().unwrap()).unwrap();

    // Role change with active Team Membership is rejected as a scope conflict.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::PATCH,
                &format!("/api/v1/memberships/{support_membership_id}/role"),
                Some(json!({ "role": "supervisor" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "scope_conflict"
    );

    // Team Membership list and deactivation retain history.
    let response = app
        .request(
            Method::GET,
            &format!("/api/v1/teams/{team_id}/memberships"),
            None,
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let team_memberships = response_json(response).await;
    assert_eq!(team_memberships.as_array().unwrap().len(), 1);
    let team_membership_id = Uuid::parse_str(team_memberships[0]["id"].as_str().unwrap()).unwrap();
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/team-memberships/{team_membership_id}/deactivate"),
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let deactivated = response_json(response).await;
    assert_eq!(deactivated["state"], "inactive");
    assert_eq!(deactivated["end_reason"], "deactivated");
    assert!(deactivated["ended_at"].is_string());

    // Now promote to Supervisor after removing the Team scope, then invite supports etc.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{support_membership_id}/role"),
            Some(json!({ "role": "supervisor" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["role"], "supervisor");

    // Assign Supervisor to Client Business.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/supervisor-assignments",
            Some(json!({
                "membership_id": support_membership_id,
                "client_business_id": client_business_id
            })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response_json(response).await["client_business_id"],
        client_business_id.to_string()
    );
    let response = app
        .request(
            Method::GET,
            "/api/v1/supervisor-assignments",
            None,
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await.as_array().unwrap().len(), 1);

    // Supervisor sees assigned Client Business but cannot create teams or join teams.
    let response = app
        .request(
            Method::GET,
            "/api/v1/client-businesses",
            None,
            None,
            Some(&support_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await.as_array().unwrap().len(), 1);
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                &format!("/api/v1/client-businesses/{client_business_id}/teams"),
                Some(json!({ "name": "Forbidden Team" })),
                Some(&support_cookie),
            )
            .await
        )
        .await,
        "forbidden"
    );
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                &format!("/api/v1/teams/{team_id}/memberships"),
                Some(json!({ "membership_id": support_membership_id })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "supervisor_cannot_join_team"
    );

    // Invite an Administrator; every role change/invitation is audited transactionally.
    let admin_email = unique_email("administrator");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({ "email": admin_email, "role": "administrator" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let admin_token = take_invitation_email(&app, &admin_email).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": admin_token, "new_password": NEW_PASSWORD })),
            None,
        )
        .await
        .status(),
        StatusCode::OK
    );
    let (admin_cookie, _) = login(&app, &admin_email, NEW_PASSWORD).await;

    // Administrator cannot invite another Administrator.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations",
                Some(json!({ "email": unique_email("admin-two"), "role": "administrator" })),
                Some(&admin_cookie),
            )
            .await
        )
        .await,
        "forbidden"
    );

    // Administrator cannot modify Owner or promote to Owner.
    let owner_membership_id = memberships
        .as_array()
        .unwrap()
        .iter()
        .find(|membership| membership["role"] == "owner")
        .map(|membership| Uuid::parse_str(membership["id"].as_str().unwrap()).unwrap())
        .unwrap();
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::PATCH,
                &format!("/api/v1/memberships/{owner_membership_id}/role"),
                Some(json!({ "role": "administrator" })),
                Some(&admin_cookie),
            )
            .await
        )
        .await,
        "forbidden"
    );

    // Owner cannot demote the last active Owner.
    // (There are two Owners only if promoted; here Administrator cannot be promoted.
    // Create an Owner through promotion by the Owner first.)
    let admin_memberships = response_json(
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
    let admin_membership_id = admin_memberships
        .as_array()
        .unwrap()
        .iter()
        .find(|membership| membership["email"] == admin_email)
        .map(|membership| Uuid::parse_str(membership["id"].as_str().unwrap()).unwrap())
        .unwrap();
    assert_eq!(
        app.api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{admin_membership_id}/role"),
            Some(json!({ "role": "owner" })),
            Some(&owner_cookie),
        )
        .await
        .status(),
        StatusCode::OK
    );
    // With two active Owners, the original Owner may demote the promoted Owner.
    assert_eq!(
        app.api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{admin_membership_id}/role"),
            Some(json!({ "role": "administrator" })),
            Some(&owner_cookie),
        )
        .await
        .status(),
        StatusCode::OK
    );
    // The remaining active Owner cannot be demoted (last-Owner invariant).
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::PATCH,
                &format!("/api/v1/memberships/{owner_membership_id}/role"),
                Some(json!({ "role": "administrator" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "last_active_owner"
    );

    // Suspension revokes the target's sessions.
    let response = app
        .api_json(
            Method::PATCH,
            &format!("/api/v1/memberships/{support_membership_id}/state"),
            Some(json!({ "state": "suspended" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["state"], "suspended");
    assert_eq!(
        app.request(Method::GET, "/api/v1/me", None, None, Some(&support_cookie))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Audit history is append-only and records key workspace mutations.
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE organization_id = $1 AND action = ANY($2)",
    )
    .bind(organization_id)
    .bind(vec![
        "client_business_created",
        "client_business_updated",
        "team_created",
        "invitation_created",
        "invitation_accepted",
        "team_membership_deactivated",
        "membership_role_changed",
        "owner_promoted",
        "supervisor_assignment_created",
        "membership_suspended",
        "session_revoked",
    ])
    .fetch_one(&app.admin)
    .await
    .unwrap();
    assert!(
        audit_count >= 10,
        "expected audit events, got {audit_count}"
    );
}

#[tokio::test]
async fn invitation_resend_revoke_scope_validation_and_tenant_isolation() {
    let (app, _owner_email, owner_cookie, _organization_id) = owner_app().await;

    // Other tenant setup.
    let other_email = unique_email("other-owner");
    register_and_verify(&app, &other_email, PASSWORD).await;
    let (other_cookie, _) = login(&app, &other_email, PASSWORD).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Other BPO" })),
            Some(&other_cookie),
        )
        .await
        .status(),
        StatusCode::CREATED
    );

    // Supervisor invitations require active Client Business scope.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations",
                Some(json!({ "email": unique_email("bad-supervisor"), "role": "supervisor" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "validation_error"
    );
    // Owner cannot be invited.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations",
                Some(json!({ "email": unique_email("owner-invite"), "role": "owner" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "validation_error"
    );

    // Cross-tenant object identifiers are rejected/not visible.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Other Tenant Client" })),
            Some(&other_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let other_client_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        app.request(
            Method::GET,
            &format!("/api/v1/client-businesses/{other_client_id}"),
            None,
            None,
            Some(&owner_cookie),
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{other_client_id}/teams"),
            Some(json!({ "name": "Stolen Team" })),
            Some(&owner_cookie),
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );

    // Valid invitation for resend/revoke lifecycle.
    let invited_email = unique_email("resend-revoke");
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({ "email": invited_email, "role": "administrator" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let invitation_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let old_token = take_invitation_email(&app, &invited_email).await;

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/invitations/{invitation_id}/resend"),
            None,
            Some(&owner_cookie),
        )
        .await;
    let status = response.status();
    let body = response_json(response).await;
    assert_eq!(status, StatusCode::OK, "resend failed: {body}");
    let new_token = take_invitation_email(&app, &invited_email).await;
    assert_ne!(old_token, new_token);

    // Old token is invalid after resend.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/preview",
                Some(json!({ "token": old_token })),
                None,
            )
            .await
        )
        .await,
        "invalid_token"
    );

    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/invitations/{invitation_id}/revoke"),
            None,
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["status"], "revoked");

    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/accept",
                Some(json!({ "token": new_token, "new_password": NEW_PASSWORD })),
                None,
            )
            .await
        )
        .await,
        "invitation_revoked"
    );
}

#[tokio::test]
async fn existing_account_invitation_requires_authentication_and_matching_email() {
    let (app, _owner_email, owner_cookie, _organization_id) = owner_app().await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Scoped Client" })),
            Some(&owner_cookie),
        )
        .await;
    let client_business_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Existing unaffiliated account (removed its membership? new account just registered).
    let existing_email = unique_email("existing-account");
    register_and_verify(&app, &existing_email, PASSWORD).await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": existing_email,
                "role": "supervisor",
                "client_business_ids": [client_business_id]
            })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let token = take_invitation_email(&app, &existing_email).await;

    // Without a session, using the new-account path reports existing account requires login.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/accept",
                Some(json!({ "token": token, "new_password": NEW_PASSWORD })),
                None,
            )
            .await
        )
        .await,
        "existing_account_requires_login"
    );

    // A different authenticated account cannot accept an invitation for another email.
    let other_email = unique_email("wrong-account");
    register_and_verify(&app, &other_email, PASSWORD).await;
    let (wrong_cookie, _) = login(&app, &other_email, PASSWORD).await;
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations/accept",
                Some(json!({ "token": token })),
                Some(&wrong_cookie),
            )
            .await
        )
        .await,
        "invitation_email_mismatch"
    );

    let (existing_cookie, _) = login(&app, &existing_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token })),
            Some(&existing_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["role"], "supervisor");

    let response = app
        .request(
            Method::GET,
            "/api/v1/me",
            None,
            None,
            Some(&existing_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response_json(response).await["membership"]["role"],
        "supervisor"
    );

    // Occupying an existing Membership slot prevents acceptance of another invitation.
    // Remove the occupying membership directly so the account is free for another invite.
    let account_id: Uuid = sqlx::query_scalar("SELECT id FROM user_accounts WHERE email = $1")
        .bind(&existing_email)
        .fetch_one(&app.admin)
        .await
        .unwrap();
    sqlx::query("UPDATE organization_memberships SET state = 'removed' WHERE user_account_id = $1")
        .bind(account_id)
        .execute(&app.admin)
        .await
        .unwrap();
    // Existing account with no occupying slot can accept a new invitation.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({
                "email": existing_email,
                "role": "supervisor",
                "client_business_ids": [client_business_id]
            })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let token = take_invitation_email(&app, &existing_email).await;
    // The direct removal above revoked earlier sessions by trigger; authenticate again.
    let (existing_cookie, _) = login(&app, &existing_email, PASSWORD).await;
    assert_eq!(
        app.api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token })),
            Some(&existing_cookie),
        )
        .await
        .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn occupying_membership_and_invalid_role_scope_are_rejected() {
    let (app, _owner_email, owner_cookie, _organization_id) = owner_app().await;

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Scoped Client" })),
            Some(&owner_cookie),
        )
        .await;
    let client_business_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = app
        .api_json(
            Method::POST,
            &format!("/api/v1/client-businesses/{client_business_id}/teams"),
            Some(json!({ "name": "Scoped Team" })),
            Some(&owner_cookie),
        )
        .await;
    let team_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Role scope is strict: no cross-role scope can be smuggled in.
    for payload in [
        json!({
            "email": unique_email("bad-support"),
            "role": "support_agent",
            "team_ids": [team_id],
            "client_business_ids": [client_business_id]
        }),
        json!({
            "email": unique_email("bad-supervisor"),
            "role": "supervisor",
            "client_business_ids": [client_business_id],
            "team_ids": [team_id]
        }),
        json!({
            "email": unique_email("bad-admin"),
            "role": "administrator",
            "team_ids": [team_id]
        }),
    ] {
        assert_eq!(
            response_error_code(
                app.api_json(
                    Method::POST,
                    "/api/v1/invitations",
                    Some(payload),
                    Some(&owner_cookie),
                )
                .await
            )
            .await,
            "validation_error"
        );
    }

    // Invite an unaffiliated existing account, then let that account create its
    // own occupying Membership before accepting. Acceptance must fail as a
    // conflict and leave the invitation pending for future retry after removal.
    let invited_email = unique_email("occupied-slot");
    register_and_verify(&app, &invited_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations",
            Some(json!({ "email": invited_email, "role": "administrator" })),
            Some(&owner_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let invitation_id = response_json(response).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let token = take_invitation_email(&app, &invited_email).await;

    let (invited_cookie, _) = login(&app, &invited_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/organizations",
            Some(json!({ "name": "Occupied MBPO" })),
            Some(&invited_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let response = app
        .api_json(
            Method::POST,
            "/api/v1/invitations/accept",
            Some(json!({ "token": token })),
            Some(&invited_cookie),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(response_error_code(response).await, "organization_exists");
    let status: String =
        sqlx::query_scalar("SELECT status FROM organization_invitations WHERE id = $1::uuid")
            .bind(&invitation_id)
            .fetch_one(&app.admin)
            .await
            .unwrap();
    assert_eq!(status, "pending");

    // While the slot is occupied the same email cannot be invited again.
    assert_eq!(
        response_error_code(
            app.api_json(
                Method::POST,
                "/api/v1/invitations",
                Some(json!({ "email": invited_email, "role": "administrator" })),
                Some(&owner_cookie),
            )
            .await
        )
        .await,
        "invitation_email_occupied"
    );

    // Scope rows cannot be changed in place after creation.
    let immutable_scope = sqlx::query(
        "UPDATE organization_invitation_teams SET team_id = $1 WHERE invitation_id = $2::uuid",
    )
    .bind(Uuid::parse_str(&team_id).unwrap())
    .bind(&invitation_id)
    .execute(&app.pool)
    .await;
    assert!(immutable_scope.is_err());
}

#[tokio::test]
async fn client_business_timezone_defaults_validation_authorization_and_audit_are_transactional() {
    let (app, owner_email, owner_cookie, organization_id) = owner_app().await;
    let owner_id: Uuid = sqlx::query_scalar("SELECT id FROM user_accounts WHERE email = $1")
        .bind(&owner_email)
        .fetch_one(&app.admin)
        .await
        .expect("owner account should exist");

    // The timezone validation fix must keep the security-definer contract and
    // least-privilege grants intact.
    let (security_definer, function_config, app_can_execute): (bool, Option<Vec<String>>, bool) =
        sqlx::query_as(
            "SELECT function_row.prosecdef,
                    function_row.proconfig,
                    has_function_privilege('omicx_app', function_row.oid, 'EXECUTE')
               FROM pg_proc AS function_row
              WHERE function_row.oid =
                    'public.create_client_business(text,text)'::regprocedure",
        )
        .fetch_one(&app.admin)
        .await
        .expect("create_client_business function should exist");
    assert!(security_definer);
    assert!(
        function_config
            .unwrap_or_default()
            .iter()
            .any(|entry| entry == "search_path=pg_catalog, public"),
        "create_client_business must keep a pinned search_path"
    );
    assert!(app_can_execute);
    let public_grants: i64 = sqlx::query_scalar(
        "SELECT count(*)
           FROM pg_proc AS function_row
          CROSS JOIN LATERAL aclexplode(
              COALESCE(function_row.proacl, acldefault('f', function_row.proowner))
          ) AS privilege
          WHERE function_row.oid =
                'public.create_client_business(text,text)'::regprocedure
            AND privilege.grantee = 0",
    )
    .fetch_one(&app.admin)
    .await
    .expect("function ACL should be readable");
    assert_eq!(public_grants, 0, "PUBLIC must not execute the function");

    let business_count_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM client_businesses WHERE organization_id = $1")
            .bind(organization_id)
            .fetch_one(&app.admin)
            .await
            .expect("client business count should be readable");
    let audit_count_before: i64 = sqlx::query_scalar(
        "SELECT count(*)
           FROM audit_events
          WHERE organization_id = $1 AND action = 'client_business_created'",
    )
    .bind(organization_id)
    .fetch_one(&app.admin)
    .await
    .expect("audit count should be readable");
    assert_eq!(business_count_before, 0);
    assert_eq!(audit_count_before, 0);

    // Omitting timezone resolves the documented default and preserves the
    // Organization derived from the authenticated Membership.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Default Timezone Client" })),
            Some(&owner_cookie),
        )
        .await;
    let default_business = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(default_business["name"], "Default Timezone Client");
    assert_eq!(default_business["timezone"], "Africa/Cairo");
    assert_eq!(default_business["lifecycle_state"], "active");
    assert_eq!(
        default_business["organization_id"],
        organization_id.to_string()
    );
    let default_business_id = Uuid::parse_str(
        default_business["id"]
            .as_str()
            .expect("created Client Business should include an id"),
    )
    .expect("created Client Business id should be a UUID");
    let default_audit: (Option<Uuid>, String, String, String) = sqlx::query_as(
        "SELECT actor_user_id, target_type, outcome, action
           FROM audit_events
          WHERE organization_id = $1 AND target_id = $2",
    )
    .bind(organization_id)
    .bind(default_business_id)
    .fetch_one(&app.admin)
    .await
    .expect("successful creation should write one audit event");
    assert_eq!(
        default_audit,
        (
            Some(owner_id),
            "client_business".to_owned(),
            "success".to_owned(),
            "client_business_created".to_owned(),
        )
    );

    // A valid alternate IANA timezone is accepted as supplied.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "London Timezone Client", "timezone": "Europe/London" })),
            Some(&owner_cookie),
        )
        .await;
    let london_business = response_json_with_status(response, StatusCode::CREATED).await;
    assert_eq!(london_business["name"], "London Timezone Client");
    assert_eq!(london_business["timezone"], "Europe/London");
    assert_eq!(
        london_business["organization_id"],
        organization_id.to_string()
    );

    // Invalid timezones return the validation error without creating a row or
    // an audit event.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({
                "name": "Invalid Timezone Client",
                "timezone": "Mars/Olympus_Mons"
            })),
            Some(&owner_cookie),
        )
        .await;
    let invalid_body = response_json_with_status(response, StatusCode::BAD_REQUEST).await;
    assert_eq!(invalid_body["error"]["code"], "validation_error");

    let business_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM client_businesses WHERE organization_id = $1")
            .bind(organization_id)
            .fetch_one(&app.admin)
            .await
            .expect("client business count should be readable");
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*)
           FROM audit_events
          WHERE organization_id = $1 AND action = 'client_business_created'",
    )
    .bind(organization_id)
    .fetch_one(&app.admin)
    .await
    .expect("audit count should be readable");
    assert_eq!(business_count, 2);
    assert_eq!(audit_count, 2);

    // Unauthenticated and authenticated-without-membership callers cannot
    // create Client Businesses.
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Unauthenticated Client" })),
            None,
        )
        .await;
    let unauthenticated_body = response_json_with_status(response, StatusCode::UNAUTHORIZED).await;
    assert_eq!(unauthenticated_body["error"]["code"], "unauthorized");

    let unaffiliated_email = unique_email("workspace-unaffiliated");
    register_and_verify(&app, &unaffiliated_email, PASSWORD).await;
    let (unaffiliated_cookie, _) = login(&app, &unaffiliated_email, PASSWORD).await;
    let response = app
        .api_json(
            Method::POST,
            "/api/v1/client-businesses",
            Some(json!({ "name": "Unaffiliated Client" })),
            Some(&unaffiliated_cookie),
        )
        .await;
    let forbidden_body = response_json_with_status(response, StatusCode::FORBIDDEN).await;
    assert_eq!(
        forbidden_body["error"]["code"],
        "active_membership_required"
    );

    let business_count_after_failures: i64 =
        sqlx::query_scalar("SELECT count(*) FROM client_businesses WHERE organization_id = $1")
            .bind(organization_id)
            .fetch_one(&app.admin)
            .await
            .expect("client business count should be readable");
    let audit_count_after_failures: i64 = sqlx::query_scalar(
        "SELECT count(*)
           FROM audit_events
          WHERE organization_id = $1 AND action = 'client_business_created'",
    )
    .bind(organization_id)
    .fetch_one(&app.admin)
    .await
    .expect("audit count should be readable");
    assert_eq!(business_count_after_failures, 2);
    assert_eq!(audit_count_after_failures, 2);

    // The business row and its audit event share the caller's transaction:
    // rolling back the transaction removes both.
    let mut transaction = app
        .pool
        .begin()
        .await
        .expect("runtime transaction should begin");
    sqlx::query("SELECT set_config('app.user_account_id', $1, true)")
        .bind(owner_id.to_string())
        .execute(&mut *transaction)
        .await
        .expect("transaction-local user context should be set");
    let rolled_back_id: Uuid = sqlx::query_scalar("SELECT id FROM create_client_business($1, $2)")
        .bind("Rolled Back Client")
        .bind("Europe/London")
        .fetch_one(&mut *transaction)
        .await
        .expect("create_client_business should run inside the caller transaction");
    transaction
        .rollback()
        .await
        .expect("transaction should roll back");
    let rolled_back_business_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM client_businesses WHERE organization_id = $1 AND id = $2)",
    )
    .bind(organization_id)
    .bind(rolled_back_id)
    .fetch_one(&app.admin)
    .await
    .expect("rollback lookup should succeed");
    let rolled_back_audit_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM audit_events WHERE organization_id = $1 AND target_id = $2)",
    )
    .bind(organization_id)
    .bind(rolled_back_id)
    .fetch_one(&app.admin)
    .await
    .expect("rollback audit lookup should succeed");
    assert!(!rolled_back_business_exists);
    assert!(!rolled_back_audit_exists);
}
