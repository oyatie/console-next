// SPDX-License-Identifier: LicenseRef-Proprietary
//! Directory follow-ups use the directory's own predicates and Cedar reach.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSource, ActionInboxSourceItem, ActionInboxSourcePage,
    ActionInboxSourceQuery,
};
use console_hr_adapter_postgres::authz::{Tier, hr_reach, hr_reach_in};
use console_hr_adapter_postgres::directory::read_filters::{
    EmployeeListFilters, EmployeeListQuery, counted_without_person,
};
use console_kernel_core::{KernelError, Resolved};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

/// A stay is extended before its last day; the task stands this many days ahead of it.
const RESIDENCE_SOON_DAYS: i64 = 60;

type Row = (Uuid, String, OffsetDateTime, Option<OffsetDateTime>, i64);

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    source: ActionInboxSource,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let contract = source == ActionInboxSource::HrContract;
    let residence = source == ActionInboxSource::HrResidence;
    let reach = if contract || residence {
        hr_reach(principal, Feature::EmployeeDirectoryManage)
    } else {
        hr_reach_in(principal, Feature::EmployeeDirectoryRead, Tier::Tenant)
    };
    let Ok(reach) = reach else {
        return Ok(super::super::empty_source_page());
    };
    let org = principal.org_id;
    let scope = principal.branch_scope.clone();
    let (namespace, kind) = match source {
        ActionInboxSource::HrIdentity => ("hr_identity", "identity_review"),
        ActionInboxSource::HrUnplaced => ("hr_unplaced", "unplaced"),
        ActionInboxSource::HrResidence => ("hr_residence", "residence_ending"),
        _ => ("hr_contract", "contract_renewal"),
    };
    let zone = UtcOffset::from_hms(9, 0, 0).unwrap_or(UtcOffset::UTC);
    let today = query.now.to_offset(zone).date();
    with_org_conn::<_, _, console_hr_adapter_postgres::HrError>(pool, org, move |tx| {
        Box::pin(async move {
            let mut input = EmployeeListQuery {
                status: Some(
                    if contract {
                        "ACTIVE,ON_LEAVE"
                    } else if residence || source == ActionInboxSource::HrUnplaced {
                        "ACTIVE,ON_LEAVE,UNKNOWN,PRE_HIRE"
                    } else {
                        "ACTIVE,ON_LEAVE,UNKNOWN"
                    }
                    .into(),
                ),
                ..Default::default()
            };
            match source {
                ActionInboxSource::HrIdentity => input.identity_review_required = Some(true),
                ActionInboxSource::HrUnplaced => input.home_branch_review_required = Some(true),
                ActionInboxSource::HrResidence => {}
                _ => {
                    let settings = resolve_in_tx(
                        tx.as_mut(),
                        org,
                        &[SettingKey::HrContractSoonDays],
                        None,
                        query.now,
                    )
                    .await?;
                    let days = match settings.get(&SettingKey::HrContractSoonDays) {
                        Some(Ok(Resolved {
                            value: SettingValue::Int(days),
                            ..
                        })) => *days,
                        _ => {
                            return Err(console_hr_adapter_postgres::HrError::internal(
                                "contract reminder setting unavailable",
                            ));
                        }
                    };
                    input.contract_ending_before =
                        Some((today + Duration::days(days + 1)).to_string());
                }
            }
            let filters = EmployeeListFilters::from_query(&input, &scope)?.with_reach(reach);
            let boundary = |q: &mut sqlx::QueryBuilder<sqlx::Postgres>| {
                q.push(" AND e.created_at <= ").push_bind(query.as_of);
                if source == ActionInboxSource::HrUnplaced {
                    // Whoever has an open placement at a workplace is placed: placements of one person never overlap.
                    // So the current placement is resolved, person by person, for the few others alone.
                    q.push(
                        " AND e.id NOT IN (SELECT a.employee_id FROM employment_assignments a \
                         WHERE a.superseded_at IS NULL AND a.valid_to IS NULL AND a.workplace_id IS NOT NULL \
                           AND a.valid_from <= entity_today())",
                    );
                }
                if residence {
                    q.push(
                        " AND (e.org_id, e.id) IN (SELECT f.org_id, f.employee_id FROM employee_personal_facts f \
                         WHERE f.residence_end_date <= ",
                    )
                    .push_bind(today + Duration::days(RESIDENCE_SOON_DAYS))
                    .push(")");
                }
            };
            // The placement screen places everybody, so they are one row.
            let grouped = source == ActionInboxSource::HrUnplaced;
            let after = query.after.as_ref().filter(|_| !grouped);
            let due = if contract {
                "((p.contract_end_date + TIME '23:59:59.999999') AT TIME ZONE 'Asia/Seoul')"
            } else if residence {
                "(((SELECT f.residence_end_date FROM employee_personal_facts f WHERE f.org_id = e.org_id \
                  AND f.employee_id = e.id) + TIME '23:59:59.999999') AT TIME ZONE 'Asia/Seoul')"
            } else {
                "NULL::timestamptz"
            };
            // One scan counts everybody and reads the first page. A later page starts behind its cursor, so
            // there everybody is counted apart.
            let everybody = if after.is_none() {
                "count(*) OVER ()"
            } else {
                "0::bigint"
            };
            // The name is the person's. With the page's LIMIT it is looked up after the sort, for the page alone.
            let select = format!(
                "SELECT e.id, (SELECT named.name FROM person_employees_current named \
                   WHERE named.org_id = e.org_id AND named.id = e.id) AS name, \
                 e.created_at, {due}, {everybody}"
            );
            let mut sql = counted_without_person(&select, &filters);
            boundary(&mut sql);
            let id = match source {
                ActionInboxSource::HrIdentity => "('hr_identity:' || e.id::text)",
                ActionInboxSource::HrUnplaced => "('hr_unplaced:' || e.id::text)",
                ActionInboxSource::HrResidence => "('hr_residence:' || e.id::text)",
                _ => "('hr_contract:' || e.id::text)",
            };
            console_platform_db::inbox::push_page(
                &mut sql,
                due,
                "e.created_at",
                id,
                after.map(|after| (after.due, after.created_at, after.id.clone())),
                if grouped {
                    0
                } else {
                    i64::try_from(query.limit).unwrap_or(200)
                },
            );
            let rows: Vec<Row> = sql.build_query_as().fetch_all(tx.as_mut()).await?;
            let people = if after.is_none() {
                rows.first().map_or(0, |row| row.4)
            } else {
                let mut count = counted_without_person("SELECT count(*)", &filters);
                boundary(&mut count);
                count.build_query_scalar().fetch_one(tx.as_mut()).await?
            };
            let total = usize::try_from(people).unwrap_or(0);
            let has_more = rows.len() > query.limit;
            if grouped {
                metrics::counter!("hr_unplaced_flags_emitted_total", "surface" => "inbox")
                    .increment(u64::try_from(total).unwrap_or(0));
            }
            let mut items: Vec<_> = rows
                .into_iter()
                .take(query.limit)
                .map(|(id, name, created_at, due, _)| ActionInboxSourceItem {
                    due_basis: None,
                    context: Some(serde_json::json!({ "review_count": total })),
                    id: format!("{namespace}:{id}"),
                    kind: kind.into(),
                    ref_code: String::new(),
                    title: name,
                    site: None,
                    who: None,
                    due: due.map(|at| {
                        at.to_offset(zone)
                    }),
                    submitted: None,
                    created_at,
                    links: vec![ActionInboxLink {
                        kind: "employee".into(),
                        id: id.to_string(),
                        label: None,
                    }],
                })
                .collect();
            if grouped {
                return Ok(match items.drain(..).next() {
                    Some(first) => super::one_row(first, "unplaced", people, org, &query),
                    None => super::super::empty_source_page(),
                });
            }
            Ok(ActionInboxSourcePage {
                items,
                total,
                total_is_exact: true,
                has_more,
            })
        })
    })
    .await
    .map_err(|e| {
        tracing::error!(error = ?e, "directory inbox source failed");
        KernelError::internal("failed to load action inbox")
    })
}
