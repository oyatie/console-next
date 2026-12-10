// SPDX-License-Identifier: LicenseRef-Proprietary
//! The import form's department and workplace lists, read from the tenant: an
//! empty tenant offers none, and a name two departments share is left out so
//! the form never offers a name the importer would have to ask about.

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
