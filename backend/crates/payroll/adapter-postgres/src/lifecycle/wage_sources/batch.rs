// SPDX-License-Identifier: LicenseRef-Proprietary
//! What an upload reads and writes for all its people at once.
use super::super::{LifecycleError, employer_source};
use super::WageSourceRow;
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

type Placement = (Option<Uuid>, Option<Uuid>);
type Line = (Placement, String, Option<String>);

pub(super) struct Stored {
    lines: HashMap<Uuid, Vec<Line>>,
    /// Each person's last source: revision, reference and figures.
    sources: HashMap<Uuid, (i32, String, serde_json::Value)>,
}

impl Stored {
    pub(super) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
        inputs: &[&WageSourceRow],
    ) -> Result<Self, LifecycleError> {
        let employees: Vec<Uuid> = inputs.iter().map(|input| input.employee_id).collect();
        let rows: Vec<(Uuid, _, _, String, _)> = sqlx::query_as(
            "SELECT l.employee_id,l.legal_entity_id,l.workplace_id,l.employee_display_name,e.employee_number
             FROM payroll_draft_lines l JOIN employees e ON (e.org_id,e.id)=(l.org_id,l.employee_id)
             WHERE l.run_id=$1 AND l.employee_id=ANY($2) AND l.calculation_status <> 'VOID'",
        )
        .bind(run_id)
        .bind(&employees)
        .fetch_all(tx.as_mut())
        .await?;
        let mut lines: HashMap<Uuid, Vec<Line>> = HashMap::new();
        for (employee, entity, workplace, name, number) in rows {
            let line = ((entity, workplace), name, number);
            lines.entry(employee).or_default().push(line);
        }
        let rows: Vec<(Uuid, i32, String, serde_json::Value)> = sqlx::query_as(
            "SELECT DISTINCT ON (employee_id) employee_id,revision,source_ref,figures FROM payroll_wage_sources
             WHERE run_id=$1 AND employee_id=ANY($2) ORDER BY employee_id,revision DESC",
        )
        .bind(run_id)
        .bind(&employees)
        .fetch_all(tx.as_mut())
        .await?;
        let sources = rows
            .into_iter()
            .map(|(employee, revision, reference, figures)| {
                (employee, (revision, reference, figures))
            })
            .collect();
        Ok(Self { lines, sources })
    }

    /// The person's one active line, if the employee number, where one is given, is theirs.
    pub(super) fn line(
        &self,
        employee: Uuid,
        number: Option<&str>,
    ) -> Option<(&Placement, &String)> {
        match self.lines.get(&employee)?.as_slice() {
            [(placement, name, stored)] if number.is_none() || number == stored.as_deref() => {
                Some((placement, name))
            }
            _ => None,
        }
    }

    pub(super) fn source(&self, employee: Uuid) -> Option<&(i32, String, serde_json::Value)> {
        self.sources.get(&employee)
    }
}

#[derive(serde::Serialize)]
pub(super) struct NewSource<'a> {
    pub employee_id: Uuid,
    pub revision: i32,
    pub source_ref: &'a str,
    pub figures: serde_json::Value,
    #[serde(skip)]
    pub insured: bool,
}

/// Stores the accepted sources and opens again the overtime reviews they were decided under.
pub(super) async fn write_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    verifier: Uuid,
    month: &str,
    sources: &[NewSource<'_>],
) -> Result<(), LifecycleError> {
    let insured: Vec<Uuid> = sources
        .iter()
        .filter(|source| source.insured)
        .map(|source| source.employee_id)
        .collect();
    employer_source::claim_month(tx, run_id, &insured, month).await?;
    sqlx::query(
        "INSERT INTO payroll_wage_sources
        (org_id,run_id,employee_id,revision,source_ref,figures,verified_by)
        SELECT r.org_id,r.id,n.employee_id,n.revision,n.source_ref,n.figures,$3 FROM payroll_draft_runs r
        CROSS JOIN jsonb_to_recordset($2) n(employee_id uuid,revision int,source_ref text,figures jsonb) WHERE r.id=$1",
    )
    .bind(run_id)
    .bind(sqlx::types::Json(sources))
    .bind(verifier)
    .execute(tx.as_mut())
    .await?;
    let employees: Vec<Uuid> = sources.iter().map(|source| source.employee_id).collect();
    sqlx::query("UPDATE payroll_run_exceptions SET status='OPEN',resolved_by=NULL,resolved_at=NULL,resolved_reason=NULL,
       updated_at=now() WHERE run_id=$1 AND employee_id=ANY($2) AND line_id IS NOT NULL AND kind='OVERTIME_ALLOWANCE' AND status IN ('CONFIRMED','HELD')")
      .bind(run_id).bind(&employees).execute(tx.as_mut()).await?;
    sqlx::query(
        "UPDATE payroll_draft_lines SET gross_pay_source_present=true,
        nts_tax_row_status='VERIFIED_SOURCE_ROW', updated_at=now()
        WHERE run_id=$1 AND employee_id=ANY($2) AND calculation_status <> 'VOID'",
    )
    .bind(run_id)
    .bind(&employees)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
