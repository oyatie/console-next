// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay settlement and a close of the last day's roster never run at the same moment.
use super::*;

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
