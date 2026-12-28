// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A lost phone (`POST /api/v1/auth/lost-phone`, then the administrator's reset): a report names nobody to
//! a stranger and alone changes nothing, whoever hands out logins finds it in their inbox, the reset follows the
//! rule of a first code, and the person reads afterwards who did it and when.

mod period_unlock_support;

use axum::body::{Body, to_bytes};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{AccessTokenInput, JwtIssuer};
use console_platform_provisioning::{MOST_OPEN, report_lost_phone};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use http::{Request, StatusCode, header};
use period_unlock_support::{admin, read, router, send};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
use tower::ServiceExt;
use uuid::Uuid;

const REPORT: &str = "/api/v1/auth/lost-phone";
const RESET: &str = "/api/v1/auth/admin/credential-reset";
const INBOX: &str = "/api/v1/me/action-inbox?limit=100";

struct Person {
    id: Uuid,
    sign_in_id: String,
}

/// A plain employee login: no role, no grant, one passkey.
async fn person(owner: &PgPool, name: &str, birth_date: Option<&str>) -> Person {
    let org = *OrgId::one().as_uuid();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, \
                source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co', $2, $3::text::date, 'ACTIVE', 'test', 'test', 1, $2) RETURNING id",
    )
    .bind(org)
    .bind(name)
    .bind(birth_date)
    .fetch_one(owner)
    .await
    .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id, employee_id) VALUES ($1, '{}', $2, $3) RETURNING id",
    )
    .bind(name)
    .bind(org)
    .bind(employee)
    .fetch_one(owner)
    .await
    .unwrap();
    SoftKey::enroll(owner, OrgId::one(), UserId::from_uuid(id)).await;
    let sign_in_id = sqlx::query_scalar(
        "SELECT s.login || '@' || o.slug FROM user_sign_in_ids s JOIN organizations o ON o.id = s.org_id \
          WHERE s.user_id = $1 AND s.retired_at IS NULL",
    )
    .bind(id)
    .fetch_one(owner)
    .await
    .unwrap();
    Person { id, sign_in_id }
}

/// A signed-in session of a plain login, on whatever generation its sessions are now.
async fn session(owner: &PgPool, issuer: &JwtIssuer, id: Uuid) -> String {
    let generation: Option<i64> = sqlx::query_scalar(
        "SELECT session_generation FROM subject_authz_versions WHERE user_id = $1",
    )
    .bind(id)
    .fetch_optional(owner)
    .await
    .unwrap();
    let version: Option<i64> =
        sqlx::query_scalar("SELECT version FROM subject_authz_versions WHERE user_id = $1")
            .bind(id)
            .fetch_optional(owner)
            .await
            .unwrap();
    let input = AccessTokenInput {
        subject: UserId::from_uuid(id),
        org_id: OrgId::one(),
        roles: vec![],
        branches: vec![],
        platform: false,
        support: None,
        read_only: false,
        display_name: None,
        feature_grants: vec![],
        authz_subject_version: version.unwrap_or(0).unsigned_abs(),
        authz_policy_version: 0,
        session_generation: generation.unwrap_or(0).unsigned_abs(),
        issued_at: OffsetDateTime::now_utc(),
    };
    console_platform_test_support::issue_session_token(owner, issuer, input, None, vec![]).await
}

/// What a stranger's browser gets back: status, headers of the answer that could differ, body.
async fn report(service: &axum::Router, identifier: &str) -> (StatusCode, Option<String>, Value) {
    let response = service
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(REPORT)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "identifier": identifier }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let length = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        length,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn count(owner: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(owner)
        .await
        .unwrap()
}
const REPORTS: &str = "SELECT count(*) FROM audit_events \
     WHERE action = 'auth.lost_phone.report' AND actor IS NULL AND target_id = $1::text";
const PASSKEYS: &str = "SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = $1";
const LIVE_SESSIONS: &str =
    "SELECT count(*) FROM auth_refresh_token_families WHERE user_id = $1 AND revoked_at IS NULL";

async fn waiting(service: &axum::Router, token: &str) -> Vec<Value> {
    let (status, inbox) = read(service, INBOX, token).await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "lost_phone")
        .cloned()
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_report_reveals_nothing_changes_nothing_and_reaches_whoever_hands_out_logins(
    owner: PgPool,
) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let cook = person(&owner, "Cook One", Some("1990-03-07")).await;
    let cook_token = session(&owner, &issuer, cook.id).await;
    let domain = cook.sign_in_id.split_once('@').unwrap().1;
    let sessions = count(&owner, LIVE_SESSIONS, cook.id).await;

    let real = report(&service, &cook.sign_in_id.to_uppercase()).await;
    assert_eq!(real.0, StatusCode::NO_CONTENT, "{}", real.2);
    for stranger in [format!("nobody.here@{domain}"), "nobody@nowhere".to_owned()] {
        assert_eq!(report(&service, &stranger).await, real, "{stranger}");
    }
    let (status, _, refused) = report(&service, "not a name").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "sign_in_id_invalid");

    // Nothing about the login changed, and a second report adds no second task.
    assert_eq!(count(&owner, PASSKEYS, cook.id).await, 1);
    assert_eq!(count(&owner, LIVE_SESSIONS, cook.id).await, sessions);
    assert_eq!(report(&service, &cook.sign_in_id).await, real);
    assert_eq!(count(&owner, REPORTS, cook.id).await, 1);

    let items = waiting(&service, &boss.token).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["title"], "Cook One");
    assert_eq!(items[0]["links"][0]["kind"], "employee");
    assert_eq!(
        waiting(&service, &cook_token).await,
        Vec::<Value>::new(),
        "a colleague without the right to hand out logins learns nothing"
    );
}

/// Further names than the list keeps are answered alike, so the list itself says that these may not be all.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_full_list_says_that_there_may_be_more(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    for n in 0..=MOST_OPEN {
        let cook = person(&owner, &format!("Cook {n}"), None).await;
        report_lost_phone(&owner, &cook.sign_in_id, OffsetDateTime::now_utc())
            .await
            .unwrap();
        if n + 2 == MOST_OPEN {
            assert_eq!(waiting(&service, &boss.token).await.len(), MOST_OPEN - 1);
        }
    }
    let items = waiting(&service, &boss.token).await;
    assert_eq!(items.len(), MOST_OPEN + 1);
    let more = items.iter().find(|i| i["links"] == json!([])).unwrap();
    assert_eq!(more["context"]["review_count"], MOST_OPEN);

    // regression: a page that ended on that line could not be followed by the next.
    let (mut listed, mut next) = (0, String::new());
    loop {
        let (status, page) = read(
            &service,
            &format!("/api/v1/me/action-inbox?limit=1{next}"),
            &boss.token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        listed += page["items"].as_array().unwrap().len();
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        next = format!("&cursor={cursor}");
    }
    assert!(listed > MOST_OPEN, "{listed}");
}

/// Somebody who has left may still open their own papers with the lost phone: HR learns of it once and ends that.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_report_of_somebody_who_has_left_waits_until_the_papers_are_closed(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let mut key = SoftKey::enroll(&owner, OrgId::one(), UserId::from_uuid(boss.id)).await;
    let cook = person(&owner, "Cook One", None).await;
    sqlx::query("UPDATE users SET is_active = false, former_until = now() + interval '30 days' WHERE id = $1")
        .bind(cook.id)
        .execute(&owner)
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            report(&service, &cook.sign_in_id).await.0,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(count(&owner, REPORTS, cook.id).await, 1);
    let items = waiting(&service, &boss.token).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["links"][0]["kind"], "employee");

    let (status, ended) = send(
        &service,
        &format!("/api/v1/users/{}/deactivate", cook.id),
        &boss.token,
        None,
        json!({ "step_up": key.step_up(&owner).await }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ended}");
    assert_eq!(waiting(&service, &boss.token).await, Vec::<Value>::new());
}

/// Only another holder can reset a holder of the ops account, so only a holder is told.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_report_of_an_ops_holder_reaches_the_other_holder_alone(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let holder = person(&owner, "First Holder", None).await;
    let names = async |id: Uuid| {
        sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
            .bind(id)
            .execute(&owner)
            .await
            .unwrap();
    };
    names(holder.id).await;
    report(&service, &holder.sign_in_id).await;
    assert_eq!(count(&owner, REPORTS, holder.id).await, 1);
    assert_eq!(waiting(&service, &boss.token).await, Vec::<Value>::new());

    names(boss.id).await;
    assert_eq!(waiting(&service, &boss.token).await.len(), 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reset_follows_the_first_codes_rule_and_the_person_reads_who_did_it(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let mut key = SoftKey::enroll(&owner, OrgId::one(), UserId::from_uuid(boss.id)).await;
    let cook = person(&owner, "Cook One", Some("1990-03-07")).await;
    let unborn = person(&owner, "Cook Two", None).await;
    report(&service, &cook.sign_in_id).await;

    for (who, asks, hours) in [(&cook, true, 168), (&unborn, false, 24)] {
        let body = json!({ "user_id": who.id, "step_up": key.step_up(&owner).await });
        let (status, reset) = send(&service, RESET, &boss.token, None, body).await;
        assert_eq!(status, StatusCode::OK, "{reset}");
        assert_eq!(reset["asks_birth_date"], asks);
        let left = OffsetDateTime::parse(reset["expires_at"].as_str().unwrap(), &Rfc3339).unwrap()
            - OffsetDateTime::now_utc();
        assert_eq!((left + Duration::minutes(1)).whole_hours(), hours);
        assert_eq!(count(&owner, PASSKEYS, who.id).await, 0);
        assert_eq!(count(&owner, LIVE_SESSIONS, who.id).await, 0);
    }
    assert!(
        waiting(&service, &boss.token).await.is_empty(),
        "the reset settles the report"
    );

    // Signed in again, on the new phone.
    let token = session(&owner, &issuer, cook.id).await;
    let (status, log) = read(&service, "/api/v1/me/access-log", &token).await;
    assert_eq!(status, StatusCode::OK, "{log}");
    let seen: Vec<_> = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap(),
                e["actor_name"].as_str().unwrap(),
            )
        })
        // The log also names whoever read the person's record.
        .filter(|(action, _)| action.starts_with("auth."))
        .collect();
    assert_eq!(
        seen,
        [
            ("auth.otp.issue", "Office Lead"),
            ("auth.lost_phone.report", "")
        ],
        "{log}"
    );
}
