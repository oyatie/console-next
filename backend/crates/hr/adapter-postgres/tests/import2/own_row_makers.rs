// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever planned a list keeps their own line out of it whoever applies it, nobody registers
//! themselves a second time, and what is left to somebody else can be read afterwards.

use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{Importer, as_new, decisions, importer, table};
use crate::own_row::{HELD, line, link, on_file, plan, position_to_order, record};

/// Signs in somebody else who may import.
pub(crate) async fn sign_in(i: &mut Importer, name: &str) {
    i.f.principal.user_id =
        console_platform_test_support::seed_active_user(&i.owner, i.org(), "SUPER_ADMIN", name)
            .await;
}

fn routes(plan: &EmployeeImportDryRunSummary, row: usize) -> Vec<&'static str> {
    let mut routes: Vec<_> = plan.rows[row].deferred.iter().map(|d| d.route).collect();
    routes.dedup();
    routes
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_line_of_whoever_planned_stays_out_when_a_colleague_applies(pool: PgPool) {
    let mut i = importer(pool).await;
    let own = on_file(&i, "O-1", "Planning Clerk").await;
    let other = on_file(&i, "O-2", "Other Person").await;
    i.operating().await;
    let (run, _) = plan(&i, &[("O-1", "Planning Clerk"), ("O-2", "Other Person")]).await;

    sign_in(&mut i, "Planning clerk").await;
    link(&i, own).await;
    let before = record(&i, own).await;
    let planned = i.dry_run(run, decisions()).await;
    assert_eq!(routes(&planned, 0), ["own_record"]);

    sign_in(&mut i, "Applying clerk").await;
    let again = i.dry_run(run, decisions()).await;
    assert_eq!(
        line(&again, own),
        ("unchanged", HELD.map(str::to_owned).to_vec())
    );
    assert_eq!(
        routes(&again, 0),
        ["makers_record"],
        "it is not the reader's own line"
    );
    let report = i.apply(run, &planned.dry_run_digest).await.unwrap();
    assert_eq!(
        (report.updated, report.skipped),
        (1, 1),
        "nobody has to plan it once more"
    );
    assert_eq!(record(&i, own).await, before);
    position_to_order(&again, other);
    let written = record(&i, other).await;
    assert_eq!(
        (&written["position"], &written["nationality"]),
        (&"Assistant".into(), &"VN".into())
    );
}

/// The colleague who writes the line finds it after the file is closed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_is_left_to_somebody_else_can_be_read_later(pool: PgPool) {
    let i = importer(pool).await;
    let own = on_file(&i, "O-1", "Own Clerk").await;
    on_file(&i, "O-2", "Other Person").await;
    link(&i, own).await;
    let (run, seen) = plan(&i, &[("O-1", "Own Clerk"), ("O-2", "Other Person")]).await;
    let report = i.apply(run, &seen.dry_run_digest).await.unwrap();
    let later =
        i.f.hr
            .apply_job(i.f.principal.org_id, run)
            .await
            .unwrap()
            .report
            .unwrap();
    assert_eq!(later.held_rows, report.held_rows);
    let [held] = &later.held_rows[..] else {
        panic!("{:?}", later.held_rows);
    };
    assert_eq!((held.row, held.name.as_str()), (2, "Own Clerk"));
    let position = &held.deferred[0];
    assert_eq!(
        (
            position.field.as_str(),
            position.to.as_deref(),
            position.route.as_str()
        ),
        ("position", Some("Manager"), "makers_record")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_registers_themselves_a_second_time(pool: PgPool) {
    let i = importer(pool).await;
    let own = on_file(&i, "O-1", "Own Clerk").await;
    sqlx::query("UPDATE employees SET birth_date = '1990-01-02' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    link(&i, own).await;
    let rows: [&[&str]; 4] = [
        &["employee_number", "name", "birth_date", "hire_date"],
        &["N-1", "Own Clerk", "1990-01-02", "2026-01-05"],
        &["N-2", "Own Clerk", "1991-03-04", "2026-01-05"],
        &["N-3", "New Person", "1990-01-02", "2026-01-05"],
    ];
    let run = i
        .preview(
            "new.xlsx",
            &[table("New", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let seen: Vec<_> = plan
        .rows
        .iter()
        .map(|row| (row.outcome, row.refusal_code))
        .collect();
    assert_eq!(
        seen,
        [
            ("refused", Some("same_person_on_file")),
            ("insert", None),
            ("insert", None)
        ]
    );
    assert_eq!(plan.rows[0].candidates[0].employee_id, own);

    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 2);
    let left: Vec<_> = (report.skipped_rows.iter())
        .map(|row| (row.row, row.reason_code.as_deref()))
        .collect();
    assert_eq!(left, [(2, Some("same_person_on_file"))]);
}

/// A colleague may have the same name. Nobody is told that a record is their own because of that alone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_colleague_with_the_uploaders_name_is_asked_about_and_can_be_registered(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let own = on_file(&i, "O-1", "Own Clerk").await;
    let third = on_file(&i, "O-2", "Own Clerk").await;
    link(&i, own).await;
    let rows: [&[&str]; 2] = [
        &["employee_number", "name", "birth_date", "hire_date"],
        &["N-1", "Own Clerk", "1990-01-02", "2026-01-05"],
    ];
    let run = i
        .preview(
            "new.xlsx",
            &[table("New", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let row = i.dry_run(run, decisions()).await.rows.remove(0);
    assert_eq!(
        (row.outcome, row.refusal_code),
        ("unresolved_identity", None)
    );
    let mut offered: Vec<_> = (row.candidates.iter())
        .map(|person| (person.employee_id, person.basis))
        .collect();
    offered.sort_unstable();
    let mut namesakes = [(own, "name_only"), (third, "name_only")];
    namesakes.sort_unstable();
    assert_eq!(offered, namesakes);

    let plan = i.dry_run(run, as_new(&row.source_key)).await;
    assert_eq!(plan.rows[0].outcome, "insert");
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 1);
}
