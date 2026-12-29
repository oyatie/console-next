// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a setup removal refuses by name: a person another record was merged into (one by one too)
//! while that record stays, and a placement that names no legal entity. Synthetic data.

use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_org::{dry, roster};
use crate::setup_removal::staffed;
use crate::setup_removal_holds::{avery, cancel, standing, workplace};

/// Merges `from` into `into`, as a confirmed identity resolution does: its row, and nothing on
/// the person.
pub(crate) async fn merge(i: &Importer, from: Uuid, into: Uuid) {
    sqlx::query(
        "INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
         VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())",
    )
    .bind(i.org())
    .bind(from)
    .bind(into)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
}

/// The delete of one person, naming the version the screen read.
async fn as_read(i: &Importer, person: Uuid) -> SetupDeleteRequest {
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(person)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let version = at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    serde_json::from_value(json!({ "expected_updated_at": version })).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_merged_into_is_not_cancelled_while_the_other_record_stays(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    // The first legal entity's workplace has persons 1 and 2, the second's 3 and 4.
    let (kept, ..) = i.person("Synthetic Person 1").await;
    let (duplicate, ..) = i.person("Synthetic Person 3").await;
    merge(&i, duplicate, kept).await;
    let (_, Some(w)) = standing(&i, kept).await else {
        panic!("person 1 is placed")
    };
    let hr = &i.f.hr;
    let who = || i.f.principal.clone();
    let refused = hr.setup_remove_place(who(), cancel(workplace(w), 2)).await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    let refused = hr
        .setup_delete_employee(who(), kept, as_read(&i, kept).await)
        .await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    assert_eq!(standing(&i, kept).await, ("ACTIVE".to_owned(), Some(w)));

    // The duplicate gone, nothing holds the person it was merged into.
    hr.setup_delete_employee(who(), duplicate, as_read(&i, duplicate).await)
        .await
        .unwrap();
    let done = hr
        .setup_remove_place(who(), cancel(workplace(w), 2))
        .await
        .unwrap();
    assert_eq!(done.cancelled, 2);
}

/// Both records at the workplace go together, whichever id is first.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn merged_records_at_one_workplace_go_with_it(pool: PgPool) {
    for kept_first in [true, false] {
        let i = importer(pool.clone()).await;
        let (w, team) = staffed(&i).await;
        let mut pair = [avery(&i, team).await, i.person("Blair Hart").await.0];
        pair.sort();
        if !kept_first {
            pair.reverse();
        }
        merge(&i, pair[1], pair[0]).await;
        let done =
            i.f.hr
                .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
                .await
                .unwrap();
        assert_eq!(done.cancelled, 3, "kept first: {kept_first}");
    }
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
        let one = as_read(&i, gone).await;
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
