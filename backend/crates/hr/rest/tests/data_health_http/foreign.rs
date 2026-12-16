// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A foreign worker's nationality and residence status are counted where the record says
/// they apply: a foreign registration type with no nationality, a foreign nationality with
/// no residence status. A Korean national is never asked for a residence status.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn data_health_counts_a_foreign_workers_missing_nationality_and_residence_status(
    pool: PgPool,
) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "dh-foreign").await;
    // A manager of the records: the foreign-worker facts are theirs to see.
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(admin.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let at = |n: &'static str, id: Option<&'static str>| {
        let pool = pool.clone();
        async move {
            seed_employee(
                &pool,
                *org.as_uuid(),
                n,
                "ACTIVE",
                id,
                None,
                None,
                "2025-01-01",
            )
            .await
        }
    };
    let no_nationality = at("F-01", Some("ARC")).await;
    let no_status = at("F-02", Some("ARC")).await;
    let complete = at("F-03", Some("ARC")).await;
    let korean = at("F-04", Some("RRN")).await;
    for (employee, nationality, status) in [
        (no_status, "VN", None),
        (complete, "VN", Some("E-9")),
        (korean, "KR", None),
    ] {
        sqlx::query(
            "INSERT INTO employee_personal_facts (org_id, employee_id, nationality, residence_status) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(org.as_uuid())
        .bind(employee)
        .bind(nationality)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
    }
    let hr = HrService::new(runtime_role_pool(&pool).await);
    let principal = Principal::new(
        admin,
        org,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    let (status, body) = get_health(
        app(hr.clone(), principal.clone()),
        "/api/v1/hr/people/data-health",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["foreign_worker"]["nationality_missing"], 1, "{body}");
    assert_eq!(body["foreign_worker"]["residence_missing"], 1, "{body}");
    for (category, expected) in [
        ("nationality_missing", no_nationality),
        ("residence_missing", no_status),
    ] {
        let (status, body) = get_health(
            app(hr.clone(), principal.clone()),
            &format!("/api/v1/hr/people/data-health?category={category}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let items = body["drilldown_items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{category}: {body}");
        assert_eq!(items[0]["employee_id"], expected.to_string());
        assert!(
            !body.to_string().contains("VN"),
            "no nationality value leaves the server"
        );
    }
}
