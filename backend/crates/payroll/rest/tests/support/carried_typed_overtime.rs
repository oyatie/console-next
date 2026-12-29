// SPDX-License-Identifier: LicenseRef-Proprietary
//! A question about typed hours that an earlier run held: approved since, their pay has to be in the source.
use super::*;
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::resolve_exceptions_in_tx;

fn allow<'a>(_: &'a mut sqlx::Transaction<'_, sqlx::Postgres>) -> attendance::TestAccessFuture<'a> {
    Box::pin(async {
        Ok(Box::new(|_| Ok(true)) as console_attendance_adapter_postgres::BoardReadAccess)
    })
}

/// Confirms the carried exception in a transaction it rolls back: the refusal's code, or none.
async fn refusal(
    rt: &PgPool,
    org: Uuid,
    run: Uuid,
    exception: Uuid,
    actor: Uuid,
) -> Option<&'static str> {
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let version = load_payroll_decision_version_in_tx(&mut tx, org, run)
        .await
        .unwrap()
        .unwrap();
    let result =
        resolve_exceptions_in_tx(&mut tx, run, [exception], actor, "CONFIRM", None, &version).await;
    tx.rollback().await.unwrap();
    match result {
        Ok(resolved) => {
            assert_eq!(resolved[0].status, "CONFIRMED");
            None
        }
        Err(e) => Some(e.into_kernel_error().code.unwrap()),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn carried_typed_overtime_is_covered_by_an_approval_of_its_minutes(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let mut w = attendance::world(pool.clone()).await;
    w.store = w.store.clone().with_declared_hours(true);
    let date = date!(2026 - 06 - 02);
    let entry = typed_june(&w, &[(date, "8h+2")]).await[0];
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    let rt = runtime_role_pool(&pool).await;
    let original = seed_run(&pool, org, actor).await;
    let run = seed_run(&pool, org, actor).await;
    // rls-arming: ok owner seeds a carried, open payroll exception and itemized wage source.
    sqlx::query("UPDATE payroll_draft_runs SET status='CALCULATED' WHERE org_id=$1 AND id=$2")
        .bind(w.org)
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    // rls-arming: ok owner seeds the line and the revisions of its wage source.
    sqlx::query("INSERT INTO payroll_draft_lines(org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company)
        VALUES ($1,$2,$3,'typed','Employee','Company')")
        .bind(w.org).bind(run).bind(w.people[0]).execute(&pool).await.unwrap();
    let source = async |revision: i32, figures: Value| {
        sqlx::query("INSERT INTO payroll_wage_sources(org_id, run_id, employee_id, revision, source_ref, figures, verified_by)
            VALUES ($1,$2,$3,$4,'Verified base pay',$5,$6)")
            .bind(w.org).bind(run).bind(w.people[0]).bind(revision).bind(figures).bind(actor.as_uuid()).execute(&pool).await.unwrap();
    };
    source(1, json!({"monthly_gross_pay_won":3000000})).await;
    let exception: Uuid = sqlx::query_scalar("INSERT INTO payroll_run_exceptions
        (org_id,run_id,employee_id,employee_display_name,kind,severity,summary_ko,detail,carried_from_run_id)
        VALUES ($1,$2,$3,'Employee','OVERTIME_ALLOWANCE','warn','Overtime settlement review',$4,$5) RETURNING id")
        .bind(w.org).bind(run).bind(w.people[0]).bind(json!({"declared_holds":[{"employee_id":w.people[0],
        "work_date":"2026-06-02","entry_id":entry,"minutes":120,"settlement_state":"HELD"}]}))
        .bind(original).fetch_one(&pool).await.unwrap();
    let admin = *actor.as_uuid();
    let refused = async || refusal(&rt, w.org, run, exception, admin).await;
    let unverified = Some("payroll_carried_overtime_unverified");
    assert_eq!(refused().await, unverified);
    let base = json!({"monthly_gross_pay_won":3000000,"base_pay_won":3000000,"overtime_pay_won":0,
        "reconciliation":{"imported_gross_won":3000000,"items":[]}});
    source(2, base).await;
    assert_eq!(refused().await, unverified);
    // rls-arming: ok owner links the HR account to the second person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&pool)
        .await
        .unwrap();
    let decide = |cancels_id| DeclaredOvertimeDecisionInput {
        work_date: date,
        entry_id: entry,
        reason: "Supervisor confirmed the sheet".into(),
        cancels_id,
    };
    let (approval, _) = w
        .store
        .decide_declared_overtime(
            &w.hr(),
            w.people[0],
            &attendance::key(),
            decide(None),
            allow,
        )
        .await
        .unwrap();
    // Approved, but the source pays base pay alone.
    assert_eq!(refused().await, Some("payroll_carried_overtime_unpaid"));
    let paid = json!({"monthly_gross_pay_won":3050000,"base_pay_won":3000000,"overtime_pay_won":0,
        "reconciliation":{"imported_gross_won":3050000,"items":[]}});
    source(3, paid).await;
    assert_eq!(refused().await, None);
    w.store
        .decide_declared_overtime(
            &w.hr(),
            w.people[0],
            &attendance::key(),
            decide(Some(approval)),
            allow,
        )
        .await
        .unwrap();
    assert_eq!(refused().await, unverified);
}
