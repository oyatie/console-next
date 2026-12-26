// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours typed without clock times in a payroll period: a typed day is never held or blocked
//! for being typed; overtime still open on it at the cutoff is held like recorded time, in
//! minutes, and an approval of those minutes covers it.
use super::*;
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::resolve_exceptions_in_tx;

fn allow<'a>(_: &'a mut sqlx::Transaction<'_, sqlx::Postgres>) -> attendance::TestAccessFuture<'a> {
    Box::pin(async {
        Ok(Box::new(|_| Ok(true)) as console_attendance_adapter_postgres::BoardReadAccess)
    })
}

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

/// Confirms the carried exception in a transaction it rolls back: true when coverage holds.
async fn confirms(rt: &PgPool, org: Uuid, run: Uuid, exception: Uuid, actor: Uuid) -> bool {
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
        Ok(resolved) => resolved[0].status == "CONFIRMED",
        Err(e) => {
            assert!(e.to_string().contains("approval of its minutes"), "{e}");
            false
        }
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
    sqlx::query("INSERT INTO payroll_wage_sources(org_id, run_id, employee_id, revision, source_ref, figures, verified_by)
        VALUES ($1,$2,$3,1,'Verified base pay',$4,$5)")
        .bind(w.org).bind(run).bind(w.people[0]).bind(json!({"reconciliation":{"imported_gross_won":3000000,"items":[]}}))
        .bind(actor.as_uuid()).execute(&pool).await.unwrap();
    let exception: Uuid = sqlx::query_scalar("INSERT INTO payroll_run_exceptions
        (org_id,run_id,employee_id,employee_display_name,kind,severity,summary_ko,detail,carried_from_run_id)
        VALUES ($1,$2,$3,'Employee','OVERTIME_ALLOWANCE','warn','Overtime settlement review',$4,$5) RETURNING id")
        .bind(w.org).bind(run).bind(w.people[0]).bind(json!({"declared_holds":[{"employee_id":w.people[0],
        "work_date":"2026-06-02","entry_id":entry,"minutes":120,"settlement_state":"HELD"}]}))
        .bind(original).fetch_one(&pool).await.unwrap();
    let actor = *actor.as_uuid();
    assert!(!confirms(&rt, w.org, run, exception, actor).await);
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
    assert!(confirms(&rt, w.org, run, exception, actor).await);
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
    assert!(!confirms(&rt, w.org, run, exception, actor).await);
}
