// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A day recorded as hours without clock times, overtime included, neither holds nor blocks
/// the payroll run of its period: holds come from overtime windows, which typed hours lack.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_declared_day_never_holds_or_blocks_the_run(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let mut w = attendance::world(pool.clone()).await;
    w.store = w.store.clone().with_declared_hours(true);
    let employee = w.people[0];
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
    let cell = |date, value: &str| CellInput {
        employee_id: employee,
        work_date: date,
        value: value.into(),
        long_span_confirmed: false,
        base_entry_id: None,
    };
    let input = SaveInput {
        cells: vec![
            cell(date!(2026 - 06 - 02), "8h+2"),
            cell(date!(2026 - 06 - 03), "8"),
        ],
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
        .person_month(&caller, employee, "2026-06".into())
        .await
        .unwrap();
    let open: u32 = month.days.iter().map(|d| d.recognition.excess_open).sum();
    assert_eq!(open, 120, "the typed overtime is still open");

    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    seed_period_lock(&pool, org).await;
    let run = closed(&pool, &rt, &keys, &token, actor, employee).await;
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
      "employee_id":employee,"source_ref":"JUNE-DECLARED","expected_revision":0,"payroll":payroll,
      "reconciliation":{"imported_gross_won":3000000,"items":[]}}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, exceptions) = send(
        &rt,
        &keys,
        "GET",
        &format!("{root}/exceptions"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exceptions}");
    assert!(
        exceptions["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["detail"].get("attendance_holds").is_none()),
        "{exceptions}"
    );
    let (status, detail) = send(&rt, &keys, "POST", &format!("{root}/submit"), &token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
}
