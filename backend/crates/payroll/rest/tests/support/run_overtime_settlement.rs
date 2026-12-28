// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_attendance_application::records::{
    CellInput, EntrySource, Evidence, EvidenceKind, SaveInput,
};
use console_attendance_domain::schedule::Level;
#[path = "../../../../attendance/adapter-postgres/tests/schedule/support.rs"]
mod attendance;
use attendance::TestReads;

async fn closed(
    pool: &PgPool,
    rt: &PgPool,
    keys: &Keys,
    token: &str,
    actor: UserId,
    employee: Uuid,
) -> Uuid {
    let org = OrgId::one();
    let run = seed_run(pool, org, actor).await;
    sqlx::query("INSERT INTO payroll_draft_lines(org_id,run_id,employee_id,employee_source_key,
        employee_display_name,employee_company,attendance_event_count) VALUES($1,$2,$3,'pay-worker','Employee','SAE',1)")
        .bind(org.as_uuid()).bind(run).bind(employee).execute(pool).await.unwrap();
    let (status, detail) = send(
        rt,
        keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/close-attendance"),
        token,
        Some(json!({"attest":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    run
}

async fn recorded_day(w: &attendance::World, employee: Uuid, date: time::Date) -> Uuid {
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
    entry_on(w, employee, date, "9-19").await
}

async fn entry_on(w: &attendance::World, employee: Uuid, date: time::Date, value: &str) -> Uuid {
    let caller = w.hr();
    let input = SaveInput {
        cells: vec![CellInput {
            employee_id: employee,
            work_date: date,
            value: value.into(),
            long_span_confirmed: false,
            base_entry_id: None,
            hours: None,
            approves_minutes: 0,
        }],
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
        .person_month(&caller, employee, date.to_string()[..7].into())
        .await
        .unwrap();
    month
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .entry
        .as_ref()
        .unwrap()
        .id
}

pub(super) async fn approved_hour(pool: &PgPool) -> (Uuid, Uuid, Uuid) {
    let w = attendance::world(pool.clone()).await;
    let employee = w.people[0];
    // Payslips must print the registered employer at period end.
    sqlx::query(
        "INSERT INTO business_registrations (org_id,id,legal_entity_id,brn,created_change_mode)
         VALUES ($1,gen_random_uuid(),$2,$3,'MIGRATION')",
    )
    .bind(w.org)
    .bind(w.entity)
    .bind(console_kernel_core::kr::synthetic::brn(81, 2).replace('-', ""))
    .execute(pool)
    .await
    .unwrap();
    let date = date!(2026 - 06 - 02);
    let entry = recorded_day(&w, employee, date).await;
    let evidence = approved_on(&w, employee, date).await;
    (employee, entry, evidence)
}

/// The approval of the hour from 18:00 on `date`.
async fn approved_on(w: &attendance::World, employee: Uuid, date: time::Date) -> Uuid {
    sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
        (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by)
        VALUES ($1,$2,$3,$4,1080,1140,'IN_APP','[]',$5) RETURNING id")
        .bind(w.org).bind(employee).bind(w.people[1]).bind(date).bind(w.admin).fetch_one(&w.owner).await.unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn imported_and_approved_overtime_settle_once_and_arrears_link_to_paid_line(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let (employee, entry, evidence) = approved_hour(&pool).await;
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    let reviewer = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    pay_view::grant_manage(&pool, org, reviewer, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let reviewer_token = keys.token(&pool, reviewer, org, "EXECUTIVE").await;
    seed_period_lock(&pool, org).await;
    let first = closed(&pool, &rt, &keys, &token, actor, employee).await;
    let row = |imported: i64, entitlement: i64, due: i64| {
        json!({"employee_id":employee,"source_ref":"VERIFIED-JUNE","expected_revision":0,
        "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000-due,"overtime_pay_won":due,
          "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}},
        "reconciliation":{"imported_gross_won":3000000-due+imported,"items":[{
          "work":{"employee_id":employee,"work_date":"2026-06-02","from_minutes":1080,"to_minutes":1140,
          "entry_id":entry,"evidence_kind":"DECISION","evidence_id":evidence},
          "pay_component":"OVERTIME","imported_won":imported,"entitlement_won":entitlement}]}})
    };
    let post = |run, command: String, data: Option<Value>| {
        let rt = &rt;
        let token = &token;
        let keys = &keys;
        async move {
            send(
                rt,
                keys,
                "POST",
                &format!("/api/v1/payroll/runs/{run}/{command}"),
                token,
                data,
            )
            .await
        }
    };
    let batch = |row: Value| Some(json!({"wage_sources":[row]}));
    let mut input = row(50000, 50000, 50000);
    let mut monthly = input.clone();
    monthly.as_object_mut().unwrap().remove("reconciliation");
    let (status, detail) = post(first, "wage-sources".into(), batch(monthly)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let exception: Uuid = sqlx::query_scalar(
        "SELECT id FROM payroll_run_exceptions WHERE run_id=$1 AND kind='OVERTIME_ALLOWANCE'",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    let resolve = format!("exceptions/{exception}/resolve");
    let confirm = |shown: &Value| {
        let version = &shown["decision_version"];
        Some(json!({"action":"CONFIRM", "expected_version": version}))
    };
    assert_eq!(
        post(first, resolve.clone(), confirm(&detail)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    input["expected_revision"] = json!(1);
    let mut stale = input.clone();
    stale["reconciliation"]["items"][0]["work"]["entry_id"] = json!(Uuid::new_v4());
    assert_eq!(
        post(first, "wage-sources".into(), batch(stale)).await.0,
        StatusCode::CONFLICT
    );
    // No schedule planned this hour, so none can stand for it.
    let mut planned = input.clone();
    planned["reconciliation"]["items"][0]["work"]["evidence_kind"] = json!("SCHEDULE");
    assert_eq!(
        post(first, "wage-sources".into(), batch(planned)).await.0,
        StatusCode::CONFLICT
    );
    let (status, detail) = post(first, "wage-sources".into(), batch(input.clone())).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
    let receipt: (Uuid, i64, i64) = sqlx::query_as(
        "SELECT id,due_won,adjustment_won FROM payroll_overtime_settlements WHERE run_id=$1",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((receipt.1, receipt.2), (50000, 0));
    let (status, detail) = post(first, resolve, confirm(&detail)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let second = closed(&pool, &rt, &keys, &token, actor, employee).await;
    assert_eq!(
        post(
            second,
            "wage-sources".into(),
            batch(row(50000, 50000, 50000))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (status, submitted) = post(first, "submit".into(), None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    let version = &submitted["decision_version"];
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{first}/decision"),
        &reviewer_token,
        Some(json!({"decision":"APPROVE", "expected_version": version})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let when = (OffsetDateTime::now_utc() + Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    assert_eq!(
        post(
            first,
            "schedule-disbursement".into(),
            Some(json!({"scheduled_at":when}))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    for state in ["SUBMITTED_TO_BANK", "PAID"] {
        let (status, detail) = post(
            first,
            "disbursement/attest".into(),
            Some(json!({"status":state})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
    }
    let (status, detail) = post(
        second,
        "wage-sources".into(),
        batch(row(50000, 55000, 5000)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
    let delta:(Uuid,i64,i64,i64)=sqlx::query_as("SELECT prior_id,prior_won,due_won,adjustment_won FROM payroll_overtime_settlements WHERE run_id=$1")
        .bind(second).fetch_one(&pool).await.unwrap();
    assert_eq!(delta, (receipt.0, 50000, 5000, 5000));
}

#[path = "carried_overtime_nonwork.rs"]
mod carried_nonwork;
#[path = "declared_day_payroll.rs"]
mod declared_day;
#[path = "overtime_lock_order.rs"]
mod lock_order;
#[path = "recalculated_exception.rs"]
mod recalculated_exception;
#[path = "rejected_overtime_hold.rs"]
mod rejected_hold;
#[path = "unrecorded_days.rs"]
mod unrecorded_days;
