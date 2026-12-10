// SPDX-License-Identifier: LicenseRef-Proprietary
//! The import form's department and workplace lists, read from the tenant: an
//! empty tenant offers none, and a name two departments share is left out so
//! the form never offers a name the importer would have to ask about. A
//! workplace-scoped holder of the import's grant reads neither list.

use console_kernel_core::BranchScope;
use console_platform_authz::{
    Feature, Principal, Role,
    access::{NodeKind, ScopeGrant},
};
use sqlx::PgPool;

use crate::harness::importer;
use crate::shared;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_form_lists_each_name_that_names_one_place(pool: PgPool) {
    let i = importer(pool).await;
    let empty =
        i.f.hr
            .employee_import_form(&i.f.principal, false)
            .await
            .unwrap();
    assert!(empty.units.is_empty() && empty.workplaces.is_empty());
    assert_eq!(empty.columns[0].key, "name");

    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit("Sales").await;
    i.unit("Ops").await;
    i.unit("Ops").await;
    let form =
        i.f.hr
            .employee_import_form(&i.f.principal, true)
            .await
            .unwrap();
    assert_eq!(
        (form.locale, form.units.as_slice()),
        ("ko", ["Sales".to_owned()].as_slice())
    );
    assert_eq!(form.workplaces.len(), 1, "the one open workplace");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_scoped_holder_is_refused_the_form(pool: PgPool) {
    let i = importer(pool).await;
    let scoped = Principal::new(
        i.f.principal.user_id,
        i.f.principal.org_id,
        [Role::Member].into(),
        BranchScope::All,
    )
    .with_scope_grants(vec![ScopeGrant {
        feature: Feature::EmployeeDirectoryManage,
        kind: NodeKind::Workplace,
        id: i.f.branch,
    }]);
    let refused =
        i.f.hr
            .employee_import_form(&scoped, false)
            .await
            .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (403, "scope_tenant_wide_only")
    );
}
