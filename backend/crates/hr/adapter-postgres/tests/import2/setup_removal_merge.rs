// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a setup removal refuses by name: a person another record was merged into (one by one too),
//! and a placement that names no legal entity. Synthetic data.

use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_removal::staffed;
use crate::setup_removal_holds::{avery, cancel, standing, workplace};

/// Merges `from` into `into`, as a confirmed identity resolution does.
pub(crate) async fn merge(i: &Importer, from: Uuid, into: Uuid) {
    sqlx::query(
        "WITH merge AS (INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
           VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())) \
         UPDATE employees SET merged_into_employee_id = $3 WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(from)
    .bind(into)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_merged_into_is_not_cancelled(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let kept = avery(&i, team).await;
    merge(&i, i.person("Blair Hart").await.0, kept).await;
    let hr = &i.f.hr;
    let refused = hr
        .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
        .await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(kept)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let version = at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let one: SetupDeleteRequest =
        serde_json::from_value(json!({ "expected_updated_at": version })).unwrap();
    let refused = hr
        .setup_delete_employee(i.f.principal.clone(), kept, one)
        .await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    assert_eq!(standing(&i, kept).await, ("ACTIVE".to_owned(), Some(w)));
}

/// A migrated placement with no legal entity is refused by name, not failed on.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_placement_with_no_legal_entity_is_refused_by_name(pool: PgPool) {
    use console_hr_adapter_postgres::setup_removal::SetupRemovalRequest;
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    let elsewhere = crate::setup_removal_holds::sibling(&i, w, "Synthetic Annex").await;
    let person = i.person("Blair Hart").await.0;
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, valid_to, cause, command_id) \
         VALUES ($1, $2, NULL, $3, '2020-01-01', '2021-01-01', 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(i.org())
    .bind(person)
    .bind(w)
    .execute(&i.owner)
    .await
    .unwrap();
    let moving = SetupRemovalRequest {
        move_to_workplace_id: Some(elsewhere),
        ..crate::setup_removal::removal(workplace(w), 3)
    };
    let refused =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), moving)
            .await;
    assert_eq!(refused.unwrap_err().code, "removal_placement_unmapped");
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(w)));
}

/// A voided person's placement left live (as a record written before voids withdrew placements
/// may be) is retired as the void would have: superseded, never copied elsewhere. It never holds a
/// move or a cancel, and nothing is written for that person at the target.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_voided_persons_stale_placement_is_retired_not_moved(pool: PgPool) {
    use console_hr_adapter_postgres::setup_removal::SetupRemovalRequest;
    for cancelling in [false, true] {
        let i = importer(pool.clone()).await;
        let (w, _) = staffed(&i).await;
        let elsewhere = crate::setup_removal_holds::sibling(&i, w, "Synthetic Annex").await;
        let gone = i.person("Blair Hart").await.0;
        let at: time::OffsetDateTime =
            sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
                .bind(gone)
                .fetch_one(&i.owner)
                .await
                .unwrap();
        let version = at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let one: SetupDeleteRequest =
            serde_json::from_value(json!({ "expected_updated_at": version })).unwrap();
        (i.f.hr
            .setup_delete_employee(i.f.principal.clone(), gone, one))
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, \
               workplace_id, valid_from, cause, actor_id, command_id) \
             SELECT org_id, $2, legal_entity_id, id, '2023-01-02', 'CORRECTION', $3, \
               gen_random_uuid() FROM workplaces WHERE org_id = $1 AND id = $4",
        )
        .bind(i.org())
        .bind(gone)
        .bind(*i.f.principal.user_id.as_uuid())
        .bind(w)
        .execute(&i.owner)
        .await
        .unwrap();
        let body = if cancelling {
            crate::setup_removal_holds::cancel(workplace(w), 2)
        } else {
            SetupRemovalRequest {
                move_to_workplace_id: Some(elsewhere),
                ..crate::setup_removal::removal(workplace(w), 2)
            }
        };
        let done =
            i.f.hr
                .setup_remove_place(i.f.principal.clone(), body)
                .await
                .unwrap();
        assert_eq!(
            (done.moved, done.cancelled),
            if cancelling { (0, 2) } else { (2, 0) }
        );
        let live_at_w = i
            .count(&format!(
                "SELECT count(*) FROM employment_assignments \
                  WHERE org_id = $1 AND workplace_id = '{w}' AND superseded_at IS NULL"
            ))
            .await;
        assert_eq!(live_at_w, 0);
        let written = i
            .count(&format!(
                "SELECT count(*) FROM employment_assignments \
                  WHERE org_id = $1 AND employee_id = '{gone}' AND workplace_id = '{elsewhere}'"
            ))
            .await;
        assert_eq!(written, 0);
        // The removal's audit counts the retired placement apart from the people.
        let retired = i
            .count(
                "SELECT (after_snap->>'retired_placements')::bigint FROM audit_events \
                  WHERE org_id = $1 AND action = 'org.setup_removal'",
            )
            .await;
        assert_eq!(retired, 1);
    }
}
