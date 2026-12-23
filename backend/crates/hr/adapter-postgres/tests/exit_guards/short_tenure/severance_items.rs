// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether severance is owed is settled by the settlement as filed: figures computed while a person was not
//! eligible close none of its items, so a person who becomes eligible before the filing has them open.
use super::ordinary_day::{draft, hired_on};
use super::*;
use console_hr_adapter_postgres::exits::payment_plan::{ExitPaymentPlanRequest, PaymentKind};

/// The severance calculation, payment and withholding receipt items, by key.
async fn severance_items(pool: &PgPool, id: Uuid) -> Vec<(String, String)> {
    sqlx::query_as("SELECT item_key, status FROM lifecycle_case_items WHERE case_id = $1 AND item_key IN ('X5','X7','X15') ORDER BY item_key")
        .bind(id).fetch_all(pool).await.unwrap()
}

fn all(status: &str) -> Vec<(String, String)> {
    ["X15", "X5", "X7"]
        .map(|key| (key.to_owned(), status.to_owned()))
        .into()
}

/// A not-eligible person, their exit applied, with a not-eligible draft saved and the trail read (each of
/// which decides the items from the figures then current).
async fn not_eligible_drafted(pool: &PgPool) -> (World, Uuid) {
    let (w, c) = prepared(pool, "2026-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let saved = save(&w, id, json!({"submit":false})).await.unwrap();
    assert_eq!(saved.settlement_package.unwrap().severance_pay_won, Some(0));
    w.hr.lifecycle_case(w.hr(w.hr_one), id).await.unwrap();
    (w, id)
}

async fn save(
    w: &World,
    id: Uuid,
    body: Value,
) -> Result<console_hr_adapter_postgres::exits::types::EmployeeExitCaseResponse, HrError> {
    w.hr.draft_exit_approval(w.hr(w.hr_one), id, serde_json::from_value(body).unwrap())
        .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_who_became_eligible_before_the_filing_has_the_severance_items_open(pool: PgPool) {
    let (w, id) = not_eligible_drafted(&pool).await;
    hired_on(&pool, &w, "2024-10-13").await;
    save(&w, id, json!({"submit":false})).await.unwrap();
    assert!(draft(&w, id).await.unwrap()["severance_pay_won"].as_i64() > Some(0));
    assert_eq!(
        save(&w, id, json!({"submit":true})).await.unwrap().status,
        "SUBMITTED"
    );
    assert_eq!(severance_items(&pool, id).await, all("OPEN"));
    w.hr.plan_exit_payment_date(
        w.hr(w.hr_one),
        id,
        ExitPaymentPlanRequest {
            kind: PaymentKind::SeverancePay,
            planned_pay_date: "2026-10-20".into(),
            expected_pay_date: None,
        },
        |_, _, _| Box::pin(async { Ok(None) }),
    )
    .await
    .unwrap();
}

/// Severance is paid on the package as computed: no labor attorney or tax accountant certifies it first, and
/// the statement still has to carry the package's current figure.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_uncertified_severance_figure_verifies_for_payment(pool: PgPool) {
    use console_hr_adapter_postgres::exits::{
        payment_run::verify_statement, store::load_exit_case_context,
    };
    let (w, id) = not_eligible_drafted(&pool).await;
    hired_on(&pool, &w, "2024-10-13").await;
    // The wage figures are recorded first, so the figures are computed from inputs on record.
    draft(&w, id).await.unwrap();
    let package = save(&w, id, json!({"submit":true}))
        .await
        .unwrap()
        .settlement_package
        .unwrap();
    assert_eq!(package.certification_status, "UNCERTIFIED_DRAFT");
    let gross = package.severance_pay_won.unwrap();
    w.hr.plan_exit_payment_date(
        w.hr(w.hr_one),
        id,
        ExitPaymentPlanRequest {
            kind: PaymentKind::SeverancePay,
            planned_pay_date: "2026-10-20".into(),
            expected_pay_date: None,
        },
        |_, _, _| Box::pin(async { Ok(None) }),
    )
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let context = load_exit_case_context(&mut tx, w.org, id, true)
        .await
        .unwrap();
    let org = console_kernel_core::OrgId::from_uuid(w.org);
    let on = time::macros::date!(2026 - 10 - 20);
    let digest = verify_statement(&mut tx, org, &context, PaymentKind::SeverancePay, on, gross)
        .await
        .unwrap();
    assert!(digest.is_some_and(|d| d.len() == 64));
    let stale = verify_statement(
        &mut tx,
        org,
        &context,
        PaymentKind::SeverancePay,
        on,
        gross + 1,
    )
    .await
    .unwrap_err();
    assert_eq!(stale.status, http::StatusCode::CONFLICT);
    // Figures computed from inputs that have changed since are not paid.
    sqlx::query("UPDATE employee_exit_settlement_packages SET statutory_basis = statutory_basis || '{\"inputs_fingerprint\":\"stale\"}' WHERE exit_case_id=$1")
        .bind(id)
        .execute(tx.as_mut())
        .await
        .unwrap();
    let changed = verify_statement(&mut tx, org, &context, PaymentKind::SeverancePay, on, gross)
        .await
        .unwrap_err();
    assert_eq!(changed.code, "settlement_inputs_changed");
    tx.rollback().await.unwrap();
}

/// A severance run bound to the figures stops them being computed again until that run is rejected, so the
/// figures paid and the figures on record never part.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn figures_a_severance_run_pays_are_computed_again_only_after_it_is_rejected(pool: PgPool) {
    let (w, id) = not_eligible_drafted(&pool).await;
    hired_on(&pool, &w, "2024-10-13").await;
    save(&w, id, json!({"submit":false})).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    // rls-arming: ok owner plants a submitted severance run without its pay group and evidence.
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,id,kind,pay_group_id,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label,status,created_by,submitted_by,submitted_at)
        VALUES ($1,gen_random_uuid(),'EXIT_SETTLEMENT',gen_random_uuid(),'2026-10-01','2026-10-20','2026-10-13','2026-10-13','2026-10-13','2026-10-13','synthetic','SUBMITTED',$2,$2,now()) RETURNING id")
        .bind(w.org).bind(w.hr_one).fetch_one(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO payroll_exit_payment_statements (org_id,case_id,component,run_id,statement_evidence_id,destination_evidence_id,package_digest,statement,verified_by)
        VALUES ($1,$2,'SEVERANCE_PAY',$3,gen_random_uuid(),gen_random_uuid(),$4,'{}',$5)")
        .bind(w.org).bind(id).bind(run).bind("a".repeat(64)).bind(w.hr_one).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    let again = json!({"submit":false,"settlement_input":super::wage_input()});
    let refused = save(&w, id, again.clone()).await.unwrap_err();
    assert_eq!(refused.status, http::StatusCode::CONFLICT);
    assert!(
        refused.message.contains("severance run"),
        "{}",
        refused.message
    );
    // rls-arming: ok owner rejects the planted run as its approver would.
    sqlx::query("UPDATE payroll_draft_runs SET status='REJECTED' WHERE id=$1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    save(&w, id, again).await.unwrap();
}

/// Severance items not yet decided are neither waived nor completed: whether severance is owed is settled by
/// the filed settlement, and an item closed now would stay closed if severance turned out to be owed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn undecided_severance_items_are_neither_waived_nor_completed(pool: PgPool) {
    let (w, id) = not_eligible_drafted(&pool).await;
    lifecycle_grant::grant_domain(&pool, w.org, w.hr_one, "pay", &["edit"]).await;
    let case = w.hr.lifecycle_case(w.hr(w.hr_one), id).await.unwrap();
    let item = case
        .items
        .iter()
        .find(|item| item.item_key == "X7")
        .unwrap();
    for waive in [true, false] {
        let body = json!({"expected_version":item.version,"observed_ref":null,"exception_id":null,"waive":waive,"reason":null});
        let error =
            w.hr.complete_lifecycle_item(
                w.hr(w.hr_one),
                id,
                item.id,
                serde_json::from_value(body).unwrap(),
            )
            .await
            .unwrap_err();
        assert_eq!(
            error.code, "lifecycle.refuse.severance_undecided",
            "waive {waive}"
        );
        assert_eq!(error.status, http::StatusCode::CONFLICT, "waive {waive}");
    }
    assert_eq!(severance_items(&pool, id).await, all("BLOCKED"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_filed_without_severance_closes_the_severance_items_once_filed(pool: PgPool) {
    let (w, id) = not_eligible_drafted(&pool).await;
    // Not decided by a draft: the figures may still change before they are filed.
    assert_eq!(severance_items(&pool, id).await, all("BLOCKED"));
    assert_eq!(
        save(&w, id, json!({"submit":true})).await.unwrap().status,
        "SUBMITTED"
    );
    assert_eq!(severance_items(&pool, id).await, all("NOT_APPLICABLE"));
}

/// A save that drafts nothing (the figures need the wage figures again) is recorded as a recompute, with
/// where the case went from and to and the package's status, as they stand once the work is done.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_save_that_drafts_nothing_is_recorded_as_a_recompute(pool: PgPool) {
    let (w, id) = not_eligible_drafted(&pool).await;
    hired_on(&pool, &w, "2024-10-13").await;
    for _ in 0..2 {
        save(&w, id, json!({"submit":false})).await.unwrap();
    }
    // Each wakes the case page and its trail, whose items they decide, as HQ confirmation does.
    let wakes: Vec<(String, String)> = sqlx::query_as("SELECT action, resource_type FROM realtime_topic_map WHERE target_type = 'employee_exit_case' AND action IN ('employee.exit.approval_draft','employee.exit.settlement_recomputed') ORDER BY 1, 2")
        .fetch_all(&pool).await.unwrap();
    let wake = |action: &str, resource: &str| (action.to_owned(), resource.to_owned());
    assert_eq!(
        wakes,
        [
            wake("employee.exit.approval_draft", "exit_case"),
            wake("employee.exit.approval_draft", "lifecycle_case"),
            wake("employee.exit.approval_draft", "lifecycle_case_item"),
            wake("employee.exit.settlement_recomputed", "exit_case"),
            wake("employee.exit.settlement_recomputed", "lifecycle_case"),
            wake("employee.exit.settlement_recomputed", "lifecycle_case_item"),
        ]
    );
    let trail: Vec<(String, Value)> = sqlx::query_as(
        "SELECT action, after_snap FROM audit_events WHERE org_id = $1 AND target_id = $2 \
         AND action IN ('employee.exit.approval_draft','employee.exit.settlement_recomputed') ORDER BY occurred_at",
    )
    .bind(w.org)
    .bind(id.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    let trail: Vec<_> = trail
        .iter()
        .map(|(action, after)| {
            let field = |name: &str| after[name].as_str().unwrap_or_default().to_owned();
            (
                action.as_str(),
                field("from_status"),
                field("to_status"),
                field("package_status"),
            )
        })
        .collect();
    let row = |action, from: &str, to: &str, package: &str| {
        (action, from.to_owned(), to.to_owned(), package.to_owned())
    };
    assert_eq!(
        trail,
        [
            row(
                "employee.exit.approval_draft",
                "SETTLEMENT_READY",
                "APPROVAL_DRAFTED",
                "APPROVAL_DRAFTED"
            ),
            row(
                "employee.exit.settlement_recomputed",
                "APPROVAL_DRAFTED",
                "HQ_CONFIRMED",
                "NEEDS_SOURCE"
            ),
            row(
                "employee.exit.settlement_recomputed",
                "HQ_CONFIRMED",
                "HQ_CONFIRMED",
                "NEEDS_SOURCE"
            ),
        ]
    );
}
