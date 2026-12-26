// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run that pays its overtime by the interval: each interval is still checked against the day it
//! was worked and against what other runs paid, but all of them in the same few statements.
use super::*;

/// 300 people of three intervals stay under the 1,000 an upload may have.
const DAYS: [&str; 3] = ["2026-10-06", "2026-10-07", "2026-10-08"];
/// One more hour that everyone had asked for and been refused: held on their own line, not paid.
const REFUSED: &str = "2026-10-13";

/// Both employers keep office hours, and on [`DAYS`] everyone stayed an hour longer with approval.
async fn hour_over(h: &Harness) {
    let day =
        r#"{"kind":"WORK","shift":{"start":540,"end":1080,"breaks":[{"start":720,"end":780}]}}"#;
    let week = format!(
        r#"{{"kind":"WEEKLY","days":[{},{{"kind":"REST_DAY"}},{{"kind":"WEEKLY_HOLIDAY"}}]}}"#,
        [day; 5].join(",")
    );
    sql(h, format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         CREATE TEMP TABLE office ON COMMIT DROP AS SELECT org_id, id AS by, gen_random_uuid() AS pattern, gen_random_uuid() AS batch, \
           repeat('0',64) AS mark FROM users WHERE org_id='{}' LIMIT 1; \
         INSERT INTO attendance_work_patterns (org_id,id,name,kind,spec,weekly_minutes,cycle_days,created_by,idempotency_key,request_fingerprint) \
           SELECT org_id,pattern,'Office','WEEKLY','{week}',2400,7,by,mark,mark FROM office; \
         INSERT INTO attendance_schedule_layers (org_id,scope_kind,workplace_id,pattern_id,effective_from,version,created_by,idempotency_key,request_fingerprint) \
           SELECT org_id,'WORKPLACE',w.id,pattern,'2020-01-01',1,by,mark,mark FROM office JOIN workplaces w USING (org_id); \
         INSERT INTO attendance_batches (org_id,id,source,evidence_kind,cells,created_by,idempotency_key,request_fingerprint) \
           SELECT org_id,batch,'IMPORT','PAPER_SHEET',1,by,mark,mark FROM office; \
         INSERT INTO attendance_entries (org_id,batch_id,employee_id,work_date,kind,segments,created_by) \
           SELECT org_id,batch,e.id,d::date,'TIMES','[{{\"start\":540,\"end\":1140}}]',by \
           FROM office JOIN employees e USING (org_id) CROSS JOIN UNNEST(ARRAY['{REFUSED}','{}']) d; \
         INSERT INTO attendance_overtime_approvals (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by) \
           SELECT org_id,employee_id,employee_id,work_date,1080,1140,'IN_APP','[]',created_by FROM attendance_entries WHERE work_date<>'{REFUSED}'; \
         INSERT INTO attendance_overtime_approvals (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by, \
             recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint) \
           SELECT org_id,employee_id,employee_id,work_date,1080,1140,'IN_APP','[]',created_by, \
             '2026-10-01T01:00:00Z','PRIOR_REJECTED','Not needed','refused-'||employee_id,repeat('a',64) FROM attendance_entries WHERE work_date='{REFUSED}'; \
         COMMIT;",
        h.org.as_uuid(),
        DAYS.join("','")
    ))
    .await;
}

/// The run's pay as its preparer uploads it, 30,000 won an interval.
async fn itemized_pay(h: &Harness, run: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('employee_id',l.employee_id,'expected_revision',0,'source_ref','PAY', \
           'payroll',jsonb_build_object('monthly_gross_pay_won',3000000,'base_pay_won',3000000-30000*count(*), \
             'overtime_pay_won',30000*count(*),'nts_tax_row',jsonb_build_object('table_version','verified', \
               'monthly_income_tax_won',74350,'local_income_tax_won',7430)), \
           'reconciliation',jsonb_build_object('imported_gross_won',3000000,'items',jsonb_agg(jsonb_build_object( \
             'work',jsonb_build_object('employee_id',e.employee_id,'work_date',e.work_date,'from_minutes',a.from_minutes, \
               'to_minutes',a.to_minutes,'entry_id',e.id,'evidence_kind','DECISION','evidence_id',a.id), \
             'pay_component','OVERTIME','imported_won',30000,'entitlement_won',30000)))) \
         FROM payroll_draft_lines l JOIN attendance_entries e USING (org_id,employee_id) \
         JOIN attendance_overtime_approvals a USING (org_id,employee_id,work_date) \
         WHERE l.run_id=$1 AND a.work_date<>$2::text::date GROUP BY l.id,l.employee_id",
    )
    .bind(run)
    .bind(REFUSED)
    .fetch_all(&h.pool)
    .await
    .unwrap()
}

async fn pay_by_the_interval(h: &Harness, tokens: &[String; 3], group: Uuid) -> Vec<Step> {
    let [maker, decider, _] = tokens;
    let mut c = Costs::new(h, Before::Nothing).await;
    let wanted = json!({"pay_group_id": group, "kind": "REGULAR"});
    let run = c.step("create", maker, "", Some(wanted)).await["id"].clone();
    let run: Uuid = run.as_str().unwrap().parse().unwrap();
    let p = format!("/{run}");
    let close = Some(json!({"attest": true}));
    c.step("close", maker, &format!("{p}/close-attendance"), close)
        .await;
    let pay = Some(json!({"wage_sources": itemized_pay(h, run).await}));
    c.step("upload pay", maker, &format!("{p}/wage-sources"), pay)
        .await;
    c.step("calculate", maker, &format!("{p}/calculate"), None)
        .await;
    c.answer_questions(maker, &p, "HOLD").await;
    let submitted = c.step("submit", maker, &format!("{p}/submit"), None).await;
    let approval =
        json!({"decision": "APPROVE", "expected_version": submitted["decision_version"]});
    c.step("approve", decider, &format!("{p}/decision"), Some(approval))
        .await;
    let (paid, held, people): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM payroll_overtime_settlements WHERE run_id=$1 AND due_won=30000), \
           (SELECT count(*) FROM payroll_run_exceptions e JOIN payroll_draft_lines l ON l.id=e.line_id \
            WHERE e.run_id=$1 AND jsonb_array_length(e.detail->'attendance_holds')=1 \
              AND e.detail#>>'{attendance_holds,0,employee_id}'=l.employee_id::text), \
           (SELECT count(*) FROM payroll_draft_lines WHERE run_id=$1)",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!((paid, held), (people * DAYS.len() as i64, people));
    c.steps
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn overtime_by_the_interval_costs_no_more_statements_for_more_intervals(pool: PgPool) {
    let (h, tokens, [small, large]) = company(pool, [FEW, MANY]).await;
    hour_over(&h).await;
    sql(&h, "ANALYZE".into()).await;
    let few = pay_by_the_interval(&h, &tokens, small).await;
    let many = pay_by_the_interval(&h, &tokens, large).await;
    assert_in_step(&few, &many, as_many_more_as_people);
}
