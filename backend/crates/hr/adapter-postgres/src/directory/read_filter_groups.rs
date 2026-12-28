// SPDX-License-Identifier: LicenseRef-Proprietary
use super::read_as_of;
use super::read_filters::{EmployeeListFilters, FacetGroup};
use crate::authz::push_subtree;
use sqlx::{Postgres, QueryBuilder};
use time::Date;

/// Employee is currently within an active, unconfirmed probation window.
pub(crate) const IN_PROBATION: &str = "(p.probation_end_date IS NOT NULL AND p.probation_confirmed_at IS NULL AND p.probation_end_date >= entity_today())";

/// Employee has no recorded statutory register address.
pub(crate) const ADDRESS_MISSING: &str = "(NOT EXISTS (SELECT 1 FROM employee_register_facts rf WHERE rf.org_id = e.org_id AND rf.employee_id = e.id AND rf.address_id IS NOT NULL))";

/// The person's org unit id as text; an older placement holds it where the name belongs.
pub(crate) fn unit_of(as_of: Option<Date>) -> &'static str {
    match as_of {
        Some(_) => "COALESCE(ao.org_unit_id::text, ao.org_unit)",
        None => "COALESCE(e.org_unit_id::text, e.org_unit)",
    }
}

impl EmployeeListFilters {
    /// One facet group's filters as a boolean expression (`TRUE` when none
    /// is set), so the facets can count each group without its own filter
    /// in one scan.
    pub(crate) fn push_group(&self, group: FacetGroup, builder: &mut QueryBuilder<Postgres>) {
        let mut terms = 0;
        let mut and = |builder: &mut QueryBuilder<Postgres>, sql: &str| {
            builder.push(if terms == 0 { "(" } else { " AND " });
            builder.push(sql);
            terms += 1;
        };
        match group {
            FacetGroup::Status => {
                if !self.statuses.is_empty() {
                    and(builder, "");
                    read_as_of::push_status_expr(builder, self.as_of);
                    builder.push(" = ANY(");
                    builder.push_bind(self.statuses.clone());
                    builder.push(")");
                }
            }
            FacetGroup::LegalEntity => {
                if let Some(legal_entity_id) = self.legal_entity_id {
                    and(builder, "ea.legal_entity_id = ");
                    builder.push_bind(legal_entity_id);
                }
            }
            FacetGroup::Workplace => {
                if let Some(workplace_id) = self.workplace_id {
                    and(builder, "ea.workplace_id = ");
                    builder.push_bind(workplace_id);
                }
            }
            FacetGroup::OrgUnit => {
                if let Some(org_unit_id) = self.org_unit_id {
                    and(builder, unit_of(self.as_of));
                    if self.include_sub_units {
                        builder.push(" IN (SELECT unit::text FROM ");
                        push_subtree(builder, &[org_unit_id]);
                        builder.push(" AS subtree(unit))");
                    } else {
                        builder.push(" = ").push_bind(org_unit_id);
                        builder.push("::text");
                    }
                }
            }
            FacetGroup::Review => {
                if let Some(required) = self.department_missing {
                    and(builder, "");
                    read_as_of::push_department_missing(builder, self.as_of);
                    builder.push(" = ");
                    builder.push_bind(required);
                }
                if let Some(required) = self.team_review_required {
                    and(
                        builder,
                        concat!(
                            "(",
                            crate::register_review_sql!(),
                            " OR ",
                            crate::identity_review_sql!(),
                            " OR p.employment_type IS NULL)"
                        ),
                    );
                    builder.push(" = ").push_bind(required);
                }
                if let Some(from) = self.contract_ending_on_or_after {
                    and(builder, "p.contract_end_date >= ");
                    builder.push_bind(from);
                }
                if let Some(required) = self.register_review_required {
                    and(builder, crate::register_review_sql!());
                    builder.push(" = ");
                    builder.push_bind(required);
                }
                if let Some(required) = self.home_branch_review_required {
                    and(builder, "(cp.employee_id IS NULL) = ");
                    builder.push_bind(required);
                }
                if let Some(required) = self.identity_review_required {
                    and(builder, crate::identity_review_sql!());
                    builder.push(" = ");
                    builder.push_bind(required);
                }
                if let Some(before) = self.contract_ending_before {
                    and(builder, "p.contract_end_date < ");
                    builder.push_bind(before);
                }
                if let Some(failed) = self.lifecycle_apply_failed {
                    and(builder, "(fe.id IS NOT NULL) = ");
                    builder.push_bind(failed);
                }
                if let Some(in_probation) = self.in_probation {
                    and(builder, "");
                    read_as_of::push_in_probation(builder, self.as_of);
                    builder.push(" = ");
                    builder.push_bind(in_probation);
                }
                if let Some(address_missing) = self.address_missing {
                    and(builder, ADDRESS_MISSING);
                    builder.push(" = ");
                    builder.push_bind(address_missing);
                }
            }
        }
        builder.push(if terms == 0 { "TRUE" } else { ")" });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::directory::read_filters::{EmployeeListQuery, counted_employees};
    use console_kernel_core::BranchScope;

    fn filters(query: serde_json::Value) -> EmployeeListFilters {
        let query: EmployeeListQuery = serde_json::from_value(query).unwrap();
        EmployeeListFilters::from_query(&query, &BranchScope::All).unwrap()
    }

    #[test]
    fn in_probation_pushes_profile_join_and_active_window_predicate() {
        for flag in [true, false] {
            let sql = counted_employees(
                "SELECT count(*)",
                &filters(serde_json::json!({ "in_probation": flag })),
            )
            .into_sql()
            .as_str()
            .to_owned();
            assert!(sql.contains("employee_employment_profiles p"), "{sql}");
            assert!(sql.contains(IN_PROBATION), "{sql}");
            assert!(sql.contains(&format!("{IN_PROBATION} = $")), "{sql}");
        }
    }

    #[test]
    fn address_missing_pushes_register_address_predicate_without_extra_joins() {
        for flag in [true, false] {
            let sql = counted_employees(
                "SELECT count(*)",
                &filters(serde_json::json!({ "address_missing": flag })),
            )
            .into_sql()
            .as_str()
            .to_owned();
            assert!(!sql.contains("JOIN"), "{sql}");
            assert!(sql.contains(ADDRESS_MISSING), "{sql}");
            assert!(sql.contains(&format!("{ADDRESS_MISSING} = $")), "{sql}");
        }
    }

    #[test]
    fn probation_and_address_filters_omit_absent_fields_and_roundtrip_when_set() {
        let absent = serde_json::to_value(EmployeeListQuery::default()).unwrap();
        assert!(absent.get("in_probation").is_none());
        assert!(absent.get("address_missing").is_none());
        let parsed: EmployeeListQuery = serde_json::from_value(serde_json::json!({
            "in_probation": true,
            "address_missing": false
        }))
        .unwrap();
        let encoded = serde_json::to_value(&parsed).unwrap();
        assert_eq!(encoded["in_probation"], true);
        assert_eq!(encoded["address_missing"], false);
        let group_filters = EmployeeListFilters::from_query(&parsed, &BranchScope::All).unwrap();
        let mut builder = QueryBuilder::<Postgres>::new("SELECT ");
        group_filters.push_group(FacetGroup::Review, &mut builder);
        let review_sql = builder.into_sql().as_str().to_owned();
        assert!(review_sql.contains(IN_PROBATION), "{review_sql}");
        assert!(review_sql.contains(ADDRESS_MISSING), "{review_sql}");
    }
}
