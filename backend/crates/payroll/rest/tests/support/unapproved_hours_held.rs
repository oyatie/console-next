// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours approved only after the run's attendance cutoff. That run cannot pay them any more, so it
//! still asks, and what it puts off comes to the next run.
use super::*;

/// A rule for overtime is in force, and the attendance of `run` was taken as it stood yesterday night.
async fn cut_off(shop: &Shop, run: Uuid) {
    let seed = format!(
        "INSERT INTO overtime_rule_attestations (org_id, confirmed_on, rule_reference, worker_notice_method, recorded_by, created_at) \
         VALUES ('{}', '2026-05-01', 'Rules A', 'Written', '{}', '2026-05-01T00:00:00Z'); \
         UPDATE payroll_draft_runs SET attendance_cutoff_date = (now() AT TIME ZONE 'Asia/Seoul')::date - 1 WHERE id = '{run}';",
        shop.w.org, shop.w.admin
    );
    attendance::seed(&shop.pool, seed).await;
}

/// The question about `who`: its id, its status and its detail.
async fn question(shop: &Shop, run: Uuid, who: Uuid) -> (String, String, Value) {
    let asked = shop.asked(run).await.into_iter().filter(|q| q.1 == who);
    let mut asked: Vec<_> = asked.map(|q| (q.0, q.2, q.3)).collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    asked.remove(0)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_approved_after_the_cutoff_are_put_off_to_the_next_run_and_paid_there(pool: PgPool) {
    let (shop, holiday, run) = worked_holiday(pool).await;
    let who = shop.w.people[0];
    let before = question(&shop, run, who).await;
    assert_eq!(before.2["overtime_open_minutes"], OPEN_MINUTES);
    cut_off(&shop, run).await;
    let month = holiday.replace_day(1).unwrap();
    shop.reopened(month, approve(&shop, who, holiday)).await;
    shop.calculate(run, 1).await;

    let held = question(&shop, run, who).await;
    let hold = held.2["attendance_holds"][0].clone();
    assert_eq!((&held.0, held.1.as_str()), (&before.0, "OPEN"));
    assert_eq!(hold["work_date"], holiday.to_string(), "{held:?}");
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["code"], "exceptions_open", "{refused}");
    shop.done(run, "calculate", None).await;
    assert_eq!(question(&shop, run, who).await, held);

    // The approval of the second person's morning came after the cutoff too.
    let asked = shop.asked(run).await.into_iter();
    let ids: Vec<String> = asked.map(|q| q.0).collect();
    let later = json!({"action": "HOLD", "reason": "Approved too late for this run", "exception_ids": ids, "expected_version": shop.version(run).await});
    shop.done(run, "exceptions/resolve", Some(later)).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;

    let next = shop.next_run().await;
    let (carried, status, detail) = question(&shop, next, who).await;
    assert_eq!(
        (status.as_str(), &detail["attendance_holds"][0]),
        ("OPEN", &hold)
    );
    let approval: Uuid = sqlx::query_scalar(
        "SELECT id FROM attendance_overtime_approvals WHERE employee_id = $1 AND work_date = $2",
    )
    .bind(who)
    .bind(holiday)
    .fetch_one(&shop.pool)
    .await
    .unwrap();
    let components = hold["pay_components"].as_array().unwrap().iter();
    let items: Vec<Value> = components
        .map(|component| json!({"work": {"employee_id": who, "work_date": hold["work_date"], "from_minutes": hold["from_minutes"],
            "to_minutes": hold["to_minutes"], "entry_id": hold["entry_id"], "evidence_kind": "DECISION", "evidence_id": approval},
            "pay_component": component, "imported_won": 0, "entitlement_won": 54_000}))
        .collect();
    let due = 54_000 * i64::try_from(items.len()).unwrap();
    let paid = json!({"wage_sources": [{"employee_id": who, "source_ref": "HOURS", "expected_revision": 1,
        "payroll": {"monthly_gross_pay_won": 2_000_000 + due, "base_pay_won": 2_000_000, "overtime_pay_won": due,
            "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 19_520, "local_income_tax_won": 1_950}},
        "reconciliation": {"imported_gross_won": 2_000_000, "items": items}}]});
    shop.done(next, "wage-sources", Some(paid)).await;
    let yes = json!({"action": "CONFIRM", "expected_version": shop.version(next).await});
    shop.done(next, &format!("exceptions/{carried}/resolve"), Some(yes))
        .await;
    assert_eq!(question(&shop, next, who).await.1, "CONFIRMED");
}
