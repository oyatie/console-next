// SPDX-License-Identifier: LicenseRef-Proprietary
//! The labour contracts recorded without a wage: what a holder of the payroll right still has to set.
use console_hr_domain::contract::ContractKind;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::authz::{HrReach, hr_reach, people_in_reach};
use crate::clock::today_kst;
use crate::pay_right::pay_changeable;
use crate::{HrError, HrService};

pub struct ContractWithoutWage {
    pub contract_id: Uuid,
    pub employee_id: Uuid,
    pub name: String,
    pub created_at: OffsetDateTime,
    /// The reader keeps this person's staff record, so the contract itself is theirs to complete.
    pub keeps_record: bool,
}

impl HrService {
    /// The live contracts without a wage whose pay `principal` may set, oldest first. One is done as soon as
    /// its correction, or payroll's own wage record from its start on, states an amount.
    // shortcut: a payroll right for one place without the staff record right has no page to set a wage on,
    // so nothing is listed for it; list it once payroll's page takes a scoped right.
    pub async fn contracts_without_a_wage(
        &self,
        principal: Principal,
    ) -> Result<Vec<ContractWithoutWage>, HrError> {
        let Ok(pay) = hr_reach(&principal, Feature::PayrollRunManage) else {
            return Ok(Vec::new());
        };
        let records = hr_reach(&principal, Feature::EmployeeDirectoryManage).ok();
        let labour: Vec<&str> = (ContractKind::ALL.into_iter())
            .filter(|kind| kind.is_labour_contract())
            .map(ContractKind::as_str)
            .collect();
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let open: Vec<(Uuid, Uuid, String, OffsetDateTime)> = sqlx::query_as(
                    "SELECT c.id, c.employee_id, e.name, c.created_at \
                       FROM employee_contracts c \
                       JOIN person_employees_current e ON e.org_id = c.org_id AND e.id = c.employee_id \
                      WHERE c.org_id = $1 AND c.wage_won = 0 AND c.kind = ANY($2) \
                        AND (c.end_date IS NULL OR c.end_date >= $3) \
                        AND e.employment_status NOT IN ('EXITED', 'VOIDED') \
                        AND NOT EXISTS (SELECT 1 FROM employee_contracts later \
                                         WHERE later.org_id = c.org_id AND later.supersedes_id = c.id) \
                        AND NOT EXISTS (SELECT 1 FROM employee_contract_wages w \
                                         WHERE w.org_id = c.org_id AND w.employee_id = c.employee_id \
                                           AND w.effective_from >= c.start_date) \
                      ORDER BY c.created_at, c.id",
                )
                .bind(principal.org_id.as_uuid())
                .bind(&labour)
                .bind(today_kst())
                .fetch_all(tx.as_mut())
                .await?;
                if open.is_empty() {
                    return Ok(Vec::new());
                }
                let people: Vec<Uuid> = open.iter().map(|(_, person, ..)| *person).collect();
                let changeable = pay_changeable(tx, &principal, &people).await?;
                let kept = match &records {
                    Some(reach) => people_in_reach(tx, reach, &people).await?,
                    None => Vec::new(),
                };
                Ok(open
                    .into_iter()
                    .filter(|(_, person, ..)| {
                        changeable.contains(person) && (pay == HrReach::All || kept.contains(person))
                    })
                    .map(|(contract_id, employee_id, name, created_at)| ContractWithoutWage {
                        contract_id,
                        employee_id,
                        name,
                        created_at,
                        keeps_record: kept.contains(&employee_id),
                    })
                    .collect())
            })
        })
        .await
    }
}
