#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! CRUD: after go-live a workplace or legal entity nothing ever used is deleted (its
//! void), one with departments under it says so (erase them first), and one that was used
//! is refused with `record_has_history` (close it), writing nothing.

mod common;

use common::*;
use console_entity_application::VoidRecord;
use sqlx::PgPool;
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0C0D_0101);

fn mistake() -> VoidRecord {
    VoidRecord {
        reason_code: Some("MISTAKE".into()),
    }
}

async fn voided(owner: &PgPool, workplace: Uuid) -> bool {
    sqlx::query_scalar("SELECT voided_at IS NOT NULL FROM workplaces WHERE id = $1")
        .bind(workplace)
        .fetch_one(owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_an_unused_workplace_is_deleted_and_a_used_one_is_refused(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG, "A").await;
    let (entity, [(hq, _), (plant, _)]) = two_workplaces(&store, &actor).await;
    let spare = store
        .apply_org_setup_batch(
            &cmd(&actor),
            vec![under_workplace("x", "임시부", plant)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let dept = store
        .apply_org_setup_batch(
            &cmd(&actor),
            vec![under_workplace("y", "본사부", hq)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    person(&owner, &store, &actor, (entity, hq, dept), "kim").await;
    set_operating(&owner, ORG).await;

    // The factory has only a never-used department: erase it first, then the workplace goes.
    let options = store
        .record_end_options(&actor, "workplace_id", plant)
        .await
        .unwrap();
    assert_eq!(options.delete.refusal, Some("record_has_units"));
    let (c, _, remedy) = code(
        store
            .void_workplace(&cmd(&actor), plant, mistake(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!((c, remedy), ("record_has_units", Some("erase_units_first")));
    assert!(!voided(&owner, plant).await);
    store.erase_org_unit(&cmd(&actor), spare, 1).await.unwrap();
    let options = store
        .record_end_options(&actor, "workplace_id", plant)
        .await
        .unwrap();
    assert!(options.delete.allowed);
    assert_eq!(options.close.refusal, Some("record_never_used"));
    store
        .void_workplace(&cmd(&actor), plant, mistake(), port())
        .await
        .unwrap();
    assert!(voided(&owner, plant).await);
    let mode: String = sqlx::query_scalar(
        "SELECT after_snap->>'change_mode' FROM audit_events WHERE action = 'workplace.void' AND target_id = $1",
    )
    .bind(plant.to_string())
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(mode, "GOVERNED");

    // Headquarters was used (someone was assigned there): refused, close instead.
    let options = store
        .record_end_options(&actor, "workplace_id", hq)
        .await
        .unwrap();
    assert_eq!(options.delete.refusal, Some("record_has_history"));
    assert!(options.close.allowed);
    let (c, _, remedy) = code(
        store
            .void_workplace(&cmd(&actor), hq, mistake(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (c, remedy),
        ("record_has_history", Some("close_record_instead"))
    );
    assert!(!voided(&owner, hq).await);
    // The legal entity holds the used headquarters: the same refusal.
    let options = store
        .record_end_options(&actor, "legal_entity_id", entity)
        .await
        .unwrap();
    assert_eq!(options.delete.refusal, Some("record_has_history"));
    let (c, _, _) = code(
        store
            .void_entity(&cmd(&actor), entity, mistake(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!(c, "record_has_history");
}

/// UX-R2 ENDS (company-52), regression: a legal entity's end options name every exit case
/// still open for someone placed there, with its date, so its close sheet can show the
/// final-pay settlement clock instead of closing over it silently.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn regression_end_options_name_the_open_exit_cases(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG, "C").await;
    let (entity, [(hq, hq_unit), (plant, _)]) = two_workplaces(&store, &actor).await;
    let kim = person(&owner, &store, &actor, (entity, hq, hq_unit), "kim").await;
    set_operating(&owner, ORG).await;
    let none = store
        .record_end_options(&actor, "legal_entity_id", entity)
        .await
        .unwrap();
    assert!(none.open_exit_cases.is_empty());
    let case: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_exit_cases (org_id, employee_id, effective_exit_date, site_manager_note, reported_by, status) \
         VALUES ($1, $2, '2026-09-30', '정리', $3, 'HQ_CONFIRMED') RETURNING id",
    )
    .bind(ORG)
    .bind(kim)
    .bind(*actor.user.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    let open = store
        .record_end_options(&actor, "legal_entity_id", entity)
        .await
        .unwrap();
    assert_eq!(
        open.open_exit_cases
            .iter()
            .map(|c| (c.case_id, c.effective_exit_date.as_str(), c.status.as_str()))
            .collect::<Vec<_>>(),
        vec![(case, "2026-09-30", "HQ_CONFIRMED")]
    );
    // Another workplace of the legal entity nobody worked at has none.
    let plant = store
        .record_end_options(&actor, "workplace_id", plant)
        .await
        .unwrap();
    assert!(plant.open_exit_cases.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_workplace_is_deleted_without_a_reason_and_after_go_live_one_is_asked(
    owner: PgPool,
) {
    const SETUP_ORG: Uuid = Uuid::from_u128(0xA100_0000_0000_0000_0000_0000_0C0D_0102);
    let (store, actor) = tenant(&owner, SETUP_ORG, "A").await;
    let (_, [(_, _), (plant, _)]) = two_workplaces(&store, &actor).await;
    let none = || VoidRecord { reason_code: None };
    // Setup (owner): a delete asks nothing; the record keeps a setup-delete marker as its reason.
    store
        .void_workplace(&cmd(&actor), plant, none(), port())
        .await
        .unwrap();
    assert!(voided(&owner, plant).await);
    let stored: Option<String> =
        sqlx::query_scalar("SELECT void_reason_code FROM workplaces WHERE id = $1")
            .bind(plant)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(stored.as_deref(), Some("SETUP_DELETE"));

    const LIVE_ORG: Uuid = Uuid::from_u128(0xA200_0000_0000_0000_0000_0000_0C0D_0103);
    let (store, actor) = tenant(&owner, LIVE_ORG, "B").await;
    let (_, [(_, _), (later, _)]) = two_workplaces(&store, &actor).await;
    set_operating(&owner, LIVE_ORG).await;
    let (_, fields, _) = code(
        store
            .void_workplace(&cmd(&actor), later, none(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!(fields, [("reason_code".to_owned(), "required")]);
    assert!(!voided(&owner, later).await);
}
