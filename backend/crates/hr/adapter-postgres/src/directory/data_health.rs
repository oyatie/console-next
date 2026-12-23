// SPDX-License-Identifier: LicenseRef-Proprietary
//! People data-health aggregation endpoint (`GET /api/v1/hr/people/data-health`), reading via
//! `person_employees_current` with Cedar D1 visibility lowering. It names people as the directory
//! list does and projects no other personal value.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::Deserialize;
use serde::de::value::{Error as ValueError, StrDeserializer};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

use super::data_health_rights::mark_recordable;
pub use super::data_health_types::*;
use super::data_health_work::{Asked, MAX_PEOPLE};
pub use super::next_payday::{NextPayday, NextPaydayFuture, NextPaydayPort};
use crate::authz::{Tier, hr_reach_in};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::directory::read_filters::{EmployeeListFilters, EmployeeListQuery, FacetGroup};
use crate::directory::read_from::push_facets_from;
use crate::rrn::record::directory;
use crate::{HrError, HrService};

const DEFAULT_DRILLDOWN_LIMIT: i64 = 20;

const ALLOWED_CATEGORIES: [&str; 17] = [
    "birth",
    "job",
    "hire",
    "contractEnd",
    "sex",
    "address",
    "career",
    "rrn_missing",
    "unplaced",
    "department_missing",
    "bank_account_missing",
    "identity_review",
    "failed_action",
    "register_incomplete",
    "nationality_missing",
    "residence_missing",
    "emergency_contact_pending",
];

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

fn parse_steps(raw: Option<&str>) -> Result<BTreeSet<Step>, HrError> {
    raw.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map(|step| {
            Step::deserialize(StrDeserializer::<ValueError>::new(step))
                .map_err(|_| HrError::validation(format!("unknown data health step: {step}")))
        })
        .collect()
}

impl HrService {
    /// Return tenant-scoped, branch- and Cedar-visible people data-health aggregates, the missing
    /// details by the step they block, and `EmployeeDirectoryManage`-gated `latest_import`.
    pub async fn people_data_health(
        &self,
        principal: Principal,
        query: DataHealthQuery,
    ) -> Result<PeopleDataHealthResponse, HrError> {
        let category = query
            .category
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_owned);
        if let Some(cat) = category.as_deref()
            && !ALLOWED_CATEGORIES.contains(&cat)
        {
            return Err(HrError::validation(format!(
                "unknown data health category: {cat}"
            )));
        }
        let limit = usize::try_from(query.limit.unwrap_or(DEFAULT_DRILLDOWN_LIMIT))
            .unwrap_or(1)
            .clamp(1, MAX_PEOPLE);

        let reach = hr_reach_in(&principal, Feature::EmployeeDirectoryRead, Tier::Branch)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let (legal_entity, workplace) = (query.legal_entity_id, query.workplace_id);
        let asked_steps = parse_steps(query.steps.as_deref())?;
        let chosen = EmployeeListQuery {
            status: query.status,
            legal_entity_id: legal_entity,
            workplace_id: workplace,
            ids: query.employee_id.map(|id| id.to_string()),
            ..EmployeeListQuery::default()
        };
        let mut filters = EmployeeListFilters::from_query_for_reach(&chosen, reach)?;

        let hr = self.clone();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                filters
                    .load_visibility(tx, &principal, Feature::EmployeeDirectoryRead)
                    .await?;
                let manages = directory(tx, &principal).await?;

                // Batch Query 1: single-pass cohort + statutory + id + placement + bank + review + failed.
                let mut agg = QueryBuilder::<Postgres>::new("");
                push_scoped_cte(
                    &mut agg,
                    &filters,
                    &[FacetGroup::Status, FacetGroup::LegalEntity, FacetGroup::Workplace],
                );
                agg.push(
                    " SELECT \
                        count(*)::BIGINT AS total, \
                        count(*) FILTER (WHERE live_status = 'ACTIVE')::BIGINT AS active, \
                        count(*) FILTER (WHERE live_status = 'ON_LEAVE')::BIGINT AS on_leave, \
                        count(*) FILTER (WHERE live_status = 'PRE_HIRE')::BIGINT AS pre_hire, \
                        count(*) FILTER (WHERE NOT register_gap)::BIGINT AS reg_complete, \
                        count(*) FILTER (WHERE register_gap)::BIGINT AS reg_incomplete, \
                        count(*) FILTER (WHERE 'birth' = ANY(reg_missing))::BIGINT AS miss_birth, \
                        count(*) FILTER (WHERE 'job' = ANY(reg_missing))::BIGINT AS miss_job, \
                        count(*) FILTER (WHERE 'hire' = ANY(reg_missing))::BIGINT AS miss_hire, \
                        count(*) FILTER (WHERE 'contractEnd' = ANY(reg_missing))::BIGINT AS miss_contract_end, \
                        count(*) FILTER (WHERE 'sex' = ANY(reg_missing))::BIGINT AS miss_sex, \
                        count(*) FILTER (WHERE 'address' = ANY(reg_missing))::BIGINT AS miss_address, \
                        count(*) FILTER (WHERE 'career' = ANY(reg_missing))::BIGINT AS miss_career, \
                        count(*) FILTER (WHERE rrn_recorded)::BIGINT AS rrn_recorded, \
                        count(*) FILTER (WHERE id_type = 'NOT_ISSUED')::BIGINT AS not_issued, \
                        count(*) FILTER (WHERE NOT rrn_recorded AND id_type IS DISTINCT FROM 'NOT_ISSUED')::BIGINT AS id_missing, \
                        count(*) FILTER (WHERE id_type = 'RRN')::BIGINT AS id_rrn, \
                        count(*) FILTER (WHERE id_type = 'ARC')::BIGINT AS id_arc, \
                        count(*) FILTER (WHERE id_type = 'DOMESTIC_RESIDENCE')::BIGINT AS id_dom, \
                        count(*) FILTER (WHERE id_type IS NULL)::BIGINT AS id_unset, \
                        count(*) FILTER (WHERE is_placed)::BIGINT AS placed, \
                        count(*) FILTER (WHERE NOT is_placed)::BIGINT AS unplaced, \
                        count(*) FILTER (WHERE no_department)::BIGINT AS dept_missing, \
                        count(*) FILTER (WHERE bank_ok)::BIGINT AS bank_registered, \
                        count(*) FILTER (WHERE NOT bank_ok)::BIGINT AS bank_missing, \
                        count(*) FILTER (WHERE identity_gap)::BIGINT AS identity_review, \
                        count(*) FILTER (WHERE has_failed)::BIGINT AS failed_actions, \
                        count(*) FILTER (WHERE nationality_gap)::BIGINT AS nationality_missing, \
                        count(*) FILTER (WHERE residence_gap)::BIGINT AS residence_missing, \
                        count(*) FILTER (WHERE contact_pending)::BIGINT AS contacts_pending \
                      FROM gaps WHERE live_status IN ('ACTIVE', 'ON_LEAVE', 'PRE_HIRE')",
                );
                let row = agg.build().fetch_one(tx.as_mut()).await?;

                // Batch Query 2: one row per person with something missing, folded in memory.
                let (people, steps) = hr
                    .missing_details(tx, &principal, &filters, manages)
                    .await?;
                let asked = Asked {
                    legal_entity,
                    workplace,
                    steps: asked_steps,
                    checked: row.try_get("total")?,
                };
                let mut work = steps.work(&people, &asked);
                mark_recordable(tx, &principal, manages, &mut work.rows).await?;
                let mut drilldown: Vec<_> = people
                    .iter()
                    .filter(|person| person.is_at(legal_entity, workplace))
                    .filter(|person| match category.as_deref() {
                        None => !person.categories.is_empty(),
                        Some("register_incomplete") => person.register_gap,
                        Some(category) => person.categories.iter().any(|c| c == category),
                    })
                    .collect();
                drilldown.sort_by_key(|person| (Reverse(person.categories.len()), person.employee_id));
                drilldown.truncate(limit);
                let drilldown_items: Vec<_> = drilldown
                    .into_iter()
                    .map(|person| DataHealthDrilldownItem {
                        employee_id: person.employee_id,
                        employee_number: person.employee_number.clone(),
                        employment_status: person.status.clone(),
                        missing_categories: person.categories.clone(),
                    })
                    .collect();
                let subjects: BTreeSet<Uuid> = drilldown_items
                    .iter()
                    .map(|item| item.employee_id)
                    .chain(work.rows.iter().flat_map(|row| row.employee_ids.iter().copied()))
                    .collect();
                let subjects: Vec<Uuid> = subjects.into_iter().collect();

                // Batch Query 3: latest import summary gated by EmployeeDirectoryManage.
                let latest_import = if manages {
                    let imp = sqlx::query(
                        "SELECT id, status, candidate_rows, created_at, applied_at \
                         FROM data_import_runs \
                         WHERE org_id = $1 AND entity_type = 'employee_hr' \
                         ORDER BY created_at DESC LIMIT 1",
                    )
                    .bind(org_uuid)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    imp.map(|r| -> Result<LatestImportRunHealth, sqlx::Error> {
                        Ok(LatestImportRunHealth {
                            run_id: r.try_get("id")?,
                            status: r.try_get("status")?,
                            candidate_rows: r.try_get("candidate_rows")?,
                            created_at: r.try_get("created_at")?,
                            applied_at: r.try_get("applied_at")?,
                        })
                    })
                    .transpose()?
                } else {
                    None
                };

                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::List,
                    &subjects,
                    me,
                    json!({ "surface": "data_health" }),
                )?;
                let response = PeopleDataHealthResponse {
                    cohort: DataHealthCohort {
                        total: row.try_get("total")?,
                        active: row.try_get("active")?,
                        on_leave: row.try_get("on_leave")?,
                        pre_hire: row.try_get("pre_hire")?,
                    },
                    statutory_register: StatutoryRegisterHealth {
                        complete_count: row.try_get("reg_complete")?,
                        incomplete_count: row.try_get("reg_incomplete")?,
                        missing_by_category: RegisterCategoryMissing {
                            birth: row.try_get("miss_birth")?,
                            job: row.try_get("miss_job")?,
                            hire: row.try_get("miss_hire")?,
                            contract_end: row.try_get("miss_contract_end")?,
                            sex: row.try_get("miss_sex")?,
                            address: row.try_get("miss_address")?,
                            career: row.try_get("miss_career")?,
                        },
                    },
                    id_summary: IdHealthSummary {
                        rrn_recorded: row.try_get("rrn_recorded")?,
                        not_issued: row.try_get("not_issued")?,
                        missing: row.try_get("id_missing")?,
                        by_type: IdTypeBreakdown {
                            rrn: row.try_get("id_rrn")?,
                            arc: row.try_get("id_arc")?,
                            domestic_residence: row.try_get("id_dom")?,
                            not_issued: row.try_get("not_issued")?,
                            unset: row.try_get("id_unset")?,
                        },
                    },
                    placement_summary: PlacementHealthSummary {
                        placed: row.try_get("placed")?,
                        unplaced: row.try_get("unplaced")?,
                        department_missing: row.try_get("dept_missing")?,
                    },
                    bank_account: BankAccountHealth {
                        registered: row.try_get("bank_registered")?,
                        missing: row.try_get("bank_missing")?,
                    },
                    identity_review: IdentityReviewHealth {
                        needs_review: row.try_get("identity_review")?,
                    },
                    failed_actions: FailedActionsHealth {
                        count: row.try_get("failed_actions")?,
                    },
                    foreign_worker: manages
                        .then(|| -> Result<ForeignWorkerHealth, sqlx::Error> {
                            Ok(ForeignWorkerHealth {
                                nationality_missing: row.try_get("nationality_missing")?,
                                residence_missing: row.try_get("residence_missing")?,
                            })
                        })
                        .transpose()?,
                    emergency_contacts_pending: manages
                        .then(|| row.try_get("contacts_pending"))
                        .transpose()?,
                    drilldown_items,
                    work,
                    latest_import,
                };
                Ok((response, vec![event]))
            })
        })
        .await
    }
}
