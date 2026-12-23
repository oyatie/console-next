// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a register read costs: a department reader pays for the history of the people on the
//! lines, never the whole company's, and a site reader for no history at all.
use console_kernel_core::OrgId;
use console_platform_db::{DbError, with_org_conn};
use serde_json::{Value, json};
use sqlx::PgPool;

use super::world::{World, world};

const PEOPLE: u64 = 3_000;
const LINES: u64 = 200;
/// Hired, then promoted: neither ends a department.
const EVENTS: u64 = 2;
const RUNS: u64 = 12;

/// A company of `PEOPLE` in equal thirds by department, and `RUNS` monthly runs that each pay
/// `LINES` people of the first department and as many of the second.
async fn seeded(pool: PgPool) -> World {
    let w = world(pool).await;
    let (org, entity, run) = (w.h.org.as_uuid(), w.entity, w.run);
    let ([a, b, c], [here, there]) = (w.units, w.sites);
    w.seed(format!(
        "CREATE TEMP TABLE seeded ON COMMIT DROP AS SELECT gen_random_uuid() AS id, n, n%3 AS team, \
           (ARRAY['{a}','{b}','{c}']::uuid[])[n%3+1] AS unit, \
           (ARRAY['{here}','{here}','{there}']::uuid[])[n%3+1] AS site FROM generate_series(1,{PEOPLE}) n; \
         INSERT INTO employees (id,org_id,company,name,org_unit_id,employment_status,hire_date,hire_on,source_filename, \
           source_sheet,source_row,source_key) SELECT id,'{org}','Synthetic Co.','Person '||n,unit,'ACTIVE','2020-01-02', \
           '2020-01-02','seed.xlsx','S1',n,id::text FROM seeded; \
         INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
           SELECT '{org}',id,'{entity}',site,'2020-01-02','MIGRATION',gen_random_uuid() FROM seeded; \
         INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,to_status,from_org_unit_id,to_org_unit_id, \
           effective_date,comment,created_by) \
           SELECT '{org}',id,kind,'ACTIVE',CASE kind WHEN 'PROMOTE' THEN unit END,CASE kind WHEN 'ONBOARD' THEN unit END, \
             day,'seed',(SELECT id FROM users WHERE org_id='{org}' LIMIT 1) \
           FROM seeded, (VALUES ('ONBOARD','2020-01-02'),('PROMOTE','2021-03-01')) event(kind,day); \
         INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end, \
           variable_period_start,variable_period_end,source_label,status,created_by) \
           SELECT org_id,pay_group_id,kind,attribution_month-make_interval(months=>n),pay_date-make_interval(months=>n), \
             period_start-make_interval(months=>n),period_end-make_interval(months=>n), \
             variable_period_start-make_interval(months=>n),variable_period_end-make_interval(months=>n), \
             source_label||n,status,created_by FROM payroll_draft_runs, generate_series(1,{RUNS}-1) n WHERE id='{run}'; \
         INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name, \
           employee_company,gross_pay_source_present,net_pay_source_present,bank_account_registered,nts_tax_row_status, \
           calculation_status,legal_entity_id,workplace_id,org_unit_id) \
           SELECT '{org}',r.id,p.id,p.id::text,'Person '||p.n,'Synthetic Co.',true,true,false,'VERIFIED_SOURCE_ROW', \
             'READY_FOR_REVIEW','{entity}',p.site,p.unit FROM payroll_draft_runs r, seeded p \
           WHERE p.team<2 AND p.n<={LINES}*3"
    ))
    .await;
    sqlx::raw_sql("ANALYZE").execute(&w.h.pool).await.unwrap();
    w
}

/// Department history rows read by `sql` as the application role under `grants`.
async fn history_rows(w: &World, sql: &str, grants: Value) -> u64 {
    fn read(node: &Value) -> u64 {
        let count = |key: &str| node[key].as_f64().unwrap_or(0.0);
        let own = match node["Relation Name"].as_str() {
            Some("employee_lifecycle_events" | "employment_revisions") => {
                ((count("Actual Rows") + count("Rows Removed by Filter")) * count("Actual Loops"))
                    .round() as u64
            }
            _ => 0,
        };
        own + node["Plans"]
            .as_array()
            .into_iter()
            .flatten()
            .map(read)
            .sum::<u64>()
    }
    let statement = format!("EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) {sql}");
    let (run, runtime) = (
        w.run,
        console_platform_test_support::runtime_role_pool(&w.h.pool).await,
    );
    let plan: Value =
        with_org_conn::<_, _, DbError>(&runtime, OrgId::from_uuid(*w.h.org.as_uuid()), move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(statement))
                    .bind(run)
                    .bind(sqlx::types::Json(grants))
                    .fetch_one(tx.as_mut())
                    .await?)
            })
        })
        .await
        .unwrap();
    read(&plan[0]["Plan"])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_reads_the_history_of_the_people_on_its_lines_only(pool: PgPool) {
    let w = seeded(pool).await;
    let one_run = "SELECT count(*) FROM payroll_register_lines($1,$2)";
    // The run list asks each run whether it has a line for the reader.
    let run_list = "SELECT count(*) FROM payroll_draft_runs r \
                    WHERE $1::uuid IS NOT NULL AND EXISTS (SELECT 1 FROM payroll_register_lines(r.id,$2) p \
                      WHERE p.org_id=r.org_id AND p.run_id=r.id)";
    let department = json!({"workplaces": [], "departments": {w.units[0].to_string(): w.sites[0]}});
    let read = history_rows(&w, one_run, department.clone()).await;
    assert!(
        (LINES..=LINES * EVENTS).contains(&read),
        "one run of {LINES} department lines read {read} history rows of {}",
        PEOPLE * EVENTS
    );
    let read = history_rows(&w, run_list, department).await;
    assert!(
        (RUNS..=RUNS * EVENTS).contains(&read),
        "a list of {RUNS} runs read {read} history rows"
    );
    let site = json!({"workplaces": [w.sites[0]], "departments": {}});
    for sql in [one_run, run_list] {
        assert_eq!(history_rows(&w, sql, site.clone()).await, 0, "{sql}");
    }
}
