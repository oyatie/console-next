// SPDX-License-Identifier: LicenseRef-Proprietary
//! A holder below tenant-wide reach never lists a pension loss at age 60, so the inbox
//! total, ranked before the page is hydrated, must not count one either.
use super::*;
use time::UtcOffset;

/// The first two ranked tasks, the page total and whether it is exact, for `reader`.
async fn first_page(
    w: &world::World,
    rules: &console_compliance_domain::statutory::StatutoryRegister,
    reader: Principal,
) -> (Vec<String>, i64, bool) {
    let (page, exact) = w
        .tenant
        .hr
        .insurance_inbox_page(
            reader,
            FilingQuery {
                inbox_as_of: Some(OffsetDateTime::now_utc()),
                ..query(1)
            },
            rules.clone(),
            None,
        )
        .await
        .unwrap();
    (
        page.items.iter().map(|task| task.kind.clone()).collect(),
        page.total,
        exact,
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn birthday_losses_a_scoped_holder_cannot_see_are_not_counted(pool: PgPool) {
    let w = world(&pool).await;
    let kst = UtcOffset::from_hms(9, 0, 0).unwrap();
    let today = OffsetDateTime::now_utc().to_offset(kst).date();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    // The employee turns 60 today; the reviewed person revision carries the birthday.
    sqlx::query("UPDATE employees SET birth_date=NULL WHERE id=$1")
        .bind(w.employee)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "WITH person AS (INSERT INTO persons (org_id) VALUES ($1) RETURNING id), \
         revision AS (INSERT INTO person_revisions (org_id,person_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
           SELECT $1,id,1,gen_random_uuid(),$3,decode(repeat('00',32),'hex'),jsonb_build_object('birth_date',$4::date),'{}' \
           FROM person RETURNING person_id) \
         INSERT INTO employee_person_bindings (org_id,employee_id,person_id,actor_id,payload_digest) \
         SELECT $1,$2,person_id,$3,decode(repeat('00',32),'hex') FROM revision",
    )
    .bind(w.tenant.org)
    .bind(w.employee)
    .bind(w.user.as_uuid())
    .bind(today.replace_year(today.year() - 60).unwrap())
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("UPDATE employee_lifecycle_events SET created_at=$1 WHERE id=$2")
        .bind((today - Duration::days(20)).midnight().assume_offset(kst))
        .bind(w.event)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rules = register_rules(&pool).await;
    let scoped = Principal::new(
        w.user,
        OrgId::from_uuid(w.tenant.org),
        BTreeSet::from([Role::Member]),
        BranchScope::All,
    )
    .with_scope_grants(vec![ScopeGrant {
        feature: Feature::EmployeeDirectoryManage,
        kind: NodeKind::Workplace,
        id: w.site,
    }]);

    // A scoped holder never lists a birthday-derived loss, so its exact total holds only
    // the four acquisitions; the whole tenant also counts the pension loss.
    let (_, scoped_total, scoped_exact) = first_page(&w, &rules, scoped).await;
    let (_, tenant_total, tenant_exact) =
        first_page(&w, &rules, principal(w.tenant.org, w.user)).await;
    assert_eq!(
        [(scoped_total, scoped_exact), (tenant_total, tenant_exact)],
        [(4, true), (5, true)]
    );
}
