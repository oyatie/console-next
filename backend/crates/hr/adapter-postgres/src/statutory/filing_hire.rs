// SPDX-License-Identifier: LicenseRef-Proprietary
//! The corrected hire date in the filing reads (`directory/employment_start.rs`): an unreported
//! acquisition files under it; a reported one keeps its date and names the correction.

/// `filing_event_on!` for `$l`. [`SOURCES`] has resolved it once in `hire_follow` for every opening of a person whose
/// hire date was ever corrected; any other event files under its own date. Written out here instead, the rule came
/// nine times in one statement, and planning it took as long as a third of running it. `hire_days` is the same list as
/// one object: looked up in the list, one date of thousands corrected at once reads them all.
macro_rules! followed_on {
    ($l:literal) => {
        concat!(
            " (CASE WHEN ",
            $l,
            ".employee_id IN (SELECT employee_id FROM hire_corrected) \
             THEN COALESCE((SELECT days FROM hire_days)->>",
            $l,
            ".id::text,",
            $l,
            ".effective_date) ELSE ",
            $l,
            ".effective_date END) "
        )
    };
}

/// The openings `h` of the employment that `l` belongs to, the latest of which acquired its insurance.
macro_rules! openings {
    () => {
        concat!(
            " FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('ONBOARD','REHIRE','GROUP_TRANSFER') AND h.state='APPLIED' AND",
            followed_on!("h"),
            "::date<=l.placement_date::date AND (l.source_type<>'GROUP_TRANSFER' OR l.kind NOT IN ('LOSE','SEPARATION_CERTIFICATE') OR",
            followed_on!("h"),
            "::date<l.placement_date::date) AND NOT",
            crate::event_voided!("h")
        )
    };
}

pub(super) const ACQUIRED_ON: &str = concat!(
    "(SELECT max(",
    followed_on!("h"),
    "::date)::text",
    openings!(),
    ")"
);
/// Whether that acquisition was reported to the loss's insurer. The report to employment insurance also covers
/// accident insurance.
/// `OFFSET 0` is no leftover: with it the check stays with the one event it asks about. Without it, and without table
/// statistics (the day of a large import), the planner compares every report of the tenant with every other, for each loss.
pub(super) const ACQUISITION_FILED: &str = concat!(
    "(l.kind='LOSE' AND (SELECT receipts FROM presence) AND COALESCE((SELECT \
       EXISTS(SELECT 1 FROM insurance_filing_records r WHERE r.org_id=h.org_id AND r.event_id=h.id AND r.filing_kind='ACQUIRE' \
         AND (r.insurer=l.insurer OR (r.insurer='EI' AND l.insurer='IACI')) AND r.action='COMPLETE' AND NOT EXISTS(SELECT 1 FROM insurance_filing_records later \
           WHERE later.org_id=r.org_id AND later.event_id=r.event_id AND later.filing_kind=r.filing_kind \
             AND later.insurer=r.insurer AND later.version>r.version) OFFSET 0)",
    openings!(),
    " ORDER BY",
    followed_on!("h"),
    "::date DESC,h.created_at DESC LIMIT 1),false))"
);
/// The `hire_corrected`, `hire_follow`, `hire_days` and `sources` CTEs, the last one left open: lifecycle events and filing requests. An
/// unreported opening event files under the corrected hire date, placed where the employment first
/// worked (its assignment starts on the entered date). Only corrected people's opening events resolve
/// the date (`hire_follow`); kept out of `sources`, its per-event reads neither run nor weigh on the
/// planner's costs for the rest of the tenant's events.
pub(super) const SOURCES: &str = concat!(
    "hire_corrected AS MATERIALIZED (SELECT employee_id FROM employee_corrections WHERE org_id=(SELECT org_id FROM boundary) AND field='hire_date'), \
     hire_follow AS MATERIALIZED (SELECT l.id,",
    crate::filing_event_on!("l"),
    "AS on_date FROM employee_lifecycle_events l WHERE l.org_id=(SELECT org_id FROM boundary) AND l.event_type IN ('ONBOARD','REHIRE') \
       AND l.employee_id IN (SELECT employee_id FROM hire_corrected)), \
     hire_days AS MATERIALIZED (SELECT jsonb_object_agg(id,on_date) AS days FROM hire_follow), \
     sources AS (SELECT l.id,l.org_id,l.employee_id,l.event_type,l.state,COALESCE(f.on_date,l.effective_date) AS effective_date,l.created_at,l.from_org_unit_id,l.to_org_unit_id,l.to_workplace_id,l.from_status,NULL::text AS request_kind,NULL::uuid AS source_event_id,GREATEST(f.on_date,l.effective_date) AS placement_date,l.event_type AS source_type,l.id AS voidable_event_id \
       FROM employee_lifecycle_events l LEFT JOIN hire_follow f ON f.id=l.id WHERE l.org_id=(SELECT org_id FROM boundary) UNION ALL \
     SELECT r.id,r.org_id,r.employee_id,'STATUTORY_REQUEST',p.state,r.anchor_on::text,r.created_at,p.from_org_unit_id,p.to_org_unit_id,p.to_workplace_id,p.from_status,r.filing_kind,r.source_event_id,p.effective_date,p.event_type,r.source_event_id FROM insurance_filing_requests r JOIN employee_lifecycle_events p ON p.org_id=r.org_id AND p.id=r.source_event_id WHERE r.filing_kind<>'ACQUIRE_REQUESTED' AND r.org_id=(SELECT org_id FROM boundary)"
);
/// An exit that is reported and has no event yet, as one more of [`SOURCES`]: its case stands for the event to come.
pub(super) const REPORTED_EXITS: &str = " UNION ALL SELECT x.id,x.org_id,x.employee_id,'TERMINATE','SCHEDULED',x.effective_exit_date::text,x.created_at,NULL,NULL,NULL,NULL,NULL,NULL,x.effective_exit_date::text,'TERMINATE',NULL \
    FROM employee_exit_cases x WHERE x.org_id=(SELECT org_id FROM boundary) AND x.exit_lifecycle_event_id IS NULL";
/// An acquisition already reported under the entered date, for a hire date corrected since: the corrected date.
pub(super) const CORRECTED_HIRE: &str = concat!(
    "(SELECT",
    crate::current_hire_date!("ev"),
    "FROM employee_lifecycle_events ev WHERE ev.org_id=l.org_id AND ev.id=l.id AND l.kind='ACQUIRE' \
     AND l.employee_id IN (SELECT employee_id FROM hire_corrected) AND",
    crate::hire_date_corrected!("ev"),
    "AND",
    crate::acquisition_filed!("ev"),
    ") AS corrected_hire_date,"
);

/// Which of a source's filings are listed: in force, not voided, and with a day to count from.
pub(super) const WHERE: &str = concat!(
    " WHERE l.state IN ('APPLIED','SCHEDULED') AND x.voided_at IS NULL \
   AND (rule.in_time OR (kind.k='ACQUIRE' AND",
    crate::acquisition_requested!("l", "agency.insurer"),
    ")) \
   AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
     WHERE v.org_id = l.org_id AND v.voids_event_id IS NOT NULL AND v.voids_event_id = l.voidable_event_id AND v.state = 'APPLIED') \
   AND NOT (kind.k='ACQUIRE' AND",
    crate::hire_day_unrecorded!("l", "x.hire_date", "agency.insurer"),
    "AND NOT",
    crate::acquisition_requested!("l", "agency.insurer"),
    ")"
);

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::ACQUISITION_FILED;
    use serde_json::Value;
    use sqlx::PgPool;
    use uuid::Uuid;

    /// The reports that the plan's reads returned, over all repetitions.
    fn reports_read(node: &Value) -> f64 {
        let own = if node["Relation Name"] == "insurance_filing_records" {
            node["Actual Rows"].as_f64().unwrap() * node["Actual Loops"].as_f64().unwrap()
        } else {
            0.0
        };
        let children = node["Plans"].as_array().into_iter().flatten();
        own + children.map(reports_read).sum::<f64>()
    }

    #[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
    async fn a_loss_reads_only_the_reports_of_its_own_hire_before_there_are_statistics(
        pool: PgPool,
    ) {
        // The planner may find the good plan by itself; at 300 hires it did not.
        assert!(ACQUISITION_FILED.contains("OFFSET 0"), "keep the fence");
        let org = Uuid::new_v4();
        let mut tx = pool.begin().await.unwrap();
        // Only hires and their reports matter here, so the rows they would hang from are left out.
        sqlx::query("SET LOCAL session_replication_role=replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "WITH hired AS (INSERT INTO employee_lifecycle_events(org_id,employee_id,event_type,to_status,effective_date,comment,created_by) \
               SELECT $1,gen_random_uuid(),'ONBOARD','ACTIVE','2026-01-02','Synthetic hire',gen_random_uuid() FROM generate_series(1,300) RETURNING id) \
             INSERT INTO insurance_filing_records(org_id,event_id,filing_kind,insurer,version,action,completed_on,actor,idempotency_key,request_hash) \
             SELECT $1,id,'ACQUIRE',insurer,1,'COMPLETE','2026-01-05',gen_random_uuid(),id||insurer,repeat('0',64) \
             FROM hired CROSS JOIN unnest(ARRAY['NPS','NHIS','EI']) insurer",
        )
        .bind(org)
        .execute(&mut *tx)
        .await
        .unwrap();
        let analysed: bool = sqlx::query_scalar(
            "SELECT reltuples>=0 FROM pg_class WHERE oid='insurance_filing_records'::regclass",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(!analysed, "the test needs a table without statistics");
        // As the application reads: the row rules of its role take part in the plan.
        sqlx::query(
            "SELECT set_config('role','console_rt',true),set_config('app.current_org',$1,true)",
        )
        .bind(org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
        let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, FORMAT JSON) WITH presence AS MATERIALIZED (SELECT EXISTS(SELECT 1 FROM insurance_filing_records WHERE org_id=$1) AS receipts), \
               hire_corrected AS MATERIALIZED (SELECT employee_id FROM employee_corrections WHERE org_id=$1 AND field='hire_date'), \
               hire_days AS MATERIALIZED (SELECT NULL::jsonb AS days) \
             SELECT l.employee_id FROM (SELECT hire.org_id,hire.employee_id,'2026-12-31' AS placement_date,'EXIT' AS source_type,'LOSE' AS kind,agency.insurer \
               FROM (SELECT * FROM employee_lifecycle_events WHERE org_id=$1 LIMIT 5) hire CROSS JOIN unnest(ARRAY['EI','IACI']) agency(insurer)) l \
             WHERE {ACQUISITION_FILED}",
        )))
        .bind(org)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let plan = &plan[0]["Plan"];
        assert_eq!(plan["Actual Rows"].as_f64(), Some(10.0), "all are reported");
        let read = reports_read(plan);
        assert!(read <= 50.0, "ten losses read {read} reports");
    }
}
