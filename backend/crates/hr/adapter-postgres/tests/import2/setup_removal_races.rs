// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup removal against writes that commit while it waits for its people. Synthetic data.

use console_entity_adapter_postgres::employment_moves::{MoveTarget, MoveWrite, move_in_tx};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_removal::staffed;
use crate::setup_removal_holds::{avery, cancel, sibling, standing, workplace};

/// Commits `gate` once some other session waits on a row lock in this database.
pub(crate) async fn release_when_waited(i: &Importer, gate: sqlx::Transaction<'_, sqlx::Postgres>) {
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
              WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&i.owner)
        .await
        .unwrap();
        if waiting > 0 {
            return gate.commit().await.unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("nothing waited on the gate's lock");
}

/// A transfer out of W commits while the cancel of W waits for the person's row: the cancel sees
/// it and refuses, and the person stays at V.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_committed_while_a_cancel_waits_is_seen(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let v = sibling(&i, w, "Synthetic Annex").await;
    let person = avery(&i, team).await;
    let entity: Uuid = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
        .bind(v)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    // As the lifecycle writer does: the person's row first, then the move, in one transaction.
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE id = $1 FOR UPDATE")
        .bind(person)
        .execute(gate.as_mut())
        .await
        .unwrap();
    let write = MoveWrite {
        org_id: i.org(),
        employee_id: person,
        actor_id: *i.f.principal.user_id.as_uuid(),
        command_id: Uuid::new_v4(),
    };
    let to = MoveTarget {
        legal_entity_id: entity,
        workplace_id: v,
        group_transfer_id: None,
    };
    let on = time::OffsetDateTime::now_utc().date() - time::Duration::days(3);
    move_in_tx(gate.as_mut(), write, to, on).await.unwrap();
    let cancelling =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3));
    let (cancelled, ()) = tokio::join!(cancelling, release_when_waited(&i, gate));
    assert_eq!(
        cancelled.unwrap_err().code,
        "removal_person_placed_elsewhere"
    );
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(v)));
}

/// An apply takes the tenant's recording lock before it writes anything, its queued job included,
/// so a removal that checked for an apply is never overtaken by one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_apply_waits_for_the_recording_lock_before_it_queues(pool: PgPool) {
    use crate::file_place::{SITE, set_up};
    use crate::harness::table;
    use console_hr_domain::import::detect::WorkbookMappingRequest;
    let i = importer(pool).await;
    set_up(&i, SITE).await;
    let rows: [&[&str]; 2] = [
        &["Employee Name", "Hire Date", "Workplace"],
        &["Avery Stone", "2024-03-04", SITE],
    ];
    let sheet = [table("Roster", 0, &rows)];
    let mapping = WorkbookMappingRequest::default();
    let run = i
        .preview("race.xlsx", &sheet, &mapping)
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, crate::harness::decisions()).await;
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", i.org()))
        .execute(gate.as_mut())
        .await
        .unwrap();
    let release = async {
        for _ in 0..200 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                  WHERE datname = current_database() AND wait_event = 'advisory'",
            )
            .fetch_one(&i.owner)
            .await
            .unwrap();
            if waiting > 0 {
                let job: Option<String> = sqlx::query_scalar(
                    "SELECT apply_job->>'state' FROM data_import_runs WHERE id = $1",
                )
                .bind(run)
                .fetch_one(&i.owner)
                .await
                .unwrap();
                assert_eq!(job, None, "the apply queued before it took the lock");
                return gate.commit().await.unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the apply did not wait for the recording lock");
    };
    let (applied, ()) = tokio::join!(i.apply(run, &plan.dry_run_digest), release);
    applied.unwrap();
}

/// Only an applied run's rollback ever runs: a queued one left on another run holds nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_stale_queued_rollback_on_an_unapplied_run_holds_nothing(pool: PgPool) {
    use crate::harness::table;
    use console_hr_domain::import::detect::WorkbookMappingRequest;
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    let rows: [&[&str]; 2] = [&["Employee Name"], &["Quinn Later"]];
    let sheet = [table("Roster", 0, &rows)];
    let mapping = WorkbookMappingRequest::default();
    let previewed = i
        .preview("later.xlsx", &sheet, &mapping)
        .await
        .unwrap()
        .run_id;
    sqlx::query(
        "UPDATE data_import_runs SET rollback_job = '{\"state\": \"queued\"}' \
          WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(previewed)
    .execute(&i.owner)
    .await
    .unwrap();
    let read =
        i.f.hr
            .setup_removal_people(&i.f.principal, workplace(w))
            .await;
    assert_eq!(read.unwrap().people, 3);
}

/// The apply driver takes the recording lock before it writes anything: while it waits on the
/// lock, its transaction has written no person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_apply_driver_takes_the_recording_lock_before_it_writes(pool: PgPool) {
    use crate::file_place::{SITE, set_up};
    use crate::harness::{table, with_driver_slot};
    use console_hr_adapter_postgres::import::apply_drive::Started;
    use console_hr_adapter_postgres::import::types::EmployeeImportApplyRequest;
    use console_hr_domain::import::detect::WorkbookMappingRequest;
    let i = importer(pool).await;
    set_up(&i, SITE).await;
    let rows: [&[&str]; 2] = [
        &["Employee Name", "Hire Date", "Workplace"],
        &["Avery Stone", "2024-03-04", SITE],
    ];
    let sheet = [table("Roster", 0, &rows)];
    let mapping = WorkbookMappingRequest::default();
    let run = i
        .preview("drive.xlsx", &sheet, &mapping)
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, crate::harness::decisions()).await;
    let body = EmployeeImportApplyRequest {
        dry_run_digest: plan.dry_run_digest,
        skip_unresolved: false,
    };
    let started = i.f.hr.start_apply(i.f.principal.clone(), run, body).await;
    assert!(matches!(started.unwrap(), Started::Job(_)));
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", i.org()))
        .execute(gate.as_mut())
        .await
        .unwrap();
    let release = async {
        for _ in 0..200 {
            // Writing a person takes RowExclusiveLock on employees until commit.
            let wrote: Option<bool> = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks l JOIN pg_class c ON c.oid = l.relation \
                    WHERE l.pid = a.pid AND c.relname = 'employees' AND l.mode = 'RowExclusiveLock') \
                   FROM pg_stat_activity a \
                  WHERE a.datname = current_database() AND a.wait_event = 'advisory'",
            )
            .fetch_optional(&i.owner)
            .await
            .unwrap();
            if let Some(wrote) = wrote {
                assert!(!wrote, "the driver wrote before it took the recording lock");
                return gate.commit().await.unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the apply driver did not wait for the recording lock");
    };
    let driving =
        i.f.hr
            .drive_apply(Some(i.store.clone()), i.f.principal.org_id, run);
    let (driven, ()) = tokio::join!(with_driver_slot(driving), release);
    assert_eq!(driven.unwrap().inserted, 1);
}

/// Someone placed at the workplace after the removal counted its people was neither locked nor
/// counted: the re-point refuses rather than move them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_re_point_moves_only_the_people_the_removal_counted(pool: PgPool) {
    use console_entity_adapter_postgres::PgEntityError;
    use console_entity_adapter_postgres::setup_removal::{RemovedPlace, repoint_placements_in_tx};
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    let elsewhere = crate::setup_removal_holds::sibling(&i, w, "Synthetic Annex").await;
    let counted: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM employees WHERE org_id = $1 AND name <> 'Blair Hart'")
            .bind(i.org())
            .fetch_all(&i.owner)
            .await
            .unwrap();
    let actor = crate::entity_fixture::cmd(&crate::file_place::actor(&i));
    let mut tx = i.owner.begin().await.unwrap();
    let place = RemovedPlace::Workplace(w);
    let moved = repoint_placements_in_tx(&mut tx, &actor, place, elsewhere, &counted).await;
    match moved {
        Err(PgEntityError::Refused(r)) => assert_eq!(r.code, "removal_people_changed"),
        other => panic!("moved someone the removal did not count: {other:?}"),
    }
}

/// A removal waits out a short holder of the recording lock (a number being recorded, an apply
/// starting), and is refused once a holder keeps it past two seconds (an apply holds it for its
/// whole transaction, longer than a request may wait).
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_removal_waits_two_seconds_for_the_recording_lock(pool: PgPool) {
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    let hold = || async {
        let mut gate = i.owner.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("employee_rrn:{}", i.org()))
            .execute(gate.as_mut())
            .await
            .unwrap();
        gate
    };
    let gate = hold().await;
    let start = std::time::Instant::now();
    let removing =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3));
    let refused = tokio::time::timeout(std::time::Duration::from_secs(10), removing)
        .await
        .expect("the removal waited past its bound");
    assert_eq!(refused.unwrap_err().code, "import_applying");
    assert!(start.elapsed() >= std::time::Duration::from_millis(1500));
    gate.rollback().await.unwrap();
    let gate = hold().await;
    let release = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        gate.commit().await.unwrap();
    };
    let removing =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3));
    let (removed, ()) = tokio::join!(removing, release);
    assert_eq!(removed.unwrap().cancelled, 3);
}
