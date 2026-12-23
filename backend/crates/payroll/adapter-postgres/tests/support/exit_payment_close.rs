// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay settlement and a close of the last day's roster never run at the same moment.
use super::*;
use console_payroll_adapter_postgres::pay_groups::membership::AssignMembership;
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use console_platform_test_support::overlap::overlap;
use std::future::ready;

/// The run of the last day's period is attributed to the month its group's rules give, up to a
/// month either side, so a close of any of them waits until the settlement is committed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_waits_for_a_settlement_of_its_roster(pool: PgPool) {
    let f = leaver(&pool, "exit-close", None).await;
    let mut runs = Vec::new();
    for month in ["2026-10-01", "2026-11-01", "2026-12-01"] {
        // rls-arming: ok owner creates the regular runs before the runtime submit.
        let run: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, kind, pay_group_id, attribution_month, pay_date, period_start, period_end, \
               variable_period_start, variable_period_end, source_label, status, created_by) \
             SELECT g.org_id, 'REGULAR', g.id, $2::date, '2026-12-31', '2026-10-16', '2026-11-15', '2026-10-16', '2026-11-15', \
               $2, 'STAGED', $3 FROM pay_groups g WHERE g.org_id = $1 RETURNING id",
        )
        .bind(f.org.as_uuid())
        .bind(month)
        .bind(f.verifier.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        runs.push(run);
    }
    let (org, verifier) = (f.org, f.verifier);
    let subject = ExitRunSubject {
        case: f.case,
        employee: f.employee,
        last_day: date!(2026 - 11 - 01),
        pay_date: date!(2026 - 11 - 04),
        package_digest: None,
    };
    let statement = statement(f.evidence, 4900);
    let owner = pool.clone();
    with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
        &f.runtime,
        org,
        move |tx| {
            Box::pin(async move {
                submit_in_tx(tx, org, verifier, subject, &statement).await?;
                for run in runs {
                    let mut close = owner.begin().await?;
                    sqlx::query("SET LOCAL lock_timeout = '300ms'")
                        .execute(close.as_mut())
                        .await?;
                    let waited = lifecycle::close_attendance_in_tx(
                        &mut close,
                        run,
                        *verifier.as_uuid(),
                        datetime!(2026-11-20 01:00 UTC),
                    )
                    .await;
                    let waited = format!("{waited:?}");
                    assert!(waited.contains("lock timeout"), "{waited}");
                }
                Ok(())
            })
        },
    )
    .await
    .unwrap();
}

/// The leaver is on the first group's staged run and has since moved to the second. The close
/// that takes them off that run commits while the settlement waits for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_is_refused_when_the_close_it_waited_for_changes_its_group(pool: PgPool) {
    let f = leaver(&pool, "exit-moved", None).await;
    let first = f.store.list_pay_groups(f.org, f.verifier).await.unwrap();
    let first = first.items[0].id;
    let mut second = input(f.entity);
    second.name = "Second group".into();
    let second = f.store.create_pay_group(f.org, f.verifier, second).await;
    let second = second.unwrap().id;
    // Someone else the first run pays, who joined after its attendance period.
    let joined = date!(2026 - 11 - 20);
    // rls-arming: ok owner employs them before the runtime commands.
    let other: Uuid = sqlx::query_scalar(
        "UPDATE employees SET hire_date = $2::date::text WHERE id = (SELECT employee_id FROM users WHERE id = $1) RETURNING id",
    )
    .bind(f.reviewer.as_uuid())
    .bind(joined)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, valid_from, cause, actor_id, command_id) \
         VALUES ($1, $2, $3, $4, 'MIGRATION', $5, gen_random_uuid())",
    )
    .bind(f.org.as_uuid())
    .bind(other)
    .bind(f.entity)
    .bind(joined)
    .bind(f.verifier.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let hired = date!(2026 - 01 - 01);
    let assign = |employee, from, to, on| {
        let input = AssignMembership {
            pay_group_id: to,
            employee_id: employee,
            effective_from: on,
            expected_pay_group_id: from,
        };
        f.store.assign_membership(f.org, f.verifier, input)
    };
    assign(f.employee, None, first, hired).await.unwrap();
    assign(other, None, first, joined).await.unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id, kind, pay_group_id, attribution_month, pay_date, period_start, period_end, \
           variable_period_start, variable_period_end, source_label, status, created_by) \
         VALUES ($1, 'REGULAR', $2, '2026-11-01', '2026-11-30', '2026-11-01', '2026-11-30', '2026-11-01', '2026-11-15', \
           'November', 'STAGED', $3) RETURNING id",
    )
    .bind(f.org.as_uuid())
    .bind(first)
    .bind(f.verifier.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    let period = (date!(2026 - 11 - 01), date!(2026 - 11 - 30));
    let mut staged = pool.begin().await.unwrap();
    let lines = materialise_roster_in_tx(&mut staged, *f.org.as_uuid(), run, period.0, period.1);
    assert_eq!(lines.await.unwrap(), 2);
    staged.commit().await.unwrap();
    assign(f.employee, Some(first), second, hired)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', '2026-11-01', '2026-11-30', 'freeze')",
    )
    .bind(f.org.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let mut close = pool.begin().await.unwrap();
    let at = datetime!(2026-12-01 01:00 UTC);
    lifecycle::close_attendance_in_tx(&mut close, run, *f.verifier.as_uuid(), at)
        .await
        .unwrap();
    let settled = overlap(&pool, close, submit_final_pay(&f, 4900), ready(())).await;
    assert!(
        settled.overlapped,
        "the settlement did not wait for the close"
    );
    let refused = settled.first.expect_err("filed under the group they left");
    assert_eq!(refused.kind(), ErrorKind::Conflict, "{refused:?}");

    let (again, created) = submit_final_pay(&f, 4900).await.unwrap();
    assert!(created);
    let group: Uuid =
        sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
            .bind(again)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(group, second);
}
