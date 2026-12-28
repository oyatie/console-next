//! Shared persons, access and the tenant force-remove sweep.

use std::collections::BTreeSet;

use console_hr_adapter_postgres::record::CreateRecordRequest;
use console_hr_domain::record::Section;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{Principal, Role};
use sqlx::PgPool;
use uuid::Uuid;

use crate::fixture::{education, fixture};

fn create(fields: serde_json::Value) -> CreateRecordRequest {
    CreateRecordRequest { fields }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_employments_of_one_person_share_entries_and_access_is_closed(pool: PgPool) {
    let f = fixture(pool).await;
    let p = || f.principal.clone();
    let first = f.employee("E-4").await;
    let second = f.employee("E-5").await;
    let (row, _) =
        f.hr.create_record(
            p(),
            first,
            Section::Education,
            Uuid::new_v4(),
            create(education("한국고")),
        )
        .await
        .unwrap();
    sqlx::query("DELETE FROM employee_person_bindings WHERE org_id=$1 AND employee_id=$2")
        .bind(f.org)
        .bind(second)
        .execute(&f.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, actor_id, payload_digest) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(f.org).bind(second).bind(first).bind(f.user).bind(vec![1_u8; 32])
    .execute(&f.owner).await.unwrap();
    let seen =
        f.hr.employee_records(p(), second, None, false, None)
            .await
            .unwrap();
    assert_eq!(
        seen.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [row.id]
    );

    // Branch-scoped and foreign-tenant principals get nothing.
    let narrow = Principal::new(
        f.principal.user_id,
        f.principal.org_id,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::Branches(BTreeSet::new()),
    );
    assert_eq!(
        f.hr.employee_records(narrow, first, None, false, None)
            .await
            .unwrap_err()
            .status,
        403
    );
    let other = fixture(f.owner.clone()).await;
    let foreign = Principal::new(
        UserId::from_uuid(other.user),
        OrgId::from_uuid(other.org),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    assert_eq!(
        f.hr.employee_records(foreign, first, None, false, None)
            .await
            .unwrap_err()
            .status,
        404
    );
}

/// Records hold on to the person, the person to the employment and both to the company.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn erasing_the_company_takes_its_people_and_their_records(pool: PgPool) {
    let f = fixture(pool).await;
    let emp = f.employee("E-6").await;
    let fields = create(education("한국고"));
    f.hr.create_record(
        f.principal.clone(),
        emp,
        Section::Education,
        Uuid::new_v4(),
        fields,
    )
    .await
    .unwrap();
    let platform = *OrgId::platform().as_uuid();
    let approver =
        console_platform_test_support::seed_org_and_super_admin(&f.owner, platform, "erase").await;
    sqlx::query("UPDATE organizations SET status = 'ARCHIVED' WHERE id = $1")
        .bind(f.org)
        .execute(&f.owner)
        .await
        .unwrap();
    console_platform_test_support::governed_erase::due(&f.owner, f.org, *approver.as_uuid()).await;
    // rls-arming: ok owner-pool platform maintenance
    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&f.owner)
            .await
            .unwrap();
    assert_eq!(erased, 1);
    for table in [
        "person_record_entries",
        "person_record_revisions",
        "person_record_import_batches",
        "employee_person_bindings",
        "employees",
        "persons",
    ] {
        let sql = format!("SELECT count(*) FROM {table} WHERE org_id = $1");
        // rls-arming: ok owner-pool assertion
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(f.org)
            .fetch_one(&f.owner)
            .await
            .unwrap();
        assert_eq!(left, 0, "{table}");
    }
}
