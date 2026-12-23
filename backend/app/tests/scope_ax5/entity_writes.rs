// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace-scoped people admin places only its own people at its own workplace. A person or
//! a place outside the grant, or one that does not exist, is one 403 `out_of_scope` with nothing
//! written; the doors that work across the tenant say so with `scope_tenant_wide_only`.
use super::*;

async fn placements(pool: &PgPool, org: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(to_jsonb(a) ORDER BY a.id), '[]') FROM employment_assignments a WHERE org_id = $1",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn bind(person: &str, entity: &str, workplace: &str) -> Value {
    json!({ "employee_id": person, "legal_entity_id": entity, "workplace_id": workplace,
            "valid_from": support::today_kst() })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_holder_places_only_its_people_at_its_workplace(pool: PgPool) {
    let mut w = world(pool).await;
    let (sibling_wp, _, sibling_person) = w.sibling().await;
    let wp_a = w.wp_a.clone();
    let site = w.holder("WORKPLACE", Some(&wp_a)).await;
    let wp_b: String =
        sqlx::query_scalar("SELECT id::text FROM workplaces WHERE legal_entity_id = $1::uuid")
            .bind(&w.le_b)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    let nobody = Uuid::new_v4().to_string();
    const ASSIGN: &str = "/api/v1/employment-assignments";

    let before = placements(&w.pool, w.org).await;
    let mut answers = Vec::new();
    for body in [
        // Its own person into the sibling workplace, and into one that does not exist.
        bind(&w.a1, &w.le_a, &sibling_wp),
        bind(&w.a1, &w.le_a, &nobody),
        // The sibling's person, B's person, and nobody, into its own workplace.
        bind(&sibling_person, &w.le_a, &wp_a),
        bind(&w.b1, &w.le_b, &wp_b),
        bind(&nobody, &w.le_a, &wp_a),
    ] {
        let (status, answer) = site.call("POST", ASSIGN, Some(body)).await;
        answers.push((status, world::opaque(answer)));
    }
    let after = placements(&w.pool, w.org).await;

    // Company-text mapping and the setup doors work across the tenant, so a workplace grant
    // (people edit for the mapping, org edit for the setup unit) is refused before anything else.
    let org_role = w
        .role(
            "Org editor",
            json!([{ "domain": "org", "levels": ["edit"] }]),
        )
        .await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    w.grant(user, &org_role, "WORKPLACE", Some(&wp_a)).await;
    let org_site = support::ctx(&w.pool, w.org, user, &[], None).await;
    let mut wide = Vec::new();
    for (who, method, uri, body) in [
        (
            &site,
            "POST",
            "/api/v1/employment-assignments/map-company",
            Some(
                json!({ "company_text": "Other Co", "legal_entity_id": w.le_b, "workplace_id": wp_b }),
            ),
        ),
        (
            &site,
            "GET",
            "/api/v1/employment-assignments/unmapped-companies",
            None,
        ),
        (
            &org_site,
            "POST",
            "/api/v1/org-structure/units",
            Some(json!({ "kind": "DEPARTMENT", "name": "Outside", "workplace_id": wp_b })),
        ),
    ] {
        let (status, answer) = who.call(method, uri, body).await;
        if (status, code(&answer)) != (FORBIDDEN, "scope_tenant_wide_only") {
            wide.push(format!("{method} {uri}: {status} {answer}"));
        }
    }
    let wrong: Vec<_> = answers
        .iter()
        .filter(|(status, answer)| (*status, code(answer)) != (FORBIDDEN, "out_of_scope"))
        .collect();
    assert!(
        wrong.is_empty() && wide.is_empty(),
        "placements outside the grant: {wrong:?}; doors across the tenant: {wide:?}"
    );
    assert!(
        answers.windows(2).all(|p| p[0] == p[1]),
        "one refusal for every target outside the grant: {answers:?}"
    );
    assert_eq!(after, before, "nothing written");

    // Its own unplaced person into its own workplace goes through.
    let (status, made) = site
        .call("POST", ASSIGN, Some(bind(&w.a2, &w.le_a, &wp_a)))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");

    // Ops still places anyone anywhere and maps company texts.
    let (status, moved) = w
        .ops
        .call(
            "POST",
            ASSIGN,
            Some(bind(&sibling_person, &w.le_a, &sibling_wp)),
        )
        .await;
    assert!(status.is_success(), "{moved}");
    let (status, mapped) = w
        .ops
        .call(
            "POST",
            "/api/v1/employment-assignments/map-company",
            Some(json!({ "company_text": "Other Co", "legal_entity_id": w.le_b, "workplace_id": wp_b })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{mapped}");
    let (status, listed) = w
        .ops
        .call(
            "GET",
            "/api/v1/employment-assignments/unmapped-companies",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
}

/// A tenant-wide grant in another domain does not widen a workplace people grant: placing a person
/// outside it, or into a place outside it, is the same 403 `out_of_scope` with nothing written,
/// and the doors that work across the tenant stay closed to it. Its own placement still goes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_wide_grant_elsewhere_does_not_widen_a_workplace_people_grant(pool: PgPool) {
    let mut w = world(pool).await;
    let (sibling_wp, _, sibling_person) = w.sibling().await;
    let wp_a = w.wp_a.clone();
    let people = w
        .role(
            "People editor",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    let attendance = w
        .role(
            "Attendance reader",
            json!([{ "domain": "attendance", "levels": ["view"] }]),
        )
        .await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    w.grant(user, &people, "WORKPLACE", Some(&wp_a)).await;
    w.grant(user, &attendance, "TENANT", None).await;
    let site = support::ctx(&w.pool, w.org, user, &[], None).await;
    const ASSIGN: &str = "/api/v1/employment-assignments";

    let before = placements(&w.pool, w.org).await;
    let mut wrong = Vec::new();
    for body in [
        bind(&w.a1, &w.le_a, &sibling_wp),
        bind(&sibling_person, &w.le_a, &wp_a),
    ] {
        let (status, answer) = site.call("POST", ASSIGN, Some(body.clone())).await;
        if (status, code(&answer)) != (FORBIDDEN, "out_of_scope") {
            wrong.push(format!("{body}: {status} {answer}"));
        }
    }
    let (status, answer) = site
        .call(
            "POST",
            "/api/v1/employment-assignments/map-company",
            Some(json!({ "company_text": "Other Co", "legal_entity_id": w.le_a, "workplace_id": sibling_wp })),
        )
        .await;
    if (status, code(&answer)) != (FORBIDDEN, "scope_tenant_wide_only") {
        wrong.push(format!("map-company: {status} {answer}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(placements(&w.pool, w.org).await, before, "nothing written");

    let (status, made) = site
        .call("POST", ASSIGN, Some(bind(&w.a2, &w.le_a, &wp_a)))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
}

/// The doors that work across the tenant need an org-wide role that itself manages people, or a tenant grant for it.
/// ADMIN beside EXECUTIVE (org-wide, but not a people manager) is refused before anything is read or written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_people_admin_without_an_org_wide_people_role_stays_off_the_tenant_wide_doors(
    pool: PgPool,
) {
    let w = world(pool).await;
    let both_roles: &[&str] = &["ADMIN", "EXECUTIVE"];
    let both = support::add_user(&w.pool, w.org, both_roles).await;
    let both = support::ctx(&w.pool, w.org, both, both_roles, None).await;
    let wp_a = w.wp_a.clone();
    let before = placements(&w.pool, w.org).await;
    let mut wrong = Vec::new();
    for (method, uri, body) in [
        (
            "POST",
            "/api/v1/employment-assignments/map-company",
            Some(
                json!({ "company_text": "Other Co", "legal_entity_id": w.le_a, "workplace_id": wp_a }),
            ),
        ),
        (
            "GET",
            "/api/v1/employment-assignments/unmapped-companies",
            None,
        ),
        ("GET", "/api/v1/employment-assignments/assign-entity", None),
        (
            "POST",
            "/api/v1/employment-assignments/assign-entity",
            Some(json!({ "legal_entity_id": w.le_a })),
        ),
    ] {
        let (status, answer) = both.call(method, uri, body).await;
        if (status, code(&answer)) != (FORBIDDEN, "scope_tenant_wide_only") {
            wrong.push(format!("{method} {uri}: {status} {answer}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(placements(&w.pool, w.org).await, before, "nothing written");
    // EXECUTIVE does pass the structure door across the tenant, whatever ADMIN beside it lacks.
    let (status, unit) = both
        .call(
            "POST",
            "/api/v1/org-structure/units",
            Some(json!({ "kind": "DEPARTMENT", "name": "Planning", "workplace_id": wp_a })),
        )
        .await;
    assert_ne!(status, FORBIDDEN, "{unit}");
}
