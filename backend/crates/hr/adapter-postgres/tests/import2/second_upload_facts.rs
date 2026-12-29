// SPDX-License-Identifier: LicenseRef-Proprietary
//! A second upload over the facts of the register: the uploader's own, and what fills in or replaces.

use super::*;

/// The uploader's own row: the import writes nothing on it, their first registration number neither. Every difference is
/// held for someone else, never called unreadable.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_uploaders_own_facts_are_held_for_someone_else(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    sqlx::query(
        "WITH own AS (INSERT INTO employees (org_id, name, company, employee_number, employment_status, hire_date, source_filename, source_sheet, source_row, source_key) \
           VALUES ($1, 'Synthetic Own', 'x', 'B-1', 'ACTIVE', '2024-03-04', 'f', 's', 1, 'own') RETURNING id) \
         UPDATE users SET employee_id = own.id FROM own WHERE users.id = $2",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let own: &[(&str, &str)] = &[
        ("name", "Synthetic Own"),
        ("employee_number", "B-1"),
        ("hire_date", "2024-03-04"),
        ("nationality", "Japan"),
        ("address", "Seoul Gangnam-gu Teheran-ro 1"),
    ];
    let run = (i.preview(
        "f.xlsx",
        &[roster(&[own])],
        &WorkbookMappingRequest::default(),
    ))
    .await
    .unwrap()
    .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let row = &plan.rows[0];
    let held: Vec<_> = (row.deferred.iter())
        .map(|d| (d.field, d.to.as_deref(), d.route))
        .collect();
    assert_eq!(
        held,
        [
            // The registration number says it, and the record has none.
            ("birth_date", Some("1960-10-02"), "own_record"),
            ("nationality", Some("JP"), "own_record"),
            ("address", None, "own_record"),
            ("rrn", None, "own_record")
        ]
    );
    assert_eq!(
        (row.outcome, row.staged_facts.as_slice()),
        ("unchanged", &[][..])
    );
    assert_eq!(
        said(&plan),
        [
            "2 deferred_change:address",
            "2 deferred_change:birth_date",
            "2 deferred_change:nationality",
            "2 deferred_change:rrn"
        ]
    );
    i.apply(run, &plan.dry_run_digest).await.unwrap();
}

/// The guide's word for a home address, an email and a note, which the planner weighs apart, is
/// what the import does with them: over a recorded value, and where none is recorded.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_address_an_email_and_a_note_do_what_the_guide_says(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit("Sales").await;
    i.load("first.xlsx", &[roster(&[FIRST, SECOND])], decisions())
        .await;
    let before = recorded(&i).await;
    let given = [
        ("address", "Seoul Jongno-gu Jong-ro 2"),
        ("personal_email", "two@example.com"),
        ("register_note", "Prefers days"),
    ];
    let one = [&FIRST[..3], &given].concat();
    let two = [&SECOND[..3], &given].concat();
    i.load("second.xlsx", &[roster(&[&one, &two])], decisions())
        .await;
    let after = recorded(&i).await;
    for (key, at) in [
        ("address", "/address"),
        ("personal_email", "/facts/personal_email"),
        ("register_note", "/register/register_note"),
    ] {
        let changed = |number: &str| before[number].pointer(at) != after[number].pointer(at);
        let column = form_spec().columns.iter().find(|c| c.key == key).unwrap();
        let does = match (changed("S-1"), changed("S-2")) {
            (true, true) => Again::Changes,
            (false, true) => Again::Once,
            (false, false) => Again::Stays,
            (true, false) => panic!("{key}: only a recorded value is written"),
        };
        assert_eq!(does, column.again, "{key}");
    }
}
