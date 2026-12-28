// SPDX-License-Identifier: LicenseRef-Proprietary
//! The file of the employee list holds the people the list shows, whatever narrows it.

use console_hr_adapter_postgres::directory::read_export::ExportPurposeQuery;
use futures::StreamExt;
use serde_json::json;
use sqlx::PgPool;

use crate::departments::{listed, reader, tree};
use crate::support::{query, tenant, user};
use crate::world::world;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_file_holds_as_many_people_as_the_list_with_every_filter(pool: PgPool) {
    let t = tenant(&pool).await;
    let actor = user(&pool, t.org, None).await;
    let w = world(&pool, t.org, actor).await;
    let of = tree(&pool, &w).await;
    let me = reader(&w);
    let (today, number): (String, String) = sqlx::query_as(
        "SELECT entity_today()::text, min(employee_number) FROM employees WHERE org_id = $1",
    )
    .bind(t.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    let everybody = listed(&t, &me, &json!({})).await;
    let mut narrowed = Vec::new();
    for filter in [
        json!({}),
        json!({ "org_unit_id": of.division }),
        json!({ "org_unit_id": of.division, "include_sub_units": true }),
        json!({ "org_unit_id": of.team, "include_sub_units": true, "as_of": today }),
        json!({ "hired_from": "2024-01-02", "hired_to": "2024-01-04" }),
        json!({ "hired_from": "2024-01-06" }),
        json!({ "hired_to": "2024-01-02", "as_of": today }),
        json!({ "legal_entity_id": w.entities[0] }),
        json!({ "workplace_id": w.workplaces[0] }),
        json!({ "status": "ACTIVE,ON_LEAVE" }),
        json!({ "status": "EXITED" }),
        json!({ "employment_type": "REGULAR" }),
        json!({ "search": "P1" }),
        json!({ "chosung": char::from_u32(0x3131).unwrap().to_string() }),
        json!({ "employee_number": number }),
        json!({ "ids": format!("{},{}", w.people[0], w.people[1]) }),
        json!({ "department_missing": true }),
        json!({ "identity_review_required": true }),
        json!({ "register_review_required": true }),
        json!({ "team_review_required": true }),
        json!({ "home_branch_review_required": true }),
        json!({ "in_probation": true }),
        json!({ "address_missing": true }),
        json!({ "lifecycle_apply_failed": true }),
        json!({ "contract_ending_before": "2027-12-31" }),
        json!({ "contract_ending_on_or_after": "2020-01-01" }),
    ] {
        let shown = listed(&t, &me, &filter).await;
        let wanted = ExportPurposeQuery {
            export_purpose: Some("INTERNAL_REVIEW".into()),
            columns: Some("name".into()),
            ..Default::default()
        };
        let (_, chunks) = (t
            .hr
            .export_employees_csv(me.clone(), query(filter.clone()), wanted)
            .await)
            .unwrap();
        let file = chunks
            .map(Result::unwrap)
            .collect::<Vec<_>>()
            .await
            .concat();
        let written = file.matches("\r\n").count() - 1;
        assert_eq!(i64::try_from(written).unwrap(), shown, "{filter}");
        if shown > 0 && shown < everybody {
            narrowed.push(filter);
        }
    }
    // Most of them do narrow this list, the new ones among them.
    assert!(narrowed.len() >= 12, "{narrowed:?}");
    for key in ["include_sub_units", "hired_from", "hired_to"] {
        assert!(narrowed.iter().any(|f| f.get(key).is_some()), "{key}");
    }
}
