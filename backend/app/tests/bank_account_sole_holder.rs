// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A salary account entered for an employee with no login, where nobody else holds the Bank edit
//! grant at the person's place: the one who entered it confirms it alone, with a passkey bound to
//! the consent and an acknowledgement, on a governed exception a second holder reviews once one
//! exists. Another person with the grant ends the offer; another account of the same person does
//! not. Every request goes through the served router, as the web sends it.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;
#[path = "support/bank_sole.rs"]
mod sole;
#[path = "support/bank_step_up.rs"]
mod step_up;

use ::http::StatusCode;
use serde_json::{Value, json};
use sole::{admin_world, code, review, world};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_bank_holder_confirms_an_account_they_entered_alone_on_a_recorded_exception(
    pool: PgPool,
) {
    let mut w = world(pool).await;
    let web = w.web(w.hr).await;
    let offer = w.offer(&web).await;
    assert_eq!(offer["self_receipt"], true, "{offer}");
    assert_eq!(offer["notice_count"], 1, "{offer}");
    assert!(offer["review_due_at"].is_string(), "{offer}");

    let (status, refused) = w.confirm_alone(&web, &offer["payload_hash"], false).await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::UNPROCESSABLE_ENTITY, "acknowledge_sole_holder"),
        "{refused}"
    );
    assert_eq!(w.written().await, (0, false));

    let (status, done) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert!(done["account"]["confirmed_at"].is_string(), "{done}");
    assert_eq!(w.written().await, (1, true));
    // rls-arming: ok the owner reads what the confirmation wrote.
    let (exception, on_account, by): (Uuid, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT e.id, a.sole_holder_exception_id, a.confirmed_by FROM governed_exceptions e \
         JOIN employee_bank_accounts a ON a.org_id = e.org_id AND a.employee_id = e.subject_id \
         WHERE e.org_id = $1 AND e.rule_code = 'BANK_ACCOUNT_SOLE_HOLDER' AND e.subject_type = 'EMPLOYEE' \
           AND e.subject_id = $2 AND e.requested_by = $3 AND e.fallback_kind = 'SOLE_HOLDER' \
           AND e.consumed_at IS NOT NULL AND e.review_due_at IS NOT NULL",
    )
    .bind(w.h.org.as_uuid())
    .bind(w.employee)
    .bind(w.hr.as_uuid())
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    assert_eq!((on_account, by), (Some(exception), Some(*w.hr.as_uuid())));
    // With nobody else to read it, the holder's own copy of the notice.
    let notices: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT recipient_user_id, body, link FROM notifications \
          WHERE org_id = $1 AND category = 'employee_bank_account.sole_holder'",
    )
    .bind(w.h.org.as_uuid())
    .fetch_all(&w.h.pool)
    .await
    .unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(
        (notices[0].0, notices[0].1.as_str()),
        (
            *w.hr.as_uuid(),
            "employee_bank_account.sole_holder.self_receipt.v1"
        )
    );
    assert_eq!(notices[0].2["kind"], "employee");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'employee.bank_account_record' \
           AND after_snap->>'operation' = 'sole_holder_confirm'",
    )
    .bind(w.h.org.as_uuid())
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // The consent names the account by its bank and last four digits, never its number.
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governed_exceptions e WHERE e.org_id = $1 AND row_to_json(e)::text ~ '123456|110-123'",
    )
    .bind(w.h.org.as_uuid())
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
    assert_eq!(w.offer(&web).await, Value::Null);

    // A repeat of a confirmation that landed records nothing more.
    let (status, again) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(w.written().await, (1, true));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_person_with_the_bank_grant_ends_the_offer_and_the_confirmation_alone(
    pool: PgPool,
) {
    let mut w = world(pool).await;
    let web = w.web(w.hr).await;
    let offer = w.offer(&web).await;
    assert!(offer["payload_hash"].is_string(), "{offer}");

    let second = w.holder("bank-hr-2", &["view", "edit"], None).await;
    assert_eq!(w.offer(&web).await, Value::Null);
    let (status, refused) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::FORBIDDEN, "bank_account_second_person_required"),
        "{refused}"
    );
    assert_eq!(w.written().await, (0, false));

    // The tenant's ops account is another holder too.
    // rls-arming: ok the owner retires the second holder and names the ops account.
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(second.as_uuid())
        .execute(&w.h.pool)
        .await
        .unwrap();
    assert!(w.offer(&web).await["payload_hash"].is_string());
    let ops = w.h.user("ops").await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(ops.as_uuid())
        .execute(&w.h.pool)
        .await
        .unwrap();
    assert_eq!(w.offer(&web).await, Value::Null);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_account_of_the_same_person_is_not_a_second_holder(pool: PgPool) {
    let mut w = world(pool).await;
    w.holder("bank-hr-alias", &["view", "edit"], Some(w.person))
        .await;
    let web = w.web(w.hr).await;
    let offer = w.offer(&web).await;
    assert_eq!(offer["self_receipt"], true, "{offer}");
    let (status, done) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(w.written().await, (1, true));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_consent_that_changed_since_it_was_offered_is_refused_as_stale(pool: PgPool) {
    let mut w = world(pool).await;
    let web = w.web(w.hr).await;
    let offer = w.offer(&web).await;

    // Someone else can now read the account, so the notice goes to them instead.
    let reader = w.holder("bank-reader", &["view"], None).await;
    let (status, refused) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::CONFLICT, "lifecycle.refuse.stale_version"),
        "{refused}"
    );
    assert_eq!(w.written().await, (0, false));

    let fresh = w.offer(&web).await;
    assert_eq!(
        (&fresh["self_receipt"], &fresh["notice_count"]),
        (&json!(false), &json!(1)),
        "{fresh}"
    );
    let (status, done) = w.confirm_alone(&web, &fresh["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let told: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT recipient_user_id, body FROM notifications \
          WHERE org_id = $1 AND category = 'employee_bank_account.sole_holder'",
    )
    .bind(w.h.org.as_uuid())
    .fetch_all(&w.h.pool)
    .await
    .unwrap();
    assert_eq!(
        told,
        vec![(
            *reader.as_uuid(),
            "employee_bank_account.sole_holder.recorded.v1".to_owned()
        )]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_holder_who_appears_later_reviews_the_confirmation_the_confirmer_never_can(
    pool: PgPool,
) {
    let mut w = world(pool).await;
    let web = w.web(w.hr).await;
    let offer = w.offer(&web).await;
    let (status, done) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let exception: Uuid = sqlx::query_scalar(
        "SELECT sole_holder_exception_id FROM employee_bank_accounts WHERE employee_id = $1",
    )
    .bind(w.employee)
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    let confirmer = w.inbox(w.hr).await;
    assert_eq!(w.reviews(&confirmer).await, Vec::<Value>::new());

    let second = w.holder("bank-hr-2", &["view", "edit"], None).await;
    // A repeat answers only the holder who confirmed alone.
    let (status, refused) = w
        .confirm_alone(&w.web(second).await, &offer["payload_hash"], true)
        .await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::CONFLICT, "bank_account_changed"),
        "{refused}"
    );
    let reviewer = w.inbox(second).await;
    assert_eq!(
        w.reviews(&reviewer).await,
        vec![json!([
            {"kind": "employee", "id": w.employee.to_string()},
            {"kind": "bank_account_confirm", "id": exception.to_string()},
        ])]
    );
    assert_eq!(w.reviews(&confirmer).await, Vec::<Value>::new());

    let (status, refused) = review(&confirmer, exception).await;
    assert_eq!(
        (status, code(&refused)),
        (
            StatusCode::FORBIDDEN,
            "approvals.refuse.bank_sole_holder_review_own"
        ),
        "{refused}"
    );
    let outsider = w.inbox(w.h.user("outsider").await).await;
    assert_eq!(review(&outsider, exception).await.0, StatusCode::NOT_FOUND);

    let (status, reviewed) = review(&reviewer, exception).await;
    assert_eq!(
        (status, reviewed["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{reviewed}"
    );
    assert_eq!(review(&reviewer, exception).await.0, StatusCode::OK);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review' \
           AND target_type = 'governed_exception' AND target_id = $2",
    )
    .bind(w.h.org.as_uuid())
    .bind(exception.to_string())
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    assert_eq!(recorded, 1);
    assert_eq!(w.reviews(&reviewer).await, Vec::<Value>::new());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_tenants_bootstrap_administrator_confirms_the_account_they_entered_alone(pool: PgPool) {
    let mut w = admin_world(pool).await;
    let web = w.web_as(w.hr, &["SUPER_ADMIN"]).await;
    let offer = w.offer(&web).await;
    assert_eq!(offer["self_receipt"], true, "{offer}");
    let (status, done) = w.confirm_alone(&web, &offer["payload_hash"], true).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(w.written().await, (1, true));
}
