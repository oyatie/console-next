// SPDX-License-Identifier: LicenseRef-Proprietary
//! The undo of an import leaves the own line of whoever asks for it, and of whoever decides it,
//! as it is; so do the import's crews and home workplaces. The sole operations account passes, flagged.
use super::rollback_home_branch::{branches, stage, workplace};
use super::*;
use crate::harness::Importer;
use crate::own_row::{link, on_file, plan, record};
use crate::own_row_makers::sign_in;
use console_hr_adapter_postgres::import::rollback::RollbackPreview;

const FLAGGED: &str = "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'authz.own_record.break_glass'";

pub(super) async fn applied_to(i: &Importer, people: &[(&str, &str)]) -> (Uuid, Vec<Uuid>) {
    let mut ids = Vec::new();
    for (number, name) in people {
        ids.push(on_file(i, number, name).await);
    }
    let (run, dry) = plan(i, people).await;
    i.apply(run, &dry.dry_run_digest).await.unwrap();
    (run, ids)
}

pub(super) async fn seen(i: &Importer, run: Uuid) -> RollbackPreview {
    let principal = i.f.principal.clone();
    i.f.hr
        .preview_import_rollback(principal, run)
        .await
        .unwrap()
}

/// The facts of a record without the ledger, which an undo adds to.
async fn facts(i: &Importer, employee: Uuid) -> serde_json::Value {
    let mut facts = record(i, employee).await;
    facts.as_object_mut().unwrap().remove("corrections");
    facts
}

fn people(rows: &[console_hr_domain::import::rollback::InverseRow]) -> Vec<Uuid> {
    rows.iter().map(|row| row.employee_id).collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_own_line_of_whoever_undoes_stays_with_everything_the_import_wrote(pool: PgPool) {
    let i = importer(pool).await;
    let (run, ids) = applied_to(&i, &[("U-1", "Own Person"), ("U-2", "Other Person")]).await;
    link(&i, ids[0]).await;
    let written = record(&i, ids[0]).await;
    assert_eq!(
        (&written["position"], &written["rrn"]),
        (&"Manager".into(), &true.into())
    );

    let shown = seen(&i, run).await;
    assert_eq!(
        (people(&shown.rows), people(&shown.own_rows)),
        (vec![ids[1]], vec![ids[0]])
    );
    let named = &shown.own_rows[0].fields;
    assert!(named.iter().any(|f| f.field == "position"), "{named:?}");
    i.f.hr
        .rollback_import(
            i.f.principal.clone(),
            run,
            command(&shown.preview_digest),
            None,
            SOLO,
        )
        .await
        .unwrap();

    assert_eq!(record(&i, ids[0]).await, written);
    let untouched = on_file(&i, "U-3", "Never Imported").await;
    assert_eq!(facts(&i, ids[1]).await, facts(&i, untouched).await);
}

/// A colleague's list changed the position of whoever takes that list back, and no second
/// person is asked: a passkey alone does not change one's own record back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn undoing_a_colleagues_import_leaves_ones_own_line_as_imported(pool: PgPool) {
    let mut i = importer(pool).await;
    let list = [("U-1", "Own Person"), ("U-2", "Other Person")];
    let (run, ids) = applied_to(&i, &list).await;
    let colleague = i.f.principal.user_id;
    sign_in(&mut i, "Undoing Clerk").await;
    link(&i, ids[0]).await;
    let made: (Uuid, Uuid) = sqlx::query_as(
        "SELECT created_by, applied_by FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(run)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(made, (*colleague.as_uuid(), *colleague.as_uuid()));
    let written = record(&i, ids[0]).await;
    assert_eq!(written["position"], "Manager");

    let shown = seen(&i, run).await;
    assert_eq!(
        (people(&shown.rows), people(&shown.own_rows)),
        (vec![ids[1]], vec![ids[0]])
    );
    let ask = command(&shown.preview_digest);
    let done =
        i.f.hr
            .rollback_import(i.f.principal.clone(), run, ask, None, SOLO)
            .await
            .unwrap();
    assert_eq!(
        (done.status.as_str(), done.request_id),
        ("ROLLED_BACK", None)
    );

    assert_eq!(record(&i, ids[0]).await, written);
    assert_eq!(record(&i, ids[1]).await["position"], "Assistant");
    assert_eq!(i.count(FLAGGED).await, 0);
}

/// A new name on the person, before it is copied onto their employment record.
async fn rename(i: &Importer, employee: Uuid, name: &str) {
    let mut tx = i.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let written = sqlx::query(
        "INSERT INTO person_revisions (org_id, person_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         SELECT b.org_id, b.person_id, COALESCE(max(r.version), 0) + 1, gen_random_uuid(), $3, \
                decode(repeat('00', 32), 'hex'), jsonb_build_object('legal_name', $4::text), '{}' \
         FROM employee_person_bindings b LEFT JOIN person_revisions r USING (org_id, person_id) \
         WHERE b.org_id = $1 AND b.employee_id = $2 GROUP BY b.org_id, b.person_id",
    )
    .bind(i.org())
    .bind(employee)
    .bind(i.f.principal.user_id.as_uuid())
    .bind(name)
    .execute(tx.as_mut())
    .await
    .unwrap();
    assert_eq!(written.rows_affected(), 1);
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_decides_an_undo_leaves_their_own_line_beside_the_one_of_who_asked(pool: PgPool) {
    let i = importer(pool).await;
    let list = [
        ("U-1", "Asking Person"),
        ("U-2", "Deciding Person"),
        ("U-3", "Third Person"),
    ];
    let (run, ids) = applied_to(&i, &list).await;
    link(&i, ids[0]).await;
    operating(&i, true).await;
    let holders = console_hr_adapter_postgres::corrections::SecondPersonContext {
        other_eligible_holders: 1,
        routed: true,
        ..SOLO
    };
    let shown = seen(&i, run).await;
    assert_eq!(shown.blockers, []);
    let asked =
        i.f.hr
            .rollback_import(
                i.f.principal.clone(),
                run,
                command(&shown.preview_digest),
                None,
                holders,
            )
            .await
            .unwrap();
    let mut decider = i.f.principal.clone();
    decider.user_id = console_kernel_core::UserId::new();
    sqlx::query("INSERT INTO users (id,display_name,roles,org_id,employee_id) VALUES ($1,'Deciding Person',ARRAY['SUPER_ADMIN'],$2,$3)")
        .bind(decider.user_id.as_uuid()).bind(i.org()).bind(ids[1]).execute(&i.owner).await.unwrap();
    let decision = serde_json::json!({"decision": "APPLY", "reason_code": "CONFIRMED"});
    let decision = serde_json::from_value(decision).unwrap();
    i.f.hr
        .decide_change_request(decider, asked.request_id.unwrap(), decision, holders)
        .await
        .unwrap();
    // Everybody who opens the run reads whose lines are still to be changed, by the name they go by now.
    rename(&i, ids[0], "Present Person").await;
    let record_of_run = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
    let left = (record_of_run.rollback.left.iter()).map(|p| (p.id, p.name.as_deref()));
    assert_eq!(
        left.collect::<Vec<_>>(),
        [
            (ids[1], Some("Deciding Person")),
            (ids[0], Some("Present Person"))
        ]
    );
    let mut positions = Vec::new();
    for id in ids {
        positions.push(record(&i, id).await["position"].clone());
    }
    assert_eq!(positions, ["Manager", "Manager", "Assistant"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_of_ones_own_line_alone_is_undone_by_somebody_else(pool: PgPool) {
    let i = importer(pool).await;
    let (run, ids) = applied_to(&i, &[("U-1", "Own Person")]).await;
    link(&i, ids[0]).await;
    let shown = seen(&i, run).await;
    assert_eq!(
        (shown.rows.len(), shown.own_rows.len(), shown.allowed.len()),
        (0, 1, 0)
    );
    let ask = command(&shown.preview_digest);
    assert_refused(&i, run, ask, SOLO, 403, "own_record_forbidden").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sole_administrator_undoes_their_own_line_flagged(pool: PgPool) {
    let mut i = importer(pool).await;
    let (run, ids) = applied_to(&i, &[("U-1", "Sole Admin"), ("U-2", "Other Person")]).await;
    link(&i, ids[0]).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    i.f.principal = i.f.principal.clone().with_tenant_ops(true);
    let shown = seen(&i, run).await;
    assert_eq!((shown.rows.len(), shown.own_rows.len()), (2, 0));
    i.f.hr
        .rollback_import(
            i.f.principal.clone(),
            run,
            command(&shown.preview_digest),
            None,
            SOLO,
        )
        .await
        .unwrap();
    assert_eq!(record(&i, ids[0]).await["position"], "Assistant");
    assert_eq!(i.count(FLAGGED).await, 1);
    let of_run = format!("{FLAGGED} AND after_snap->>'import_run_id' = '{run}'");
    assert_eq!(i.count(&of_run).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_fills_no_home_workplace_on_the_own_record(pool: PgPool) {
    let i = importer(pool).await;
    let place = workplace(&i, None).await;
    let (run, digest) = stage(&i, 2, "Assistant").await;
    i.apply(run, &digest).await.unwrap();
    let own: Uuid = sqlx::query_scalar(
        "SELECT id FROM employees WHERE org_id = $1 ORDER BY employee_number LIMIT 1",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    link(&i, own).await;
    sqlx::query("UPDATE workplaces SET default_branch_id = $3 WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(place)
        .bind(i.f.branch)
        .execute(&i.owner)
        .await
        .unwrap();
    let (run, digest) = stage(&i, 2, "Manager").await;
    i.apply(run, &digest).await.unwrap();
    assert_eq!(branches(&i).await, [None, Some(i.f.branch)]);
}

/// The import registered the own line and an account holds it: the others are not held up by that.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_own_line_an_import_registered_stays_registered(pool: PgPool) {
    let i = importer(pool).await;
    workplace(&i, Some(i.f.branch)).await;
    let (run, digest) = stage(&i, 2, "Assistant").await;
    i.apply(run, &digest).await.unwrap();
    let shown = seen(&i, run).await;
    link(&i, shown.rows[0].employee_id).await;
    let shown = seen(&i, run).await;
    assert_eq!((shown.rows.len(), shown.own_rows.len()), (1, 1));
    assert_eq!(shown.blockers, []);
    i.f.hr
        .rollback_import(
            i.f.principal.clone(),
            run,
            command(&shown.preview_digest),
            None,
            SOLO,
        )
        .await
        .unwrap();
    let left: Vec<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT e.id, e.home_branch_id, EXISTS (SELECT 1 FROM import_run_effects f \
           JOIN employment_heads h ON h.org_id = f.org_id AND h.id = f.target_id AND h.valid_to IS NULL \
           WHERE f.org_id = e.org_id AND f.employee_id = e.id AND f.effect = 'employment_opened') \
         FROM employees e WHERE e.org_id = $1 AND e.employment_status <> 'VOIDED'",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(
        left,
        [(shown.own_rows[0].employee_id, Some(i.f.branch), true)]
    );
}
