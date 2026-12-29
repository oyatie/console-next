// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use console_kernel_core::KernelError;
use console_payroll_domain::employer_insurance::{AccidentAssessment, EmploymentAssessment};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EmployerInsuranceSource {
    pub legal_entity_id: Uuid,
    pub workplace_id: Uuid,
    pub assessment_month: String,
    pub evidence_ref: String,
    pub employment_stabilization: Option<EmploymentAssessment>,
    pub workers_compensation: Option<AccidentAssessment>,
}

impl EmployerInsuranceSource {
    pub(super) fn receipt(
        &self,
        placement: &(Option<Uuid>, Option<Uuid>),
        month: &str,
    ) -> Result<Value, LifecycleError> {
        if self.assessment_month != month
            || placement != &(Some(self.legal_entity_id), Some(self.workplace_id))
            || !(1..=200).contains(&self.evidence_ref.trim().chars().count())
            || (self.employment_stabilization.is_none() && self.workers_compensation.is_none())
        {
            return Err(LifecycleError::Validation("employer insurance requires a matching assessed month, legal entity, workplace and assessment evidence".into()));
        }
        let day = Date::parse(
            &format!("{month}-01"),
            time::macros::format_description!("[year]-[month]-[day]"),
        )
        .map_err(|_| LifecycleError::Validation("invalid insurance assessment month".into()))?;
        let employment = self
            .employment_stabilization
            .as_ref()
            .map(|item| item.premium(day))
            .transpose()
            .map_err(LifecycleError::Refused)?;
        let accident = self
            .workers_compensation
            .as_ref()
            .map(|item| item.premium(day))
            .transpose()
            .map_err(LifecycleError::Refused)?;
        Ok(
            json!({ "legal_entity_id":self.legal_entity_id,"workplace_id": self.workplace_id,
            "assessment_month":month, "evidence_ref":self.evidence_ref.trim(),
            "employment_stabilization":employment, "workers_compensation":accident }),
        )
    }
}

/// Serialize the single active monthly assessment of each person across payroll runs. Voiding a line releases it.
pub(super) async fn claim_month(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    employees: &[Uuid],
    month: &str,
) -> Result<(), LifecycleError> {
    sqlx::query(
        "UPDATE payroll_draft_lines SET employer_assessment_month=($3 || '-01')::date,
        employer_assessment_entity_id=legal_entity_id, employer_assessment_workplace_id=workplace_id
        WHERE run_id=$1 AND employee_id=ANY($2) AND calculation_status <> 'VOID'",
    )
    .bind(run)
    .bind(employees)
    .bind(month)
    .execute(tx.as_mut())
    .await
    .map_err(refused_claim)?;
    Ok(())
}

/// The run is locked, so nothing but another upload's claim on the same people stops one or holds it up.
fn refused_claim(err: sqlx::Error) -> LifecycleError {
    let refused = |message: &str, code| {
        LifecycleError::Refused(KernelError::conflict(message).with_code(code))
    };
    match err.as_database_error() {
        Some(e) if e.constraint() == Some("payroll_active_monthly_employer_assessment") => refused(
            "another active payroll line already carries this employee's employer assessment for this establishment and month",
            "payroll_assessment_claimed",
        ),
        // Each had people the other needed and the database ended this one, or the other is still
        // calculating its run when the wait for a lock ends.
        Some(e) if matches!(e.code().as_deref(), Some("40P01" | "55P03")) => refused(
            "another upload is recording some of the same people",
            "payroll_upload_in_progress",
        ),
        _ => err.into(),
    }
}

/// An employment placement can change after a source revision. Keep its receipt
/// and claim, and require an amended declaration before using those amounts again.
pub(super) fn for_calculation(source: Option<&Value>, matches_placement: bool) -> Option<Value> {
    let mut receipt = source?.get("employer_contributions")?.clone();
    if !matches_placement {
        receipt["requires_placement_review"] = json!(true);
        receipt["employment_stabilization"] = Value::Null;
        receipt["workers_compensation"] = Value::Null;
    }
    Some(receipt)
}
