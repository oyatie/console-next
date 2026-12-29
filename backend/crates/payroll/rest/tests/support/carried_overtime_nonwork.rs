// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_attendance_application::overtime::{
    NonWorkEvidence, OvertimeAction, OvertimeDecisionInput,
};

fn allow<'a>(_: &'a mut sqlx::Transaction<'_, sqlx::Postgres>) -> attendance::TestAccessFuture<'a> {
    Box::pin(async {
        Ok(Box::new(|_| Ok(true)) as console_attendance_adapter_postgres::BoardReadAccess)
    })
}
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::resolve_exceptions_in_tx;
use sqlx::Acquire as _;

pub(super) async fn disposition(w: &attendance::World, date: time::Date, start: i32, end: i32) {
    let id = Uuid::new_v4();
    let mut tx = w.owner.begin().await.unwrap();
    // rls-arming: ok owner seeds a historical attendance disposition subject to production constraints.
    sqlx::query("INSERT INTO attendance_exceptions
        (id,org_id,employee_id,work_date,from_minutes,to_minutes,workplace_id,due_on,kind,code,detail,created_by,idempotency_key,request_fingerprint)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$4::date+1,'UNAPPROVED_OVERTIME',$8,'Review recorded presence',$9,$8,repeat('a',64))")
        .bind(id).bind(w.org).bind(w.people[0]).bind(date).bind(start).bind(end)
        .bind(w.workplaces[0]).bind(id.to_string()).bind(w.admin).execute(tx.as_mut()).await.unwrap();
    sqlx::query(
        "INSERT INTO attendance_exception_resolutions
        (org_id,exception_id,action,reason,reason_code,evidence,worker_notice_via,actor_user_id)
        VALUES ($1,$2,'NOT_WORK','Employee confirmed personal presence','PERSONAL_PRESENCE',
        '[{\"kind\":\"PAPER_SHEET\",\"note\":\"Signed time sheet\"}]','IN_APP',$3)",
    )
    .bind(w.org)
    .bind(id)
    .bind(w.admin)
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("UPDATE attendance_exceptions SET status='RESOLVED' WHERE org_id=$1 AND id=$2")
        .bind(w.org)
        .bind(id)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn confirm(rt: &PgPool, org: Uuid, run: Uuid, exception: Uuid, actor: Uuid) -> bool {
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
            true
        }
        Err(e) => {
            assert!(e.to_string().contains("confirmed non-work"), "{e}");
            false
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn carried_nonwork_requires_full_coverage_on_the_current_recorded_entry(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let w = attendance::world(pool.clone()).await;
    let employee = w.people[0];
    let date = date!(2026 - 06 - 02);
    let entry = recorded_day(&w, employee, date).await;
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
    sqlx::query("INSERT INTO payroll_wage_sources(org_id, run_id, employee_id, revision, source_ref, figures, verified_by)
        VALUES ($1,$2,$3,1,'Verified base pay',$4,$5)")
        .bind(w.org).bind(run).bind(employee).bind(json!({"reconciliation":{"imported_gross_won":3000000,"items":[]}}))
        .bind(actor.as_uuid()).execute(&pool).await.unwrap();
    let exception: Uuid = sqlx::query_scalar("INSERT INTO payroll_run_exceptions
        (org_id,run_id,employee_id,employee_display_name,kind,severity,summary_ko,detail,carried_from_run_id)
        VALUES ($1,$2,$3,'Employee','OVERTIME_ALLOWANCE','warn','Overtime settlement review',$4,$5) RETURNING id")
        .bind(w.org).bind(run).bind(employee).bind(json!({"attendance_holds":[{"employee_id":employee,
        "work_date":"2026-06-02","entry_id":entry,"from_minutes":1080,"to_minutes":1140}]}))
        .bind(original).fetch_one(&pool).await.unwrap();
    assert!(!confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&pool)
        .await
        .unwrap();
    let proof = NonWorkEvidence {
        entry_id: entry,
        reason_code: Some("PERSONAL_PRESENCE".into()),
        evidence_ref: Some("Signed register page 2".into()),
        written_notice_on: Some(date),
    };
    let cmd = OvertimeDecisionInput {
        work_date: date,
        from_minutes: 1080,
        to_minutes: 1140,
        action: OvertimeAction::NotWork,
        reason: "Employee present on personal business".into(),
        non_work: Some(proof.clone()),
        cancels_id: None,
    };
    let key = attendance::key();
    let (id, fresh) = w
        .store
        .decide_overtime(&w.hr(), employee, &key, cmd.clone(), allow)
        .await
        .unwrap();
    assert!(fresh);
    assert_eq!(
        w.store
            .decide_overtime(&w.hr(), employee, &key, cmd.clone(), allow)
            .await
            .unwrap(),
        (id, false)
    );
    assert!(confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
    let register = w
        .store
        .overtime_decisions(&w.hr(), employee, date, allow)
        .await
        .unwrap();
    assert!(
        register
            .sources
            .iter()
            .any(|r| r.settlement_state == "EXCLUDED"
                && r.evidence_id == Some(id)
                && !r.recognised)
    );
    assert_eq!(
        register.decisions[0].non_work.as_ref().unwrap().entry_id,
        entry
    );
    let mut review = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(review.as_mut())
        .await
        .unwrap();
    let version = load_payroll_decision_version_in_tx(&mut review, w.org, run)
        .await
        .unwrap()
        .unwrap();
    resolve_exceptions_in_tx(
        &mut review,
        run,
        [exception],
        *actor.as_uuid(),
        "CONFIRM",
        None,
        &version,
    )
    .await
    .unwrap();
    // Once the person is paid here, a source without the pay before overtime opens the answer again; it does not stop the calculation.
    let mut later = review.begin().await.unwrap();
    sqlx::query("INSERT INTO payroll_draft_lines(org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company)
        VALUES ($1,$2,$3,'returned','Employee','Company')")
        .bind(w.org).bind(run).bind(employee).execute(later.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO payroll_wage_sources(org_id, run_id, employee_id, revision, source_ref, figures, verified_by)
        VALUES ($1,$2,$3,2,'Base pay alone','{}',$4)")
        .bind(w.org).bind(run).bind(employee).bind(actor.as_uuid()).execute(later.as_mut()).await.unwrap();
    let reopened = console_payroll_adapter_postgres::lifecycle::overtime_holds::sync_in_tx(
        &mut later,
        run,
        &[],
        &[],
    )
    .await;
    assert!(matches!(reopened, Ok(true)), "{reopened:?}");
    later.rollback().await.unwrap();
    review.commit().await.unwrap();
    let cancel = OvertimeDecisionInput {
        action: OvertimeAction::Cancel,
        non_work: None,
        cancels_id: Some(id),
        ..cmd.clone()
    };
    w.store
        .decide_overtime(&w.hr(), employee, &attendance::key(), cancel, allow)
        .await
        .unwrap();
    let mut review = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(review.as_mut())
        .await
        .unwrap();
    let reopened = console_payroll_adapter_postgres::lifecycle::overtime_holds::sync_in_tx(
        &mut review,
        run,
        &[],
        &[],
    )
    .await
    .unwrap();
    assert!(
        reopened,
        "a cancelled disposition must reopen the previously confirmed hold on recheck"
    );
    review.commit().await.unwrap();
    assert!(!confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
    let mut stale = cmd;
    stale.non_work = Some(NonWorkEvidence {
        entry_id: Uuid::new_v4(),
        ..proof
    });
    assert!(
        w.store
            .decide_overtime(&w.hr(), employee, &attendance::key(), stale, allow)
            .await
            .is_err()
    );
    disposition(&w, date, 1080, 1110).await;
    assert!(!confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
    disposition(&w, date, 1080, 1140).await;
    assert!(confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
    let correction = SaveInput {
        cells: vec![CellInput {
            employee_id: employee,
            work_date: date,
            value: "9-20".into(),
            long_span_confirmed: false,
            base_entry_id: Some(entry),
            hours: None,
            approves_minutes: 0,
            clocked_at: None,
        }],
        source: EntrySource::Manual,
        evidence: Evidence {
            kind: EvidenceKind::PaperSheet,
            note: Some("Corrected sheet".into()),
            confirmer_employee_id: None,
        },
    };
    w.store
        .save_entries(&w.hr(), &attendance::key(), correction)
        .await
        .unwrap();
    assert!(!confirm(&rt, w.org, run, exception, *actor.as_uuid()).await);
}
