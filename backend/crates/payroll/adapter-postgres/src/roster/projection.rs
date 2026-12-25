// SPDX-License-Identifier: LicenseRef-Proprietary
//! The live lines a close judges: as the register holds them once the refresh wrote them, or
//! as a read projects them from the refresh's own query, with no row lock and no write.
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::CLOSEABLE;

/// A live line as the close judges it. `id` is a line the register holds, the only kind a
/// fix-link may name.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct RosterLine {
    pub id: Option<Uuid>,
    pub employee_id: Option<Uuid>,
    /// Imported attendance rows or direct events.
    pub material: bool,
    pub company: String,
    pub name: String,
}

const LIVE_SQL: &str = "SELECT id, employee_id, \
     NOT (attendance_source_row_count = 0 AND attendance_event_count = 0) AS material, \
     employee_company AS company, employee_display_name AS name \
     FROM payroll_draft_lines WHERE run_id = $1 AND calculation_status <> 'VOID'";

/// What the refresh leaves live, placed as it places them: a defined roster's members, each
/// by source key (a saved line, VOID or not, is taken up again), else the lines as they stand.
const PROJECTED_SQL: &str = concat!(
    roster_ctes!(""),
    r#"), live AS (
    SELECT x.id, $1::uuid AS org_id, $2::uuid AS run_id, em.employee_id, x.legal_entity_id,
           COALESCE(x.employee_company, 'UNKNOWN_COMPANY') AS employee_company,
           em.employee_display_name, em.attendance_source_row_count <> 0 AS material
    FROM employee_metrics em
    LEFT JOIN LATERAL (
        -- In the key's order it can only be read by the key ("=" would leave no order to ask for): where the
        -- statistics expect one line, the whole run was read again for each employee.
        SELECT * FROM payroll_draft_lines o
        WHERE o.org_id = $1 AND o.run_id = $2
          AND o.employee_source_key BETWEEN em.employee_source_key AND em.employee_source_key
        ORDER BY o.employee_source_key LIMIT 1
    ) x ON TRUE
    WHERE em.employee_id IN (SELECT employee_id FROM members)
    UNION ALL
    SELECT x.id, x.org_id, x.run_id, x.employee_id, x.legal_entity_id, x.employee_company,
           x.employee_display_name, NOT (x.attendance_source_row_count = 0 AND x.attendance_event_count = 0)
    FROM payroll_draft_lines x CROSS JOIN scope s
    WHERE x.org_id = $1 AND x.run_id = $2 AND x.calculation_status <> 'VOID' AND NOT s.roster_defined
)
SELECT l.id, l.employee_id, l.material, COALESCE(p.company, l.employee_company) AS company,
       l.employee_display_name AS name
FROM live l LEFT JOIN LATERAL ("#,
    placement_rows!("(SELECT l.*)"),
    r#") p ON l.id IS NOT NULL"#
);

/// The run's live lines as the register holds them.
pub(crate) async fn live_lines_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<RosterLine>, sqlx::Error> {
    sqlx::query_as(LIVE_SQL)
        .bind(run_id)
        .fetch_all(tx.as_mut())
        .await
}

/// The live lines the refresh would leave an open run, without writing them; a run past its
/// close keeps the lines it has.
pub(crate) async fn projected_lines_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<RosterLine>, sqlx::Error> {
    let run: Option<(Uuid, Date, Date, String)> = sqlx::query_as(
        "SELECT org_id, period_start, period_end, status FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    match run {
        Some((org, start, end, status)) if CLOSEABLE.contains(&status.as_str()) => {
            sqlx::query_as(PROJECTED_SQL)
                .bind(org)
                .bind(run_id)
                .bind(start)
                .bind(end)
                .fetch_all(tx.as_mut())
                .await
        }
        _ => live_lines_in_tx(tx, run_id).await,
    }
}
