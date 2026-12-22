// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A contact a roster import recorded and the employee has not confirmed is counted as
/// pending; one HR recorded, or one from before sources were kept, is not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn data_health_counts_imported_contacts_the_employee_has_not_confirmed(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "dh-contacts").await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(admin.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let mut people = Vec::new();
    for number in ["C-01", "C-02", "C-03"] {
        people.push(
            seed_employee(
                &pool,
                *org.as_uuid(),
                number,
                "ACTIVE",
                None,
                None,
                None,
                "2025-01-01",
            )
            .await,
        );
    }
    for (employee, notified, basis, source) in [
        (people[0], false, None, Some("IMPORT")),
        (
            people[1],
            true,
            Some("VITAL_INTEREST_PENDING_COUNSEL"),
            Some("HR"),
        ),
        (people[2], false, None, None),
    ] {
        sqlx::query(
            "INSERT INTO employee_emergency_contacts (org_id, employee_id, seq, name, relation, \
             phone_e164, created_by, contact_notified, basis, source) \
             VALUES ($1, $2, 1, 'Hana Lee', 'SPOUSE', '+821012345678', $3, $4, $5, $6)",
        )
        .bind(org.as_uuid())
        .bind(employee)
        .bind(admin.as_uuid())
        .bind(notified)
        .bind(basis)
        .bind(source)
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
    assert_eq!(body["emergency_contacts_pending"], 1, "{body}");
    let (status, body) = get_health(
        app(hr.clone(), principal.clone()),
        "/api/v1/hr/people/data-health?category=emergency_contact_pending",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["drilldown_items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["employee_id"], people[0].to_string());
    assert!(
        !body.to_string().contains("Hana Lee"),
        "no contact leaves the server"
    );
}
