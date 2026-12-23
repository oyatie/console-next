// SPDX-License-Identifier: LicenseRef-Proprietary
//! An org reader whose grant stops at one legal entity sees that entity's units,
//! people, counts and org changes and nothing of the other: what lies outside
//! reads as absent. A tenant-wide grant and the ops account still read it all.
use std::collections::BTreeSet;

use super::*;

#[path = "department_sites.rs"]
mod department_sites;

pub(crate) fn org_reader_lines() -> Value {
    json!([{ "domain": "hr_basic", "levels": ["edit"] }, { "domain": "org", "levels": ["edit"] }])
}

pub(crate) async fn units(ctx: &Ctx) -> (Value, Vec<Value>) {
    let (status, body) = ctx.call("GET", "/api/v1/org-units", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap().clone();
    (body, items)
}

pub(crate) fn ids(items: &[Value], at: &str) -> BTreeSet<String> {
    items
        .iter()
        .map(|i| i.pointer(at).and_then(Value::as_str).unwrap().to_owned())
        .collect()
}

pub(crate) fn root(items: &[Value], org: Uuid) -> &Value {
    items.iter().find(|u| u["id"] == org.to_string()).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_org_reader_lists_only_its_units_and_people(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let le_a = w.le_a.clone();
    let reader = w.holder("LEGAL_ENTITY", Some(&le_a)).await;
    let (_, all) = units(&w.ops).await;
    let (body, mine) = units(&reader).await;

    let seen = ids(&mine, "/id");
    for unit in [&w.dept_x, &w.dept_y, &w.org.to_string()] {
        assert!(seen.contains(unit), "{unit} is inside the grant: {body}");
    }
    let hidden: Vec<&Value> = all
        .iter()
        .filter(|u| !seen.contains(u["id"].as_str().unwrap()))
        .collect();
    assert_eq!(hidden.len(), 2, "B's workplace unit and department: {body}");
    assert!(hidden.iter().any(|u| u["id"] == w.dept_b.as_str()));
    let text = body.to_string();
    for unit in &hidden {
        let name = unit["name"].as_str().unwrap();
        assert!(!text.contains(name), "{name} is outside the grant: {body}");
    }
    // The root counts A's two people, not the tenant's three.
    assert_eq!(root(&all, w.org)["headcount"], 3);
    assert_eq!(root(&mine, w.org)["headcount"], 2, "{body}");
    for unit in &mine {
        let same = all.iter().find(|u| u["id"] == unit["id"]).unwrap();
        if unit["id"] != w.org.to_string() {
            assert_eq!(unit, same, "an in-scope unit reads as the tenant sees it");
        }
    }

    // A tenant-wide grant reads exactly what ops reads.
    let tenant = w.holder("TENANT", None).await;
    let (_, everything) = units(&tenant).await;
    assert_eq!(everything, all);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_unit_outside_the_grant_reads_as_missing_and_members_stay_inside(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let le_a = w.le_a.clone();
    let reader = w.holder("LEGAL_ENTITY", Some(&le_a)).await;

    let (status, b) = reader
        .call("GET", &format!("/api/v1/org-units/{}", w.dept_b), None)
        .await;
    let (missing, none) = reader
        .call(
            "GET",
            &format!("/api/v1/org-units/{}", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(
        (status, missing),
        (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND),
        "{b}"
    );
    assert_eq!(world::opaque(b), world::opaque(none), "no existence leak");

    let (status, x) = reader
        .call("GET", &format!("/api/v1/org-units/{}", w.dept_x), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{x}");
    assert_eq!(
        ids(x["members"]["items"].as_array().unwrap(), "/employeeId"),
        BTreeSet::from([w.a1.clone()])
    );

    // The root's members are the grant's people, never the tenant's.
    let root_uri = format!("/api/v1/org-units/{}", w.org);
    let (status, mine) = reader.call("GET", &root_uri, None).await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    let members = mine["members"]["items"].as_array().unwrap();
    assert_eq!(
        ids(members, "/employeeId"),
        BTreeSet::from([w.a1.clone(), w.a2.clone()]),
        "{mine}"
    );
    assert_eq!(mine["members"]["headcount"], 2, "{mine}");
    assert_eq!(mine["headcount"], 2, "{mine}");
    let (status, all) = w.ops.call("GET", &root_uri, None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["members"]["headcount"], 3, "{all}");
    assert!(ids(all["members"]["items"].as_array().unwrap(), "/employeeId").contains(&w.b1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_org_change_outside_the_grant_is_neither_listed_nor_counted(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let le_a = w.le_a.clone();
    let reader = w.holder("LEGAL_ENTITY", Some(&le_a)).await;
    let (_, b_unit) = w
        .ops
        .call("GET", &format!("/api/v1/org-units/{}", w.dept_b), None)
        .await;
    let b_name = b_unit["name"].as_str().unwrap().to_owned();
    let mut drafts = Vec::new();
    for (unit, name) in [
        (&w.dept_b, "Outside renamed"),
        (&w.dept_x, "Inside renamed"),
    ] {
        let (status, draft) = w
            .ops
            .call(
                "PATCH",
                &format!("/api/v1/org-units/{unit}"),
                Some(json!({ "name": name })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{draft}");
        drafts.push(draft["id"].as_str().unwrap().to_owned());
    }
    let (outside, inside) = (&drafts[0], &drafts[1]);

    let (status, page) = reader.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(
        ids(page["items"].as_array().unwrap(), "/id"),
        BTreeSet::from([inside.clone()]),
        "{page}"
    );
    assert_eq!(page["total"], 1, "{page}");
    let text = page.to_string();
    assert!(
        !text.contains(&b_name) && !text.contains("Outside renamed"),
        "{page}"
    );

    let (status, b) = reader
        .call("GET", &format!("/api/v1/org-changes/{outside}"), None)
        .await;
    let (missing, none) = reader
        .call(
            "GET",
            &format!("/api/v1/org-changes/{}", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(
        (status, missing),
        (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND),
        "{b}"
    );
    assert_eq!(world::opaque(b), world::opaque(none), "no existence leak");
    let (status, a) = reader
        .call("GET", &format!("/api/v1/org-changes/{inside}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{a}");

    // The doors that act on a change answer for B's as for one that does not exist.
    let random = Uuid::new_v4().to_string();
    for (tail, body) in [
        ("effectuate", None),
        ("archive", None),
        (
            "settlement-items/00000000-0000-0000-0000-000000000001/complete",
            Some(json!({})),
        ),
    ] {
        let mut answers = Vec::new();
        for id in [outside.as_str(), random.as_str()] {
            let uri = format!("/api/v1/org-changes/{id}/{tail}");
            let (status, answer) = reader.call("POST", &uri, body.clone()).await;
            answers.push((status, world::opaque(answer)));
        }
        assert_eq!(answers[0], answers[1], "{tail}: no existence leak");
        assert_eq!(
            answers[0].0,
            StatusCode::NOT_FOUND,
            "{tail}: {:?}",
            answers[0]
        );
    }

    // Ops and a tenant-wide grant still read both.
    let tenant = w.holder("TENANT", None).await;
    for ctx in [&w.ops, &tenant] {
        let (status, page) = ctx.call("GET", "/api/v1/org-changes", None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["total"], 2, "{page}");
        let (status, b) = ctx
            .call("GET", &format!("/api/v1/org-changes/{outside}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{b}");
    }
}

// A department grant changes the current chart only. Filtering before counting
// keeps the entity and workplace totals as narrow as the visible subtree.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn department_chart_hides_siblings_and_recomputes_parent_totals(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let department = w.dept_x.clone();
    let reader = w.holder("DEPARTMENT", Some(&department)).await;
    let path = "/api/v1/org-structure";
    let (status, chart) = reader.call("GET", path, None).await;
    assert_eq!(status, StatusCode::OK, "{chart}");
    let only = |rows: &Value| {
        assert_eq!(rows.as_array().unwrap().len(), 1, "{chart}");
        rows[0].clone()
    };
    let company = only(&chart["entities"]);
    let site = only(&company["children"]);
    let team = only(&site["children"]);
    assert_eq!(company["id"], w.le_a);
    assert_eq!(site["id"], w.wp_a);
    assert_eq!(team["id"], department);
    assert_eq!(team["direct_headcount"], 1);
    assert_eq!(site["direct_headcount"], 0);
    assert_eq!(company["direct_headcount"], 0);
    for row in [&company, &site, &team] {
        assert_eq!(row["headcount"], 1);
        assert!(row["head"].is_null() && row["heads"].is_null());
        assert!(row["scheduled_by"].is_null());
    }
    // An ancestor outside the grant is drawn without its name, as the org reads omit it.
    assert_eq!(
        (&company["name"], &site["name"]),
        (&json!(""), &json!("")),
        "{chart}"
    );
    assert_ne!(team["name"], "", "{chart}");
    assert_eq!(chart["unplaced"], json!([]));
    assert!(chart["entity_unknown_headcount"].is_null());
    for hidden in [&w.dept_y, &w.dept_b, &w.le_b, &w.a2, &w.b1] {
        assert!(!chart.to_string().contains(hidden), "{chart}");
    }
    for query in [
        "as_of=2025-01-01",
        "known_at=2025-01-01",
        "as_of=2030-01-01",
    ] {
        let (status, body) = reader.call("GET", &format!("{path}?{query}"), None).await;
        assert_eq!(status, FORBIDDEN, "{body}");
    }

    sqlx::query("UPDATE access_grants SET status='REVOKED', revoked_at=now(), revoked_by=granted_by WHERE org_id=$1 AND account_id=$2")
        .bind(w.org)
        .bind(reader.user.as_uuid())
        .execute(&w.pool)
        .await
        .unwrap();
    let (status, body) = reader.call("GET", path, None).await;
    assert!(
        matches!(status, StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED),
        "{body}"
    );
    assert!(!body.to_string().contains(&department));
}

// A narrower custom grant never takes the whole chart from a built-in role that reads it all.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_built_in_role_with_a_department_grant_still_reads_the_whole_chart(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let user = crate::support::add_user(&w.pool, w.org, world::ADMIN).await;
    let role = w.role("Department lead", org_reader_lines()).await;
    let department = w.dept_x.clone();
    w.grant(user, &role, "DEPARTMENT", Some(&department)).await;
    let admin = crate::support::ctx(&w.pool, w.org, user, world::ADMIN, None).await;
    let path = "/api/v1/org-structure";
    let (status, chart) = admin.call("GET", path, None).await;
    assert_eq!(status, StatusCode::OK, "{chart}");
    assert_eq!(chart["entities"].as_array().unwrap().len(), 2, "{chart}");
    for shown in [&w.dept_y, &w.dept_b, &w.le_b] {
        assert!(chart.to_string().contains(shown), "{chart}");
    }
    let (status, dated) = admin
        .call("GET", &format!("{path}?as_of=2025-01-01"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{dated}");
}
