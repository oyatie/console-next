// SPDX-License-Identifier: LicenseRef-Proprietary
//! The company whose runs `run_scale.rs` pays.

#[path = "../fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use super::cost::NO_AUTOVACUUM;
use super::harness::Harness;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// The days of September and October, which are closed for everyone.
pub const DAYS_CLOSED: usize = 61;

/// Two employers with a pay group each of so many people, everyone with an hour of overtime, two closed months and an account on file. Today is the last day of October.
// rls-arming: ok owner builds the company; every request runs as console_rt.
pub async fn company(pool: PgPool, people: [usize; 2]) -> (Harness, [String; 3], [Uuid; 2]) {
    let h = Harness::new(pool, "run-scale").await;
    sql(&h, NO_AUTOVACUUM.into()).await;
    let (maker, decider) = (h.user("maker").await, h.user("decider").await);
    let clerk = h.user("clerk").await;
    for user in [maker, decider] {
        pay_view::grant_pay_levels(&h.pool, h.org, user, &["view", "edit", "export"]).await;
        pay_view::grant_bank_levels(&h.pool, h.org, user, &["view", "export"]).await;
        person_fixtures::bind_user_to_distinct_person(&h.pool, user).await;
    }
    let groups = [Uuid::new_v4(), Uuid::new_v4()];
    let (org, by) = (h.org.as_uuid(), maker.as_uuid());
    sql(
        &h,
        format!("UPDATE tenant_phase SET phase='OPERATING' WHERE org_id='{org}'"),
    )
    .await;
    for (group, people) in groups.into_iter().zip(people) {
        sql(&h, format!(
            "INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ('{org}','{group}',true,'MIGRATION'); \
             INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ('{org}','{group}','{group}',true,'MIGRATION'); \
             INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) \
               VALUES ('{org}','{group}','{group}',left('{group}',8),'{{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}}', \
                 '{{\"start_day\":\"FIRST\",\"month_offset\":0}}','{{\"start_day\":16,\"month_offset\":-1}}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']); \
             CREATE TABLE added AS SELECT gen_random_uuid() AS id, gen_random_uuid() AS person, n FROM generate_series(1,{people}) n; \
             INSERT INTO employees (birth_date, org_id,id,company,name,employee_number,employment_status,hire_date,hire_on,source_filename,source_sheet,source_row,source_key) \
               SELECT DATE '1990-01-01', '{org}',id,'Synthetic Co.','Person '||n,'{group}-'||n,'ACTIVE','2020-01-02','2020-01-02','seed.xlsx','S1',n,id::text FROM added; \
             INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
               SELECT '{org}',id,'{group}','{group}','2020-01-02','MIGRATION',gen_random_uuid() FROM added; \
             INSERT INTO persons (id,org_id) SELECT person,'{org}' FROM added; \
             INSERT INTO employee_person_bindings (org_id,employee_id,person_id,actor_id,payload_digest) \
               SELECT '{org}',id,person,'{by}',decode(repeat('07',32),'hex') FROM added; \
             INSERT INTO users (display_name,roles,org_id,is_active,employee_id,person_id) SELECT 'Person '||n,ARRAY['MEMBER'],'{org}',true,id,person FROM added; \
             DROP TABLE added;"
        )).await;
        pay_view::grant_pay_levels_in(&h.pool, h.org, clerk, group, &["view"]).await;
    }
    // The clerk's rights end at the workplaces, which have their employers' ids here.
    sql(&h, format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         UPDATE access_grants SET scope_kind='WORKPLACE', workplace_id=legal_entity_id, legal_entity_id=NULL WHERE account_id='{}'; COMMIT;",
        clerk.as_uuid()
    )).await;
    // The migrations filled it: every database knows its size, or each audit entry seems to cost more later.
    sql(&h, "ANALYZE realtime_topic_map".into()).await;
    closed_months(&h, "2026-09-01", "2026-10-01").await;
    sql(
        &h,
        "CREATE OR REPLACE FUNCTION entity_today() RETURNS DATE LANGUAGE sql STABLE PARALLEL SAFE AS $$ SELECT DATE '2026-10-31' $$".into(),
    )
    .await;
    let everyone: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM employees WHERE org_id = $1")
        .bind(org)
        .fetch_all(&h.pool)
        .await
        .unwrap();
    for person in everyone {
        h.account_on_file(person, maker, true).await;
    }
    let tokens = [
        h.token(maker).await,
        h.token(decider).await,
        h.token(clerk).await,
    ];
    (h, tokens, groups)
}

/// Closes the attendance of the months from `first` to `last`, in which everyone worked every day.
async fn closed_months(h: &Harness, first: &str, last: &str) {
    sql(h, format!(
        "WITH locked AS ( \
           INSERT INTO period_locks (org_id,domain,period_start,period_end,reason,locked_by) \
             SELECT u.org_id,'payroll',m,(m + interval '1 month')::date - 1,'attendance close',u.id \
             FROM generate_series(date '{first}', '{last}', '1 month') m, (SELECT * FROM users WHERE org_id = '{}' LIMIT 1) u \
             RETURNING *), \
         closed AS ( \
           INSERT INTO attendance_month_closes (org_id,month,branch_id,checks,attested_by,period_lock_id) \
             SELECT org_id,period_start,NULL,'{{}}',locked_by,id FROM locked RETURNING *), \
         held AS ( \
           INSERT INTO attendance_close_snapshots (org_id,close_id,month,generation,rule_version,backfill,taken_by) \
             SELECT org_id,id,month,1,'ATTENDANCE_RECOGNITION_V2',false,attested_by FROM closed RETURNING *) \
         INSERT INTO attendance_close_snapshot_days (org_id,snapshot_id,employee_id,work_date,day_kind,scheduled_minutes,plain,night,overtime, \
             overtime_night,holiday,holiday_night,holiday_overtime,holiday_overtime_night,late_minutes,early_minutes,away_minutes,excess_open_minutes) \
           SELECT s.org_id,s.id,e.id,s.month + d,'WORK',480,480,0,CASE WHEN s.month + d = '2026-10-06' THEN 60 ELSE 0 END,0,0,0,0,0,0,0,0,0 \
           FROM held s JOIN employees e ON e.org_id = s.org_id CROSS JOIN generate_series(0,30) d \
           WHERE s.month + d < s.month + interval '1 month'",
        h.org.as_uuid()
    )).await;
}

/// Opens the attendance of October again and closes it as it was: each run closed until then reads it again.
pub async fn close_again(h: &Harness) {
    sql(h, "CREATE TEMP TABLE again AS SELECT * FROM attendance_close_snapshots WHERE month='2026-10-01' AND superseded_at IS NULL; \
        UPDATE attendance_close_snapshots s SET superseded_at=now() FROM again WHERE s.id=again.id; \
        INSERT INTO attendance_close_snapshots (org_id,close_id,month,generation,rule_version,backfill,taken_by) \
          SELECT org_id,close_id,month,generation + 1,rule_version,backfill,taken_by FROM again; \
        INSERT INTO attendance_close_snapshot_days SELECT (jsonb_populate_record(d, jsonb_build_object('snapshot_id',s.id))).* \
          FROM again JOIN attendance_close_snapshot_days d ON d.snapshot_id=again.id \
          JOIN attendance_close_snapshots s ON s.close_id=again.close_id AND s.superseded_at IS NULL; \
        DROP TABLE again;".into()).await;
}

/// The months [`two_years_behind`] adds.
pub const MONTHS_BEHIND: usize = 25;

/// Puts two years behind the group: everyone's closed attendance, and its people paid each month as
/// the one run there is paid the other group's, each from the closes of its own two months.
pub async fn two_years_behind(h: &Harness, group: Uuid) {
    closed_months(h, "2024-09-01", "2026-08-01").await;
    sql(h, format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         CREATE TEMP TABLE past ON COMMIT DROP AS \
           SELECT gen_random_uuid() AS id, m::date AS month, r.id AS paid FROM payroll_draft_runs r, generate_series(date '2024-09-01', '2026-09-01', '1 month') m; \
         INSERT INTO payroll_draft_runs SELECT (jsonb_populate_record(r, jsonb_build_object('id',p.id,'pay_group_id','{group}', \
             'source_label',p.id,'attribution_month',p.month,'period_start',p.month,'period_end',(p.month + interval '1 month')::date - 1, \
             'variable_period_start',(p.month - interval '1 month')::date + 15,'variable_period_end',p.month + 14))).* \
           FROM past p JOIN payroll_draft_runs r ON r.id = p.paid; \
         INSERT INTO payroll_draft_lines SELECT (jsonb_populate_record(l, jsonb_build_object('id',gen_random_uuid(),'run_id',p.id,'employee_id',e.id, \
             'legal_entity_id','{group}','workplace_id','{group}','employer_assessment_month',p.month, \
             'employer_assessment_entity_id','{group}','employer_assessment_workplace_id','{group}','attendance_snapshot_ids', \
             ARRAY(SELECT s.id FROM attendance_close_snapshots s WHERE s.superseded_at IS NULL \
               AND s.month IN (p.month, (p.month - interval '1 month')::date) ORDER BY s.month)))).* \
           FROM past p JOIN payroll_draft_lines l ON l.run_id = p.paid JOIN employees o ON o.id = l.employee_id \
           JOIN employees e ON e.employee_number = '{group}' || substr(o.employee_number, 37); \
         COMMIT;"
    )).await;
}

// rls-arming: ok owner builds and reads what the tests need around the requests.
pub async fn sql(h: &Harness, text: String) {
    sqlx::raw_sql(AssertSqlSafe(text))
        .execute(&h.pool)
        .await
        .unwrap();
}

/// Lets a trigger end a step as the time limit does, and [`everything`] be read.
pub async fn can_be_cut(h: &Harness) {
    sql(h, "CREATE FUNCTION cut() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
               RAISE query_canceled USING MESSAGE = 'canceling statement due to statement timeout'; END $$; \
             CREATE FUNCTION everything() RETURNS TABLE (held text, mark text) LANGUAGE plpgsql AS $$ BEGIN \
               FOR held IN SELECT c.relname FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'org_id' \
                   WHERE c.relkind = 'r' AND c.relnamespace = 'public'::regnamespace \
                     AND c.relname NOT IN ('command_outcomes', 'audit_events', 'resource_changes') LOOP \
                 EXECUTE format('SELECT md5(string_agg(t::text, chr(10) ORDER BY t::text)) FROM %I t', held) INTO mark; \
                 RETURN NEXT; END LOOP; END $$;".into()).await;
}

/// What every table of the companies holds, as one mark each.
// rls-arming: ok owner reads the tables themselves, to compare them.
pub async fn everything(h: &Harness) -> Vec<(String, Option<String>)> {
    sqlx::query_as("SELECT * FROM everything() ORDER BY 1")
        .fetch_all(&h.pool)
        .await
        .unwrap()
}
