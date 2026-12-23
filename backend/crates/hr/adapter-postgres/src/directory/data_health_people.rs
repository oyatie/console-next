// SPDX-License-Identifier: LicenseRef-Proprietary
//! Everyone in the reader's directory with something missing, one row each, and the days the steps
//! that need it are due.
use std::collections::HashMap;

use console_platform_authz::{Feature, Principal};
use console_settings_domain::SettingKey;
use sqlx::{Postgres, QueryBuilder, Row, Transaction};
use time::Duration;

use super::data_health::push_scoped_cte;
use super::data_health_work::{PersonGaps, Steps};
use crate::authz::{Tier, hr_reach_in};
use crate::clock::today_kst;
use crate::directory::read_filters::{EmployeeListFilters, FacetGroup};
use crate::registration_void::facts::int_setting;
use crate::statutory::acquisitions_due;
use crate::{HrError, HrService};

impl HrService {
    /// `manages`: nationality, residence status, wage and contract facts are a record manager's.
    pub(super) async fn missing_details(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        principal: &Principal,
        filters: &EmployeeListFilters,
        manages: bool,
    ) -> Result<(Vec<PersonGaps>, Steps), HrError> {
        let today = today_kst();
        let org = principal.org_id;
        let notice = int_setting(tx, *org.as_uuid(), SettingKey::HrContractSoonDays).await?;
        let manages_sql = if manages { "TRUE" } else { "FALSE" };
        let mut query = QueryBuilder::<Postgres>::new("");
        push_scoped_cte(&mut query, filters, &[FacetGroup::Status]);
        query.push(format!(
            ", flagged AS ( \
               SELECT id, employee_number, name, live_status, register_gap, legal_entity_id, workplace_id, \
                      reg_missing || array_remove(ARRAY[ \
                        CASE WHEN NOT rrn_recorded AND id_type IS DISTINCT FROM 'NOT_ISSUED' THEN 'rrn_missing' END, \
                        CASE WHEN NOT is_placed THEN 'unplaced' END, \
                        CASE WHEN no_department THEN 'department_missing' END, \
                        CASE WHEN NOT bank_ok THEN 'bank_account_missing' END, \
                        CASE WHEN identity_gap THEN 'identity_review' END, \
                        CASE WHEN has_failed THEN 'failed_action' END, \
                        CASE WHEN nationality_gap AND {manages_sql} THEN 'nationality_missing' END, \
                        CASE WHEN residence_gap AND {manages_sql} THEN 'residence_missing' END, \
                        CASE WHEN contact_pending AND {manages_sql} THEN 'emergency_contact_pending' END \
                      ], NULL) AS categories, \
                      array_remove(ARRAY[ \
                        CASE WHEN employment_type IS NULL THEN 'employment_type_missing' END, \
                        CASE WHEN base_pay_won IS NULL AND {manages_sql} THEN 'contract_wage_missing' END \
                      ], NULL) AS step_fields, \
                      CASE WHEN {manages_sql} AND live_status <> 'PRE_HIRE' AND contract_end_date <= ",
        ));
        query.push_bind(today + Duration::days(notice));
        query.push(
            " THEN contract_end_date END AS contract_ends_on \
               FROM gaps WHERE live_status IN ('ACTIVE', 'ON_LEAVE', 'PRE_HIRE') \
             ) SELECT * FROM flagged \
             WHERE cardinality(categories) + cardinality(step_fields) > 0 OR contract_ends_on IS NOT NULL \
             ORDER BY employee_number NULLS LAST, id",
        );
        let people = query
            .build()
            .fetch_all(tx.as_mut())
            .await?
            .into_iter()
            .map(|row| {
                Ok(PersonGaps {
                    employee_id: row.try_get("id")?,
                    employee_number: row.try_get("employee_number")?,
                    name: row.try_get("name")?,
                    status: row.try_get("live_status")?,
                    legal_entity_id: row.try_get("legal_entity_id")?,
                    workplace_id: row.try_get("workplace_id")?,
                    register_gap: row.try_get("register_gap")?,
                    categories: row.try_get("categories")?,
                    step_fields: row.try_get("step_fields")?,
                    contract_ends_on: row.try_get("contract_ends_on")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        // The filing list is a record manager's; anyone else sees the gaps without its dates.
        let files = hr_reach_in(principal, Feature::EmployeeDirectoryManage, Tier::Branch).is_ok();
        let enrolments = if files {
            acquisitions_due(tx, principal).await?
        } else {
            HashMap::new()
        };
        let paydays = match &self.next_paydays {
            Some(port) => port.next_paydays(tx, org, principal.user_id, today).await?,
            None => Vec::new(),
        };
        let paydays = paydays
            .into_iter()
            .map(|payday| (payday.employee_id, payday))
            .collect();
        Ok((
            people,
            Steps {
                today,
                enrolments,
                paydays,
            },
        ))
    }
}
