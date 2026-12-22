// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department grant reaches a person only where the department sits. A department left on the record after a
//! transfer reaches nobody at the new workplace, while a child department with no placement of its own still
//! reaches its people at the workplace it inherits, whichever of the two the grant names.
use crate::*;

const ASSIGN: &str = "/api/v1/employment-assignments";

fn bind(person: &str, entity: &str, workplace: &str) -> Value {
    json!({ "employee_id": person, "legal_entity_id": entity, "workplace_id": workplace,
            "valid_from": support::today_kst() })
}

/// An account holding people edit over one department and one workplace.
async fn department_holder(w: &mut World, people: &Value, unit: &str, site: &str) -> Ctx {
    let user = support::add_user(&w.pool, w.org, &[]).await;
    w.grant(user, people, "DEPARTMENT", Some(unit)).await;
    w.grant(user, people, "WORKPLACE", Some(site)).await;
    support::ctx(&w.pool, w.org, user, &[], None).await
}

/// Runs `sql` with `binds` past the fixture-only write guards (as the world's imported row is made).
async fn fixture(w: &World, sql: &'static str, binds: &[&str]) {
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = query.bind(*bind);
    }
    query.execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_grant_reaches_its_people_only_at_its_site(pool: PgPool) {
    let mut w = world(pool).await;
    let (sibling_wp, _, sibling_person) = w.sibling().await;
    let (dept_x, dept_y, wp_a, le_a) = (
        w.dept_x.clone(),
        w.dept_y.clone(),
        w.wp_a.clone(),
        w.le_a.clone(),
    );
    let people = w
        .role(
            "People editor",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    // The person at the sibling plant still has the HR department on the record, which sits at workplace A.
    fixture(
        &w,
        "UPDATE employees SET org_unit_id = $1::uuid WHERE id = $2::uuid",
        &[&dept_x, &sibling_person],
    )
    .await;
    let here = department_holder(&mut w, &people, &dept_x, &wp_a).await;
    let (status, answer) = here
        .call("POST", ASSIGN, Some(bind(&sibling_person, &le_a, &wp_a)))
        .await;
    assert_eq!(
        (status, code(&answer)),
        (FORBIDDEN, "out_of_scope"),
        "a stale department reached a person placed at another workplace: {answer}"
    );

    // The general affairs department becomes an unplaced child of the HR department; its person and A's first
    // person sit in it at workplace A, which the child inherits from its parent.
    w.ok("POST", ASSIGN, bind(&w.a2, &le_a, &wp_a)).await;
    fixture(
        &w,
        "UPDATE org_unit_revisions SET attributes = jsonb_set(attributes, '{parent_id}', to_jsonb($1::text)) \
         WHERE org_unit_id = $2::uuid",
        &[&dept_x, &dept_y],
    )
    .await;
    fixture(
        &w,
        "DELETE FROM org_unit_placements WHERE org_unit_id = $1::uuid",
        &[&dept_y],
    )
    .await;
    fixture(
        &w,
        "UPDATE employees SET org_unit_id = $1::uuid WHERE id = $2::uuid",
        &[&dept_y, &w.a1],
    )
    .await;
    let child = department_holder(&mut w, &people, &dept_y, &sibling_wp).await;
    let parent = department_holder(&mut w, &people, &dept_x, &sibling_wp).await;
    // Both holders reach both people: the move gets past the scope checks to the placement rule, which keeps a
    // person at their department's workplace.
    for (who, person) in [(&child, &w.a2), (&parent, &w.a1)] {
        let (status, moved) = who
            .call("POST", ASSIGN, Some(bind(person, &le_a, &sibling_wp)))
            .await;
        assert_eq!(
            (status, code(&moved)),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "org_unit_at_other_workplace"
            ),
            "{moved}"
        );
    }
}

/// The org chart's members and headcounts follow the live assignment: a reader of the former workplace no longer
/// sees a person whose record still names a department there, and the reader of their legal entity does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_stale_department_never_outvotes_the_current_workplace(pool: PgPool) {
    use crate::org_units::{ids, org_reader_lines, root, units};
    use std::collections::BTreeSet;
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let (old_site, other) = (w.wp_a.clone(), w.le_b.clone());
    let former = w.holder("WORKPLACE", Some(&old_site)).await;
    let current = w.holder("LEGAL_ENTITY", Some(&other)).await;
    fixture(
        &w,
        "UPDATE employees SET org_unit_id = $1::uuid WHERE id = $2::uuid",
        &[&w.dept_x, &w.b1],
    )
    .await;
    let root_uri = format!("/api/v1/org-units/{}", w.org);
    let unit_uri = format!("/api/v1/org-units/{}", w.dept_x);
    for uri in [&unit_uri, &root_uri] {
        let (status, body) = former.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let members = ids(body["members"]["items"].as_array().unwrap(), "/employeeId");
        assert!(members.contains(&w.a1), "{body}");
        assert!(
            !members.contains(&w.b1),
            "a stale department revealed the transferred person: {body}"
        );
        assert_eq!(body["members"]["headcount"], members.len());
        assert_eq!(body["headcount"], members.len());
    }
    let (_, list) = units(&former).await;
    assert_eq!(root(&list, w.org)["headcount"], 2);
    let (status, body) = current.call("GET", &root_uri, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let members = ids(body["members"]["items"].as_array().unwrap(), "/employeeId");
    assert_eq!(members, BTreeSet::from([w.b1.clone()]));
}
