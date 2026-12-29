// SPDX-License-Identifier: LicenseRef-Proprietary
//! Everyone in the reader's directory with something missing, one row each, and the days the steps
//! that need it are due.
use std::collections::HashMap;

use console_platform_authz::{Feature, Principal};
use console_settings_domain::SettingKey;
use sqlx::{Postgres, QueryBuilder, Row, Transaction};
use time::Duration;
use uuid::Uuid;

use super::data_health_work::{PersonGaps, Steps};
use super::next_payday::NextPayday;
use crate::authz::{Tier, hr_reach_in};
use crate::bank_account::doubtful_pairs_in_tx;
use crate::clock::today_kst;
use crate::directory::read_filters::{EmployeeListFilters, FacetGroup};
use crate::directory::read_from::push_facets_from;
use crate::registration_void::facts::int_setting;
use crate::statutory::acquisitions_due;
use crate::{HrError, HrService};

/// `groups`: which of the reader's own choices narrow the cohort.
pub(super) fn push_scoped_cte(
    q: &mut QueryBuilder<Postgres>,
    filters: &EmployeeListFilters,
    groups: &[FacetGroup],
) {
    q.push(concat!(
        "WITH scoped AS ( \
           SELECT e.id, e.employee_number, e.name, ea.legal_entity_id, ea.workplace_id, \
                  p.employment_type, p.base_pay_won, p.contract_end_date, \
                  entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS live_status, \
                  e.id_type, ",
        crate::register_review_sql!(),
        " AS register_gap, ",
        crate::register_missing_fields_sql!(),
        " AS reg_missing, ",
        crate::identity_review_sql!(),
        " AS identity_gap, \
                  EXISTS (SELECT 1 FROM employee_rrn er WHERE er.org_id = e.org_id AND er.employee_id = e.id) AS rrn_recorded, \
                  (cp.employee_id IS NOT NULL) AS is_placed, \
                  (e.merged_into_employee_id IS NULL \
                    AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
                    AND (e.org_unit_id IS NULL OR e.org_unit_id NOT IN (SELECT department_unit_ids())) \
                    AND e.id NOT IN (SELECT supervised_without_department_employee_ids())) AS no_department, \
                  EXISTS (SELECT 1 FROM employee_bank_accounts b \
                    WHERE b.org_id = e.org_id AND b.employee_id = e.id) AS bank_ok, \
                  (SELECT epf.nationality FROM employee_personal_facts epf \
                    WHERE epf.org_id = e.org_id AND epf.employee_id = e.id) AS nationality, \
                  (SELECT epf.residence_status FROM employee_personal_facts epf \
                    WHERE epf.org_id = e.org_id AND epf.employee_id = e.id) AS residence_status, \
                  (fe.id IS NOT NULL) AS has_failed, \
                  EXISTS (SELECT 1 FROM employee_emergency_contacts c WHERE c.org_id = e.org_id \
                    AND c.employee_id = e.id AND c.voided_at IS NULL AND c.source = 'IMPORT' \
                    AND NOT c.contact_notified) AS contact_pending",
    ));
    push_facets_from(q, filters);
    for group in groups {
        q.push(" AND ");
        filters.push_group(*group, q);
    }
    // A foreign registration with no nationality; a foreign nationality with no residence status.
    q.push(
        "), gaps AS ( \
           SELECT scoped.*, \
                  (id_type IN ('ARC', 'DOMESTIC_RESIDENCE') AND nationality IS NULL) AS nationality_gap, \
                  (nationality IS NOT NULL AND nationality <> 'KR' AND residence_status IS NULL) AS residence_gap \
           FROM scoped)",
    );
}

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
        let doubtful = doubtful_pairs_in_tx(tx, *org.as_uuid()).await?;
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
                        CASE WHEN base_pay_won IS NULL AND {manages_sql} THEN 'contract_wage_missing' END, \
                        CASE WHEN EXISTS (SELECT 1 FROM employee_bank_accounts b \
                          WHERE b.employee_id = gaps.id \
                          AND b.bank_code || E'\\t' || b.bank_name = ANY(",
        ));
        query.push_bind(doubtful);
        query.push(") AND b.org_id = ");
        query.push_bind(*org.as_uuid());
        query.push(format!(
            ") THEN 'bank_account_check' END \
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
        let mut paydays = HashMap::<Uuid, Vec<NextPayday>>::new();
        if let Some(port) = &self.next_paydays {
            for payday in port.next_paydays(tx, org, principal.user_id, today).await? {
                paydays.entry(payday.employee_id).or_default().push(payday);
            }
        }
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
