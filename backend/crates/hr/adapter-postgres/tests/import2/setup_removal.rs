// SPDX-License-Identifier: LicenseRef-Proprietary
//! During setup a department, workplace or legal entity goes with the people still in it: a
//! department's people wait unplaced under its name; a workplace's people move to another
//! workplace or have their registrations cancelled. The dialog's count must still hold, and
//! nothing runs after go-live. People and numbers are synthetic.

use console_hr_adapter_postgres::setup_removal::{SetupRemovalPlace, SetupRemovalRequest};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{ENTITY, SITE, department, roster, set_up};
use crate::harness::{Importer, importer};

/// The entity and its workplace with "Synthetic Team", and the labelled roster applied: Avery
/// in that team, Blair with none, Casey in a team the file creates. `(workplace, team)`.
pub(crate) async fn staffed(i: &Importer) -> (Uuid, Uuid) {
    let (workplace, store) = set_up(i, SITE).await;
    let team = department(i, &store, "Synthetic Team", workplace).await;
    let run = (i.preview(
        "labelled.xlsx",
        &[roster(ENTITY, SITE)],
        &WorkbookMappingRequest::default(),
    ))
    .await
    .unwrap()
    .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    (workplace, team)
}

/// The version a department's removal names: the one the dialog read.
pub(crate) async fn version(i: &Importer, unit: Uuid) -> Option<i32> {
    sqlx::query_scalar("SELECT max(version)::int4 FROM org_unit_revisions WHERE org_unit_id = $1")
        .bind(unit)
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

pub(crate) fn removal(at: SetupRemovalPlace, people: i64) -> SetupRemovalRequest {
    SetupRemovalRequest {
        org_unit_id: at.org_unit_id,
        workplace_id: at.workplace_id,
        legal_entity_id: at.legal_entity_id,
        expected_version: None,
        people,
        move_to_workplace_id: None,
        cancel_registrations: false,
        register_kept: false,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_goes_and_its_people_wait_unplaced_under_its_name(pool: PgPool) {
    let i = importer(pool).await;
    let (_, team) = staffed(&i).await;
    let at = SetupRemovalPlace {
        org_unit_id: Some(team),
        ..SetupRemovalPlace::default()
    };
    let read =
        i.f.hr
            .setup_removal_people(&i.f.principal, at)
            .await
            .unwrap();
    assert_eq!((read.people, read.scheduled_in), (1, 0));
    let unversioned =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), removal(at, 1))
            .await;
    assert_eq!(
        unversioned.unwrap_err().status,
        http::StatusCode::UNPROCESSABLE_ENTITY
    );
    let v = version(&i, team).await;
    let stale = SetupRemovalRequest {
        expected_version: v,
        ..removal(at, 2)
    };
    let stale =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), stale)
            .await;
    assert_eq!(stale.unwrap_err().code, "removal_people_changed");
    let versioned = SetupRemovalRequest {
        expected_version: v,
        ..removal(at, 1)
    };
    let done = (i.f.hr.setup_remove_place(i.f.principal.clone(), versioned))
        .await
        .unwrap();
    assert_eq!((done.unplaced, done.moved, done.cancelled), (1, 0, 0));
    let waiting = i
        .count(
            "SELECT count(*) FROM employees WHERE org_id = $1 AND org_unit_id IS NULL \
               AND org_unit IS NULL AND source_metadata->>'unresolved_org_unit' = 'Synthetic Team'",
        )
        .await;
    assert_eq!(waiting, 1);
    let dissolved = i
        .count(&format!(
            "SELECT count(*) FROM org_unit_revisions r WHERE r.org_id = $1 AND r.org_unit_id = '{team}' \
               AND r.attributes->>'status' = 'dissolved'"
        ))
        .await;
    assert_eq!(dissolved, 1);
    i.operating().await;
    let late = i.f.hr.setup_removal_people(&i.f.principal, at).await;
    assert_eq!(late.unwrap_err().code, "phase_not_setup");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplaces_people_move_to_another_and_arrive_unplaced(pool: PgPool) {
    let i = importer(pool).await;
    let (workplace, _) = staffed(&i).await;
    let elsewhere = crate::setup_removal_holds::sibling(&i, workplace, "Synthetic Annex").await;
    let at = SetupRemovalPlace {
        workplace_id: Some(workplace),
        ..SetupRemovalPlace::default()
    };
    let read =
        i.f.hr
            .setup_removal_people(&i.f.principal, at)
            .await
            .unwrap();
    assert_eq!(read.people, 3);
    let undecided =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), removal(at, 3))
            .await;
    assert_eq!(undecided.unwrap_err().code, "removal_choice_required");
    let into_itself = SetupRemovalRequest {
        move_to_workplace_id: Some(workplace),
        ..removal(at, 3)
    };
    let refused =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), into_itself)
            .await;
    assert_eq!(
        refused.unwrap_err().status,
        http::StatusCode::UNPROCESSABLE_ENTITY
    );
    let moving = SetupRemovalRequest {
        move_to_workplace_id: Some(elsewhere),
        ..removal(at, 3)
    };
    // Everyone seated in a unit of the workplace (its departments, or its own unit) is unseated.
    let seated = i
        .count("SELECT count(*) FROM employees WHERE org_id = $1 AND org_unit_id IS NOT NULL")
        .await;
    let done =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), moving)
            .await
            .unwrap();
    assert_eq!((done.moved, done.unplaced, done.cancelled), (3, seated, 0));
    // As the screens read it: all three are placed today at the other workplace, under its legal entity.
    let there = i
        .count(&format!(
            "SELECT count(*) FROM employment_current_placements p JOIN workplaces w ON w.id = p.workplace_id \
              WHERE p.org_id = $1 AND p.workplace_id = '{elsewhere}' AND p.legal_entity_id = w.legal_entity_id"
        ))
        .await;
    assert_eq!(there, 3);
    let unplaced = i
        .count("SELECT count(*) FROM employment_unplaced_people WHERE org_id = $1")
        .await;
    assert_eq!(unplaced, 0);
    // Those who had a department wait under its name; the one who had none waits with no name.
    let named = i
        .count(
            "SELECT count(*) FROM employees WHERE org_id = $1 AND org_unit_id IS NULL \
               AND source_metadata->>'unresolved_org_unit' IN ('Synthetic Team', 'Synthetic New Team')",
        )
        .await;
    assert_eq!(named, 2);
    let nameless = i
        .count(
            "SELECT count(*) FROM employees WHERE org_id = $1 AND org_unit_id IS NULL \
               AND NOT source_metadata ? 'unresolved_org_unit'",
        )
        .await;
    assert_eq!(nameless, 1);
    let voided = i
        .count(&format!(
            "SELECT count(*) FROM workplaces WHERE org_id = $1 AND id = '{workplace}' AND voided_at IS NOT NULL"
        ))
        .await;
    assert_eq!(voided, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_goes_with_its_registrations_cancelled(pool: PgPool) {
    let i = importer(pool).await;
    let (workplace, _) = staffed(&i).await;
    let entity: Uuid = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
        .bind(workplace)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let at = SetupRemovalPlace {
        legal_entity_id: Some(entity),
        ..SetupRemovalPlace::default()
    };
    // One left a month ago, inside the register period: in setup nothing asks about the register.
    sqlx::query(
        "UPDATE employees SET employment_status = 'EXITED', \
         exit_date = to_char((now() AT TIME ZONE 'Asia/Seoul')::date - 30, 'YYYY-MM-DD') \
          WHERE org_id = $1 AND name = 'Blair Hart'",
    )
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    let cancel = SetupRemovalRequest {
        cancel_registrations: true,
        ..removal(at, 3)
    };
    let done =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), cancel)
            .await
            .unwrap();
    assert_eq!((done.cancelled, done.moved), (3, 0));
    let after: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'org.setup_removal'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(after["register_kept_basis"], "setup_phase");
    assert_eq!(after["inside_register_period"], 1);
    let left = i
        .count("SELECT count(*) FROM employees WHERE org_id = $1 AND employment_status <> 'VOIDED'")
        .await;
    assert_eq!(left, 0);
    let voided = i
        .count(&format!(
            "SELECT count(*) FROM legal_entities WHERE org_id = $1 AND id = '{entity}' AND voided_at IS NOT NULL"
        ))
        .await;
    assert_eq!(voided, 1);
}

/// The people's door is not enough: a workplace goes only with the right to manage legal entities,
/// as on the organisation screens (asked before the phase, so this holder is refused, not told
/// the tenant has gone live).
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_directory_manager_alone_does_not_remove_a_workplace(pool: PgPool) {
    use console_kernel_core::BranchScope;
    use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Role};
    let i = importer(pool).await;
    let (workplace, _) = staffed(&i).await;
    let mut member = i.f.principal.clone();
    member.roles = [Role::Member].into();
    let directory = member.with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
        Feature::EmployeeDirectoryManage,
        PermissionLevel::Allow,
        BranchScope::All,
    )]);
    // The people-directory door opens for this caller: the refusal below is the legal-entity door.
    i.f.hr.change_sets(directory.clone()).await.unwrap();
    let at = SetupRemovalPlace {
        workplace_id: Some(workplace),
        ..SetupRemovalPlace::default()
    };
    let cancel = SetupRemovalRequest {
        cancel_registrations: true,
        ..removal(at, 3)
    };
    let refused =
        i.f.hr
            .setup_remove_place(directory, cancel)
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    let left = "SELECT count(*) FROM employees WHERE org_id = $1 AND employment_status <> 'VOIDED'";
    assert_eq!(i.count(left).await, 3);
}

/// Someone placed at the workplace earlier and elsewhere now keeps where they are; only their
/// history there moves with the others.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_takes_the_history_of_someone_who_has_moved_on(pool: PgPool) {
    use crate::setup_removal_holds::{avery, sibling, standing, workplace};
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let (v, elsewhere) = (
        sibling(&i, w, "Synthetic Annex").await,
        sibling(&i, w, "Synthetic Depot").await,
    );
    let person = avery(&i, team).await;
    let on = time::OffsetDateTime::now_utc().date() - time::Duration::days(3);
    let body = serde_json::from_value(serde_json::json!({
        "event_type": "TRANSFER", "effective_date": on.to_string(), "to_workplace_id": v,
        "comment": "synthetic",
    }))
    .unwrap();
    let key = uuid::Uuid::new_v4().to_string();
    (i.f.hr
        .record_lifecycle_event(i.f.principal.clone(), person, key, body))
    .await
    .unwrap();
    let moving = SetupRemovalRequest {
        move_to_workplace_id: Some(elsewhere),
        ..removal(workplace(w), 3)
    };
    let done =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), moving)
            .await
            .unwrap();
    assert_eq!(done.moved, 3);
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(v)));
    let left = i
        .count(&format!(
            "SELECT count(*) FROM employment_assignments \
              WHERE org_id = $1 AND workplace_id = '{w}' AND superseded_at IS NULL"
        ))
        .await;
    assert_eq!(left, 0);
}
