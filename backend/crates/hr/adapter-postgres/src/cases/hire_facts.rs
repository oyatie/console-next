// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hire checklist entries observe the same facts as the existing onboarding read.
use crate::HrError;
use console_hr_domain::checklist::ItemState;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(super) async fn observe_many(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
) -> Result<(), HrError> {
    // Empty intake facts cannot complete an observed item; preserve the shared derivation otherwise.
    // The fences keep each case a lookup by key: a transaction that has just opened thousands has no statistics.
    // shortcut: populated checklists still load per employee, batch those reads when intake supplies facts at scale.
    let employees: Vec<(Uuid, Uuid)> = sqlx::query_as("SELECT c.id,c.employee_id FROM lifecycle_cases c \
        LEFT JOIN LATERAL (SELECT e.id,e.id_type,e.birth_date FROM person_employees_current e \
          WHERE e.org_id=c.org_id AND e.id=c.employee_id OFFSET 0) e ON true \
        LEFT JOIN employee_employment_profiles p ON p.org_id=c.org_id AND p.employee_id=c.employee_id \
        WHERE c.org_id=$1 AND c.id=ANY($2) AND c.kind='HIRE' AND c.state='OPEN' \
        AND (e.id IS NULL OR e.id_type IS NOT NULL OR e.birth_date IS NOT NULL OR p.pay_unit IS NOT NULL \
            OR EXISTS(SELECT 1 FROM employee_contracts k WHERE k.org_id=c.org_id AND k.employee_id=c.employee_id)) \
        AND EXISTS(SELECT 1 FROM lifecycle_case_items i JOIN case_template_items t ON t.template_key=c.template_key AND t.version=c.template_version AND t.item_key=i.item_key WHERE i.org_id=c.org_id AND i.case_id=c.id AND t.checklist_item IS NOT NULL AND i.status='OPEN' OFFSET 0)")
        .bind(org).bind(cases).fetch_all(tx.as_mut()).await?;
    for (case, employee) in employees {
        let mut observations = Vec::new();
        for (entry, reference) in crate::checklist::observed_checklist(tx, org, employee).await? {
            if entry.state != ItemState::Done || reference.is_none() {
                continue;
            }
            let key = serde_json::to_value(entry.item)
                .map_err(|error| HrError::internal(error.to_string()))?;
            observations.push(serde_json::json!({"key":key,"reference":reference}));
        }
        sqlx::query("UPDATE lifecycle_case_items i SET status='DONE_OBSERVED',observed_ref=r.reference,done_at=now(),version=i.version+1 \
      FROM jsonb_to_recordset($3) r(key text,reference jsonb),lifecycle_cases c,case_template_items t \
      WHERE i.org_id=$1 AND i.case_id=$2 AND c.org_id=i.org_id AND c.id=i.case_id AND t.template_key=c.template_key \
      AND t.version=c.template_version AND t.item_key=i.item_key AND t.checklist_item=r.key AND i.status='OPEN'")
        .bind(org).bind(case).bind(serde_json::Value::Array(observations)).execute(tx.as_mut()).await?;
    }
    Ok(())
}
