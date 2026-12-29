// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours typed without clock times in a payroll period: a typed day is never held or blocked
//! for being typed; overtime still open on it at the cutoff is held like recorded time, in
//! minutes, and an approval of those minutes covers it.
use super::*;

/// Saves typed hours for the first person in June, released and on a weekday schedule.
async fn typed_june(w: &attendance::World, cells: &[(time::Date, &str)]) -> Vec<Uuid> {
    let caller = w.hr();
    let (pattern, _) = w
        .store
        .create_pattern(&caller, &attendance::key(), attendance::office("Office"))
        .await
        .unwrap();
    w.store
        .assign_schedule(
            &caller,
            &attendance::key(),
            attendance::assign(
                Level::Workplace,
                w.workplaces[0],
                pattern.id,
                date!(2026 - 01 - 01),
            ),
        )
        .await
        .unwrap();
    let input = SaveInput {
        cells: cells
            .iter()
            .map(|&(date, value)| CellInput {
                employee_id: w.people[0],
                work_date: date,
                value: value.into(),
                long_span_confirmed: false,
                base_entry_id: None,
                hours: None,
                approves_minutes: 0,
                clocked_at: None,
            })
            .collect(),
        source: EntrySource::Manual,
        evidence: Evidence {
            kind: EvidenceKind::PaperSheet,
            note: None,
            confirmer_employee_id: None,
        },
    };
    w.store
        .save_entries(&caller, &attendance::key(), input)
        .await
        .unwrap();
    let month = w
        .store
        .person_month(&caller, w.people[0], "2026-06".into())
        .await
        .unwrap();
    cells
        .iter()
        .map(|(date, _)| {
            let day = month.days.iter().find(|d| d.date == *date).unwrap();
            day.entry.as_ref().unwrap().id
        })
        .collect()
}

/// A closed June run for the first person whose attendance cutoff has passed under a dated
/// employer rule, with its undisputed salary imported; returns the run's path and the caller.
async fn june_run(pool: &PgPool, w: &attendance::World) -> (PgPool, Keys, String, String) {
    let org = OrgId::one();
    let keys = Keys::generate();
    let rt = runtime_role_pool(pool).await;
    let actor = seed_user(pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(pool, org, actor, None).await;
    let token = keys.token(pool, actor, org, "EXECUTIVE").await;
    seed_period_lock(pool, org).await;
    let run = closed(pool, &rt, &keys, &token, actor, w.people[0]).await;
    // rls-arming: ok owner dates the run's attendance cutoff and the employer rule known before it.
    sqlx::query("UPDATE payroll_draft_runs SET attendance_cutoff_date='2026-06-30' WHERE id=$1")
        .bind(run)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO overtime_rule_attestations
          (org_id,confirmed_on,rule_reference,worker_notice_method,recorded_by,created_at)
        VALUES ($1,'2026-05-01','Rules A','Written',$2,'2026-05-01T00:00:00Z')",
    )
    .bind(w.org)
    .bind(w.admin)
    .execute(pool)
    .await
    .unwrap();
    let root = format!("/api/v1/payroll/runs/{run}");
    let payroll = json!({"monthly_gross_pay_won":3000000,"base_pay_won":3000000,"overtime_pay_won":0,
      "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}});
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("{root}/wage-sources"),
        &token,
        Some(json!({"wage_sources":[{
      "employee_id":w.people[0],"source_ref":"JUNE-TYPED","expected_revision":0,"payroll":payroll,
      "reconciliation":{"imported_gross_won":3000000,"items":[]}}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    (rt, keys, token, root)
}

async fn exceptions(rt: &PgPool, keys: &Keys, token: &str, root: &str) -> Value {
    let (status, page) = send(rt, keys, "GET", &format!("{root}/exceptions"), token, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    page
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn typed_days_without_open_overtime_never_hold_or_block_the_run(pool: PgPool) {
    seed_org(&pool, OrgId::one()).await;
    let mut w = attendance::world(pool.clone()).await;
    w.store = w.store.clone().with_declared_hours(true);
    let entries = typed_june(
        &w,
        &[
            (date!(2026 - 06 - 04), "8"),
            (date!(2026 - 06 - 05), "8h+2"),
        ],
    )
    .await;
    // rls-arming: ok owner seeds an approval of the typed minutes recorded before the cutoff.
    sqlx::query(
        "INSERT INTO attendance_declared_overtime_approvals
          (org_id,employee_id,work_date,entry_id,minutes,approver_employee_id,reason,recorded_by,
           recorded_at,idempotency_key,request_fingerprint)
         VALUES ($1,$2,'2026-06-05',$3,120,$4,'Supervisor confirmed the sheet',$5,'2026-06-06T00:00:00Z',
           'approved-before-the-cutoff',repeat('a',64))",
    )
    .bind(w.org)
    .bind(w.people[0])
    .bind(entries[1])
    .bind(w.people[1])
    .bind(w.admin)
    .execute(&pool)
    .await
    .unwrap();
    let (rt, keys, token, root) = june_run(&pool, &w).await;
    let page = exceptions(&rt, &keys, &token, &root).await;
    let items = &page["items"];
    assert!(
        items.as_array().unwrap().iter().all(|e| e["detail"]
            .get("attendance_holds")
            .or(e["detail"].get("declared_holds"))
            .is_none()),
        "{items}"
    );
    let (status, detail) = send(&rt, &keys, "POST", &format!("{root}/submit"), &token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn open_typed_overtime_is_held_in_minutes_and_the_salary_proceeds(pool: PgPool) {
    seed_org(&pool, OrgId::one()).await;
    let mut w = attendance::world(pool.clone()).await;
    w.store = w.store.clone().with_declared_hours(true);
    let entries = typed_june(&w, &[(date!(2026 - 06 - 02), "8h+2")]).await;
    let (rt, keys, token, root) = june_run(&pool, &w).await;
    let page = exceptions(&rt, &keys, &token, &root).await;
    let items = &page["items"];
    let exc = &items[0];
    assert!(exc["detail"].get("attendance_holds").is_none(), "{exc}");
    assert_eq!(
        exc["detail"]["declared_holds"],
        json!([{"employee_id":w.people[0],"work_date":"2026-06-02","entry_id":entries[0],
                "minutes":120,"settlement_state":"HELD"}])
    );
    let resolve = format!("{root}/exceptions/{}/resolve", exc["id"].as_str().unwrap());
    let confirm = Some(json!({"action":"CONFIRM","expected_version":page["decision_version"]}));
    assert_eq!(
        send(&rt, &keys, "POST", &resolve, &token, confirm).await.0,
        StatusCode::CONFLICT
    );
    let hold = Some(
        json!({"action":"HOLD","reason":"Pay base salary while typed overtime is reviewed",
        "expected_version":page["decision_version"]}),
    );
    let (status, detail) = send(&rt, &keys, "POST", &resolve, &token, hold).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, detail) = send(&rt, &keys, "POST", &format!("{root}/submit"), &token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
}

#[path = "carried_typed_overtime.rs"]
mod carried_typed_overtime;
