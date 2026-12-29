// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration coverage for payroll run approval convergence: opt-in step-up
//! setting (`approval.step_up.payroll_run`), bulk setting (`approval.bulk.payroll_run`),
//! delegation SoD (`approval_delegation_sod_violation`), and disbursement-scheduled visibility.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn decide_body(doc: &Value, decision: &str) -> Value {
    json!({
        "decision": decision,
        "seen_fingerprint": doc["fingerprint"],
        "opinion": "",
    })
}

async fn set_override(pool: &PgPool, org: Uuid, actor: Uuid, key: &str, val: bool, dir: &str) {
    let mut tx = pool.begin().await.unwrap();
    let sql = if dir == "loosen" {
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, reason_code, direction) \
         VALUES ($1, $2, to_jsonb($3::bool), now() - interval '1 day', $4, 'policy_update', $5)"
    } else {
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, $2, to_jsonb($3::bool), now(), $4, 'policy_update', $5, true)"
    };
    sqlx::query(sql)
        .bind(org)
        .bind(key)
        .bind(val)
        .bind(actor)
        .bind(dir)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_inbox_honors_step_up_and_bulk_settings_and_shows_disbursement_scheduled(
    pool: PgPool,
) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let org_id = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, org_id, maker, None).await;
    pay_view::grant_manage(&pool, org_id, checker, None).await;

    let run_default =
        fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Default StepUp").await;
    let run_step_up =
        fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "OptIn StepUp").await;
    let scheduled_id = fixtures::payroll_run(
        &pool,
        org,
        *maker.as_uuid(),
        "DISBURSEMENT_SCHEDULED",
        "Scheduled Payroll",
    )
    .await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key, decision, decided_by, decided_at) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage', 'APPROVED', $3, now())",
    )
    .bind(org)
    .bind(scheduled_id)
    .bind(checker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let ctx = fixtures::released(
        &pool,
        org,
        checker,
        &["EXECUTIVE"],
        None,
        "approvals,approvals-return-bulk-print",
    )
    .await;

    // 1. Default approval.step_up.payroll_run is false -> approve succeeds without step-up.
    let default_uri = format!("/api/v1/approvals/payroll_run:{run_default}");
    let (st, default_doc) = ctx.call("GET", &default_uri, None).await;
    assert_eq!(st, StatusCode::OK, "{default_doc}");
    assert_eq!(default_doc["step_up_required"], json!(false));
    assert_eq!(default_doc["my_actions"]["step_up_required"], json!(false));
    assert_eq!(default_doc["route"][0]["role_key"], "payroll_run_manage");

    let (ok_st, ok_body) = ctx
        .call(
            "POST",
            &format!("{default_uri}/decision"),
            Some(decide_body(&default_doc, "APPROVE")),
        )
        .await;
    assert_eq!(ok_st, StatusCode::OK, "{ok_body}");
    assert_eq!(ok_body["decision"], "APPROVED");

    // 2. Enabling approval.step_up.payroll_run = true enforces 428 after 409/404 admission.
    set_override(
        &pool,
        org,
        *maker.as_uuid(),
        "approval.step_up.payroll_run",
        true,
        "tighten",
    )
    .await;
    let uri = format!("/api/v1/approvals/payroll_run:{run_step_up}");
    let (st, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(st, StatusCode::OK, "{doc}");
    assert_eq!(doc["step_up_required"], json!(true));
    assert_eq!(doc["my_actions"]["step_up_required"], json!(true));

    // Stale fingerprint fails with 409 before 428 step-up prompt.
    let (stale_st, stale_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(json!({
                "decision": "APPROVE",
                "seen_fingerprint": "stale-fp",
                "opinion": ""
            })),
        )
        .await;
    assert_eq!(stale_st, StatusCode::CONFLICT, "{stale_body}");
    assert_eq!(stale_body["error"]["code"], "approval_document_changed");

    // Unauthorized caller fails with 404 before 428 step-up prompt.
    let outsider = http::add_user(&pool, org, &["MEMBER"]).await;
    let outsider_ctx = fixtures::ctx(&pool, org, outsider, &["MEMBER"], None).await;
    let (hidden_st, _) = outsider_ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(hidden_st, StatusCode::NOT_FOUND);

    // Authorized approver without step_up receives 428 passkey_step_up_required.
    let (step_up_st, step_up_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(
        step_up_st,
        StatusCode::PRECONDITION_REQUIRED,
        "{step_up_body}"
    );
    assert_eq!(step_up_body["error"]["code"], "passkey_step_up_required");

    // 3. Bulk approve is disabled by default (`bulk_decision_disabled`), then blocked by step-up
    //    even after enabling `approval.bulk.payroll_run`.
    let bulk_payload = json!({
        "items": [{
            "id": format!("payroll_run:{run_step_up}"),
            "revision": doc["revision"],
            "decision": "APPROVE"
        }]
    });
    let (b1_st, b1_body) = ctx
        .call(
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(bulk_payload.clone()),
        )
        .await;
    assert_eq!(b1_st, StatusCode::OK, "{b1_body}");
    assert_eq!(b1_body["results"][0]["status"], "REFUSED");
    assert_eq!(
        b1_body["results"][0]["error_code"],
        "bulk_decision_disabled"
    );

    set_override(
        &pool,
        org,
        *maker.as_uuid(),
        "approval.bulk.payroll_run",
        true,
        "loosen",
    )
    .await;
    let (b2_st, b2_body) = ctx
        .call(
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(bulk_payload),
        )
        .await;
    assert_eq!(b2_st, StatusCode::OK, "{b2_body}");
    assert_eq!(b2_body["results"][0]["status"], "REFUSED");
    assert_eq!(b2_body["results"][0]["error_code"], "step_up_required");

    // 4. DISBURSEMENT_SCHEDULED run appears in the completed box with APPROVED status.
    let (comp_st, comp_body) = ctx
        .call(
            "GET",
            "/api/v1/approvals?box=completed&source=payroll",
            None,
        )
        .await;
    assert_eq!(comp_st, StatusCode::OK, "{comp_body}");
    let found = comp_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == format!("payroll_run:{scheduled_id}"))
        .expect("DISBURSEMENT_SCHEDULED run must appear in completed box");
    assert_eq!(found["status"]["key"], "APPROVED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_delegation_sod_refuses_delegate_acting_for_submitter(pool: PgPool) {
    let (org, maker, _checker) = fixtures::setup(&pool).await;
    let org_id = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, org_id, maker, None).await;

    let delegate = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, delegate).await;

    sqlx::query(
        "INSERT INTO approval_delegations \
         (org_id, delegator_user_id, delegate_user_id, doc_classes, valid_from, valid_to, reason, created_by) \
         VALUES ($1, $2, $3, ARRAY['payroll_run'], CURRENT_DATE, CURRENT_DATE + 7, 'vacation', $2)",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .bind(delegate.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let run_id =
        fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Delegated SoD").await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage')",
    )
    .bind(org)
    .bind(run_id)
    .execute(&pool)
    .await
    .unwrap();

    let del_ctx = fixtures::ctx(&pool, org, delegate, &["MEMBER"], None).await;
    let uri = format!("/api/v1/approvals/payroll_run:{run_id}");
    let (st, doc) = del_ctx.call("GET", &uri, None).await;
    assert_eq!(st, StatusCode::OK, "{doc}");

    let (dec_st, dec_body) = del_ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(dec_st, StatusCode::CONFLICT, "{dec_body}");
    assert_eq!(
        dec_body["error"]["code"],
        "approval_delegation_sod_violation"
    );
}

/// The list an approver ticked before the run went back to be calculated and was submitted again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_approval_from_before_a_resubmission_is_refused(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    for user in [maker, checker] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let maker = *maker.as_uuid();
    let bulk = "approval.bulk.payroll_run";
    set_override(&pool, org, maker, bulk, true, "loosen").await;
    let released = "approvals,approvals-return-bulk-print";
    let ctx = fixtures::released(&pool, org, checker, &["EXECUTIVE"], None, released).await;
    let listed = async |box_name: &str| {
        let list = format!("/api/v1/approvals?box={box_name}&source=payroll");
        ctx.call("GET", &list, None).await.1["items"][0].clone()
    };
    let decide = async |row: &Value| {
        let uri = "/api/v1/approvals/bulk-decision";
        let items = json!({ "items": [{ "id": row["id"], "revision": row["revision"], "decision": "APPROVE" }] });
        ctx.call("POST", uri, Some(items)).await.1["results"][0].clone()
    };

    let run = fixtures::payroll_run(&pool, org, maker, "SUBMITTED", "Resubmitted").await;
    fixtures::payroll_step(&pool, org, run, None).await;
    let before = listed("pending").await;
    assert_eq!(before["submission"], 1, "{before}");
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 2, 1, 'APPROVE', 'payroll_run_manage')",
    )
    .bind(org)
    .bind(run)
    .execute(&pool)
    .await
    .unwrap();
    let refused = decide(&before).await;
    assert_eq!(refused["error_code"], "approval_document_changed");
    let decided = decide(&listed("pending").await).await;
    assert_eq!(decided["status"], "DECIDED", "{decided}");
    // A decided step changes the revision, not the number of submissions its readers are told.
    let after = listed("completed").await;
    assert_eq!(after["submission"], 2, "{after}");
}
