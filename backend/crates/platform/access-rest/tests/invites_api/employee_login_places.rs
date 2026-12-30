// SPDX-License-Identifier: LicenseRef-Proprietary
//! The workplace beside a name, by which the slips are sorted and handed out.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sheet_names_and_sorts_by_where_each_person_works_today(pool: PgPool) {
    let mut w = world(pool).await;
    for (place, name) in [(w.wp_a, "East site"), (w.wp_b, "West site")] {
        sqlx::query(
            "INSERT INTO workplace_revisions (org_id, workplace_id, version, command_id, effective_from, name, status, \
                    change_mode, reason_code, payload_digest, settings_snapshot) \
             VALUES ($1, $2, 1, gen_random_uuid(), '2020-01-01', $3, 'CONTINUING', 'MIGRATION', 'SEED', \
                    decode(repeat('00', 32), 'hex'), '{}')",
        )
        .bind(w.org)
        .bind(place)
        .bind(name)
        .execute(&w.owner)
        .await
        .unwrap();
    }
    let moved = employee(&w, "Moved", None).await;
    let unplaced = employee(&w, "Unplaced", None).await;
    let stays = employee(&w, "Stays", None).await;
    sqlx::query("UPDATE employees SET worksite_name = 'Old name of a place' WHERE id = ANY($1)")
        .bind([moved, unplaced, stays])
        .execute(&w.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, valid_to, cause, \
                command_id) \
         VALUES ($1, $2, $4, $5, '2024-01-01', '2025-01-01', 'MIGRATION', gen_random_uuid()), \
                ($1, $2, $6, $7, '2025-01-01', NULL, 'MIGRATION', gen_random_uuid()), \
                ($1, $3, $4, $5, '2024-01-01', NULL, 'MIGRATION', gen_random_uuid())",
    )
    .bind(w.org)
    .bind(moved)
    .bind(stays)
    .bind(w.le_a)
    .bind(w.wp_a)
    .bind(w.le_b)
    .bind(w.wp_b)
    .execute(&w.owner)
    .await
    .unwrap();

    let list =
        json!([{ "employee_id": moved }, { "employee_id": unplaced }, { "employee_id": stays }]);
    let (st, out) = send(&mut w, list, "logins-by-place-0001-key").await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let sheet: Vec<_> = (out["issued"].as_array().unwrap().iter())
        .map(|row| (row["workplace"].clone(), row["name"].clone()))
        .collect();
    let row = |place: &str, name: &str| (json!(place), json!(name));
    assert_eq!(
        sheet,
        [
            row("East site", "Stays"),
            row("Old name of a place", "Unplaced"),
            row("West site", "Moved"),
        ]
    );
}
