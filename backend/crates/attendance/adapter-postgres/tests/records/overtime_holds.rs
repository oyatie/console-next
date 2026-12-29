// SPDX-License-Identifier: LicenseRef-Proprietary
use super::save::{cell, save, scheduled};
use super::support::{World, key};
use console_attendance_adapter_postgres::{
    payroll_holds_for_employees, payroll_overtime_holds_for_employees,
};
use console_attendance_application::overtime::OvertimeSourceRow;
use sqlx::PgPool;
use time::{
    Date, Duration, OffsetDateTime,
    macros::{date, datetime},
};

async fn holds(
    w: &World,
    first: Date,
    last: Date,
    cutoff: Option<OffsetDateTime>,
) -> Vec<OvertimeSourceRow> {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    payroll_overtime_holds_for_employees(
        &mut tx,
        w.org,
        &[w.people[1], w.people[0], w.people[0]],
        first,
        last,
        cutoff,
    )
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn cutoff_holds_follow_effective_rules_but_rejected_applications_always_require_work_review(
    pool: PgPool,
) {
    let w = scheduled(pool).await;
    let d = date!(2026 - 10 - 06);
    w.store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![cell(&w, 0, d, "9-20"), cell(&w, 1, d, "9-19")]),
        )
        .await
        .unwrap();
    let now = OffsetDateTime::now_utc();
    let cutoff = now - Duration::hours(2);
    // rls-arming: ok owner seeds the genuine order of an earlier application decision and its evidence.
    let rejected:uuid::Uuid=sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
        (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint)
        VALUES ($1,$2,$3,1110,1140,$4,'IN_APP','[]',$5,'2026-10-05T01:00:00Z','PRIOR_REJECTED','Shift application declined','application-before-work',repeat('a',64)) RETURNING id")
        .bind(w.org).bind(w.people[0]).bind(d).bind(w.people[1]).bind(w.admin).fetch_one(&w.owner).await.unwrap();
    for end in [None, Some(cutoff), Some(now + Duration::days(1))] {
        let rows = holds(&w, d, d, end).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].settlement_state,
                rows[0].prior_rejection_id,
                rows[0].from_minutes,
                rows[0].to_minutes
            ),
            ("DISPUTED", Some(rejected), 1110, 1140)
        );
    }
    // rls-arming: ok owner adds a dated employer rule known before the cutoff.
    sqlx::query(
        "INSERT INTO overtime_rule_attestations
          (org_id,confirmed_on,rule_reference,worker_notice_method,recorded_by,created_at)
        VALUES ($1,'2026-10-05','Rules A','Written',$2,$3)",
    )
    .bind(w.org)
    .bind(w.admin)
    .bind(cutoff - Duration::days(1))
    .execute(&w.owner)
    .await
    .unwrap();
    let rows = holds(&w, d, d, Some(cutoff)).await;
    let minutes = |state| {
        rows.iter()
            .filter(|r| r.settlement_state == state)
            .map(|r| r.to_minutes - r.from_minutes)
            .sum::<u16>()
    };
    assert_eq!((minutes("DISPUTED"), minutes("HELD")), (30, 150));
    assert!(
        rows.windows(2)
            .all(|r| (r[0].employee_id, r[0].from_minutes) < (r[1].employee_id, r[1].from_minutes))
    );
    assert_eq!(holds(&w, d, d, None).await.len(), 1);
    assert_eq!(
        holds(&w, d, d, Some(now + Duration::days(1))).await.len(),
        1
    );
    // A later approval affects current recognition, but the cutoff record still shows arrears.
    // rls-arming: ok owner seeds a signed approval dated after the simulated payroll cutoff.
    sqlx::query("INSERT INTO attendance_overtime_approvals
       (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,decision_kind,decision_reason,idempotency_key,request_fingerprint)
       VALUES ($1,$2,$3,1110,1140,$4,'IN_APP','[]',$5,'POST_APPROVED','Confirmed actual work','verified-after-cutoff',repeat('b',64))")
       .bind(w.org).bind(w.people[0]).bind(d).bind(w.people[1]).bind(w.admin).execute(&w.owner).await.unwrap();
    assert!(holds(&w, d, d, None).await.is_empty());
    let old = holds(&w, d, d, Some(cutoff)).await;
    assert!(
        old.iter()
            .any(|r| r.prior_rejection_id == Some(rejected) && r.settlement_state == "DISPUTED")
    );
}

/// The rule for one person from `from` on; the trigger refuses a date gone by, the fixture skips it.
async fn rule_from(w: &World, person: usize, value: &str, from: OffsetDateTime) {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO tenant_setting_overrides
           (org_id,key,scope_entity_id,value,effective_from,set_by,reason_code)
         VALUES ($1,'attendance.overtime_recognition',$2,to_jsonb($3::text),$4,$5,'POLICY_REVIEW')",
    )
    .bind(w.org)
    .bind(w.people[person])
    .bind(value)
    .bind(from)
    .bind(w.admin)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_goes_by_the_rule_it_began_under_whenever_its_payroll_runs(pool: PgPool) {
    let mut w = scheduled(pool).await;
    w.store = w.store.clone().with_declared_hours(true);
    let (tue, wed) = (date!(2026 - 10 - 06), date!(2026 - 10 - 07));
    w.store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                cell(&w, 0, tue, "9-20"),
                cell(&w, 0, wed, "9-20"),
                cell(&w, 1, tue, "8h+2"),
                cell(&w, 1, wed, "8h+2"),
            ]),
        )
        .await
        .unwrap();
    // rls-arming: ok owner adds a dated employer rule known before every cutoff.
    sqlx::query(
        "INSERT INTO overtime_rule_attestations
          (org_id,confirmed_on,rule_reference,worker_notice_method,recorded_by,created_at)
         VALUES ($1,'2026-10-01','Rules A','Written',$2,'2026-10-01T00:00:00Z')",
    )
    .bind(w.org)
    .bind(w.admin)
    .execute(&w.owner)
    .await
    .unwrap();
    // The first person's approval ends on Tuesday afternoon, the second person's starts there.
    let afternoon = datetime!(2026-10-06 14:00 +9);
    rule_from(&w, 0, "recorded", afternoon).await;
    rule_from(&w, 1, "recorded", datetime!(2026-10-01 00:00 +9)).await;
    rule_from(&w, 1, "approval", afternoon).await;

    for cutoff in [
        datetime!(2026-10-08 00:00 +9),
        datetime!(2026-11-01 00:00 +9),
    ] {
        let mut tx = w.owner.begin().await.unwrap();
        let (punched, declared) =
            payroll_holds_for_employees(&mut tx, w.org, &w.people[..2], tue, wed, Some(cutoff))
                .await
                .unwrap();
        assert!(
            punched
                .iter()
                .all(|row| (row.employee_id, row.work_date) == (w.people[0], tue)),
            "{cutoff}: {punched:?}"
        );
        assert!(!punched.is_empty(), "{cutoff}");
        assert_eq!(
            declared
                .iter()
                .map(|row| (row.employee_id, row.work_date, row.minutes))
                .collect::<Vec<_>>(),
            [(w.people[1], wed, 120)],
            "{cutoff}"
        );
    }
}
