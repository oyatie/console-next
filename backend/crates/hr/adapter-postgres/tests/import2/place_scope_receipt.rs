// SPDX-License-Identifier: LicenseRef-Proprietary
//! An import's receipt, read by someone who sees only part of it, counts a person it placed only for a reader who
//! reaches both the place the import gave them and the place they work now. A department still on the record after
//! a transfer does not stand in for their current workplace. Synthetic data only.

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn mixed_import_receipt_counts_only_owned_current_inserts(pool: PgPool) {
    use console_kernel_core::BranchScope;
    use console_platform_authz::access::model::{NodeKind, ScopeGrant};
    use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Role};
    let i = importer(pool).await;
    let o = org(&i).await;
    i.operating().await;
    let b = format!("{ENTITY} 2");
    let rows: &[&[&str]] = &[
        &[
            "Employee Name",
            "Hire Date",
            "Company name",
            "Workplace",
            "Department",
        ],
        &["Synthetic First", "2024-03-04", ENTITY, HEAD, "Sales"],
        &["Synthetic Second", "2024-03-04", &b, HEAD, "Sales"],
    ];
    let run = i
        .preview(
            "other-site.xlsx",
            &[table("Roster", 0, rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = confirmed(&i, run).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let feature = Feature::EmployeeDirectoryManage;
    let grant = |kind, id| ScopeGrant { feature, kind, id };
    let scoped = |grants| {
        let mut member = i.f.principal.clone();
        member.roles = [Role::Member].into();
        member.branch_scope = BranchScope::Branches(Default::default());
        member
            .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
                feature,
                PermissionLevel::Allow,
                BranchScope::Branches(Default::default()),
            )])
            .with_scope_grants(grants)
    };
    let reader = |kind, id| scoped(vec![grant(kind, id)]);
    let full = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
    assert!(!full.scope_limited && full.sheets.is_some());
    assert_eq!(full.apply_summary.unwrap()["inserted"], 2);
    for (kind, id) in [
        (NodeKind::Workplace, o.a_head),
        (NodeKind::Department, o.a_sales),
    ] {
        let principal = reader(kind, id);
        let page =
            i.f.hr
                .import_runs(principal.clone(), Default::default())
                .await
                .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, run);
        let receipt = i.f.hr.import_run(principal, run).await.unwrap();
        assert!(receipt.scope_limited && receipt.allowed.is_empty() && receipt.sheets.is_none());
        assert!(receipt.source_filename.is_empty() && receipt.applied_by.is_none());
        assert_eq!(receipt.apply_summary.unwrap()["inserted"], 1);
        assert_eq!(
            receipt.rollback.refusal_code,
            Some("scope_tenant_wide_only")
        );
    }
    let other = reader(NodeKind::Workplace, o.a_plant);
    assert!(
        i.f.hr
            .import_runs(other.clone(), Default::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        i.f.hr
            .import_run(other.clone(), run)
            .await
            .unwrap_err()
            .code,
        "import_run_not_found"
    );
    let moved = sqlx::query(
        "WITH prior AS (
           UPDATE employment_assignments SET valid_to=entity_today()
           WHERE workplace_id=$1 AND org_id=$3 AND valid_to IS NULL AND superseded_at IS NULL
           RETURNING org_id, employee_id, legal_entity_id, valid_to, actor_id
         )
         INSERT INTO employment_assignments
         (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
         SELECT org_id,employee_id,legal_entity_id,$2,valid_to,'TRANSFER',actor_id,gen_random_uuid() FROM prior",
    )
    .bind(o.a_head)
    .bind(o.a_plant)
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1);
    let head = || grant(NodeKind::Workplace, o.a_head);
    let plant = || grant(NodeKind::Workplace, o.a_plant);
    for grants in [
        vec![head()],
        vec![plant()],
        vec![head(), grant(NodeKind::Department, o.a_sales)],
        vec![plant(), grant(NodeKind::Department, o.a_sales)],
    ] {
        let member = scoped(grants);
        assert!(
            i.f.hr
                .import_runs(member.clone(), Default::default())
                .await
                .unwrap()
                .items
                .is_empty()
        );
        assert_eq!(
            i.f.hr.import_run(member, run).await.unwrap_err().code,
            "import_run_not_found"
        );
    }
    let both = scoped(vec![head(), plant()]);
    let page =
        i.f.hr
            .import_runs(both.clone(), Default::default())
            .await
            .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, run);
    let receipt = i.f.hr.import_run(both, run).await.unwrap();
    assert_eq!(receipt.apply_summary.unwrap()["inserted"], 1);
}
