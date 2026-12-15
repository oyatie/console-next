#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The solo first-run path, as the runtime role `console_rt` (FORCE RLS): legal entity →
//! business registration → workplace in SETUP with no second person, audited and marked
//! SETUP; then the OPERATING refusals and tenant isolation.

mod common;

use common::*;
use console_entity_application::{AssignEntity, BindAssignment, VoidRecord};
use console_entity_domain::codes::{VatUnitBasis, VatUnitMode};
use console_entity_domain::workplace::WithholdingTarget;
use sqlx::PgPool;
use uuid::Uuid;

const ORG_A: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_0E01);
const ORG_B: Uuid = Uuid::from_u128(0xB000_0000_0000_0000_0000_0000_0000_0E01);

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_tenant_opens_in_setup_and_builds_its_entity_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation("주식회사 가나", "000211-0006241"))
        .await
        .unwrap();
    assert_eq!(entity.change_mode, "SETUP");
    let id = entity.record.id;
    assert_eq!(
        entity.record.crn.as_ref().unwrap().display,
        "000211-0006241"
    );
    assert_eq!(
        entity.record.current.as_ref().unwrap().representatives,
        Some(vec!["홍길동".to_owned()])
    );

    let reg = store
        .create_registration(&cmd(&actor), id, certificate("000-81-00009"))
        .await
        .unwrap();
    assert!(reg.warnings.is_empty());
    let after = store.get_entity(&actor, id, true).await.unwrap();
    let state = after.current.unwrap();
    assert_eq!(state.vat_unit_mode, Some(VatUnitMode::PerWorkplace));
    assert_eq!(
        state.vat_unit_mode_basis,
        Some(VatUnitBasis::SingleRegistration)
    );
    // The VAT-unit revision carries the named representatives over.
    assert_eq!(state.representatives, Some(vec!["홍길동".to_owned()]));

    let wp = store
        .create_workplace(
            &cmd(&actor),
            id,
            workplace_from(reg.record.id, "본사"),
            port(),
        )
        .await
        .unwrap()
        .record;
    assert!(wp.is_primary && wp.is_head_office);
    assert!(
        wp.default_branch_id.is_some(),
        "a default branch backs the 사업장"
    );
    assert_eq!(wp.insurance.len(), 4);
    assert!(matches!(wp.withholding, WithholdingTarget::SelfUnit { .. }));
    assert!(
        wp.current.unwrap().address.is_some(),
        "address reused from the certificate"
    );

    // Setup writes are audited and marked.
    let marked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND classification_badges @> ARRAY['setup'] \
         AND after_snap->>'change_mode' = 'SETUP'",
    )
    .bind(ORG_A)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(
        marked, 4,
        "the workplace answer change is a separate business event"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn duplicates_and_undecided_vat_unit_are_refused_with_fields(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let id = store
        .create_entity(&cmd(&actor), corporation("주식회사 가나", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    store
        .create_registration(&cmd(&actor), id, certificate("000-81-00009"))
        .await
        .unwrap();
    let (code_, fields, _) = code(
        store
            .create_registration(&cmd(&actor), id, certificate("000-81-00009"))
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (code_, fields),
        (
            "validation_failed",
            vec![("brn".into(), "brn_already_registered")]
        )
    );
    // A second workplace registration: the VAT unit is now a choice (no default).
    let (_, fields, remedy) = code(
        store
            .create_registration(&cmd(&actor), id, certificate("000-81-00071"))
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (fields, remedy),
        (
            vec![("vat_unit_mode".into(), "required")],
            Some("declare_vat_unit_mode")
        )
    );
    let (_, fields, _) = code(
        store
            .create_entity(&cmd(&actor), corporation("다른 법인", "000211-0006241"))
            .await
            .unwrap_err(),
    );
    assert_eq!(fields, vec![("crn".into(), "crn_already_registered")]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_structure_writes_are_governed_and_an_unused_entity_is_still_deleted(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let id = store
        .create_entity(&cmd(&actor), corporation("주식회사 가나", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    set_operating(&owner, ORG_A).await;
    // Structure writes stay possible, now marked GOVERNED.
    let reg = store
        .create_registration(&cmd(&actor), id, certificate("000-81-00009"))
        .await
        .unwrap();
    assert_eq!(reg.change_mode, "GOVERNED");
    let void = VoidRecord {
        reason_code: Some("MISTAKE".into()),
    };
    store
        .void_entity(&cmd(&actor), id, void, port())
        .await
        .unwrap();
    let voided: bool =
        sqlx::query_scalar("SELECT voided_at IS NOT NULL FROM legal_entities WHERE id = $1")
            .bind(id)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert!(voided);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_mistaken_entity_is_voided_in_setup_unless_people_point_at_it(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let id = store
        .create_entity(&cmd(&actor), corporation("주식회사 가나", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(&actor), id, certificate("000-81-00009"))
        .await
        .unwrap();
    let wp = store
        .create_workplace(
            &cmd(&actor),
            id,
            workplace_from(reg.record.id, "본사"),
            port(),
        )
        .await
        .unwrap()
        .record;
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, '주식회사 가나', '김직원', 'x', 'x', 1, 'k1') RETURNING id",
    )
    .bind(ORG_A)
    .fetch_one(&owner)
    .await
    .unwrap();
    let bind = BindAssignment {
        employee_id: employee,
        legal_entity_id: Some(id),
        workplace_id: Some(wp.id),
        valid_from: Some("2026-10-01".into()),
    };
    assert_eq!(
        store
            .bind_assignment(&cmd(&actor), bind)
            .await
            .unwrap()
            .cause,
        "SETUP_BIND"
    );
    // The same placement bound again (a client binding after a registration
    // that already placed the person) changes nothing: no CORRECTION row.
    let again = BindAssignment {
        employee_id: employee,
        legal_entity_id: Some(id),
        workplace_id: Some(wp.id),
        valid_from: Some("2026-10-01".into()),
    };
    let same = store.bind_assignment(&cmd(&actor), again).await.unwrap();
    assert_eq!(same.cause, "SETUP_BIND");
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employment_assignments WHERE employee_id = $1")
            .bind(employee)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(rows, 1);
    let placed = store.list_assignments(&actor, employee).await.unwrap();
    assert_eq!((placed.len(), placed[0].workplace_id), (1, Some(wp.id)));
    let void = || VoidRecord {
        reason_code: Some("MISTAKE".into()),
    };
    let (code_, _, remedy) = code(
        store
            .void_entity(&cmd(&actor), id, void(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (code_, remedy),
        ("record_in_use", Some("reassign_people_first"))
    );
    let spare = store
        .create_entity(&cmd(&actor), corporation("테스트 법인", "000111-0000003"))
        .await
        .unwrap()
        .record
        .id;
    store
        .void_entity(&cmd(&actor), spare, void(), port())
        .await
        .unwrap();
    let left: Vec<Uuid> = store
        .list_entities(&actor, false)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(left, vec![id]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenants_never_see_each_others_entities(owner: PgPool) {
    let (store_a, actor_a) = tenant(&owner, ORG_A, "A").await;
    let (store_b, actor_b) = tenant(&owner, ORG_B, "B").await;
    let a = store_a
        .create_entity(&cmd(&actor_a), corporation("가나", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    // Same corporate registration number in another tenant is allowed (a labor attorney
    // firm manages clients).
    store_b
        .create_entity(&cmd(&actor_b), corporation("가나", "000211-0006241"))
        .await
        .unwrap();
    assert_eq!(
        store_b.list_entities(&actor_b, false).await.unwrap().len(),
        1
    );
    let (code_, _, _) = code(store_b.get_entity(&actor_b, a, false).await.unwrap_err());
    assert_eq!(code_, "legal_entity_not_found");
}

/// What the setup form sends for a rename (no date, no reason asked): the record's own date and
/// `ENTRY_CORRECTION`. It is accepted on a record that already has a revision, and each new name
/// holds at once on the same date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_rename_as_entered_keeps_the_record_date_and_takes_the_new_name(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation(ENTITY_NAME, "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(&actor), entity, certificate("000-81-00009"))
        .await
        .unwrap()
        .record
        .id;
    let created = store
        .create_workplace(
            &cmd(&actor),
            entity,
            workplace_from(reg, "First Site"),
            port(),
        )
        .await
        .unwrap()
        .record;
    let first = created.current.unwrap();
    let mut version = first.version;
    for name in ["Second Site", "Third Site"] {
        let mut input = workplace_from(reg, name).input;
        input.status = Some("CONTINUING".into());
        let saved = store
            .revise_workplace(
                &cmd(&actor),
                created.id,
                console_entity_application::WorkplaceRevision {
                    expected_version: Some(version),
                    effective_from: Some(first.effective_from.to_string()),
                    reason_code: Some("ENTRY_CORRECTION".into()),
                    input,
                },
                port(),
            )
            .await
            .unwrap()
            .record
            .current
            .unwrap();
        assert_eq!(
            (saved.name.as_str(), saved.effective_from, saved.version),
            (name, first.effective_from, version + 1)
        );
        version = saved.version;
    }
}

/// The go-live blocker's fix: everyone current with no legal entity is placed at one legal entity
/// in a single call, at its primary workplace when none is named, each from their own hire date.
/// Someone already placed is left as they are, and a second call places nobody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_call_places_everyone_with_no_legal_entity_from_their_own_hire_date(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [(head, _), (plant, unit)]) = two_workplaces(&store, &actor).await;
    let placed = person(&owner, &store, &actor, (entity, plant, unit), "placed").await;
    let mut waiting = Vec::new();
    for (row, hire) in [(1, "2026-01-02"), (2, "2026-02-01")] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, \
               source_key, employment_status, hire_on) \
             VALUES ($1, 'Unknown Co', $2, 'fixture.xlsx', 'Roster', $3, $2, 'ACTIVE', $4::date) RETURNING id",
        )
        .bind(ORG_A)
        .bind(format!("Waiting {row}"))
        .bind(row)
        .bind(hire)
        .fetch_one(&owner)
        .await
        .unwrap();
        waiting.push((id, hire));
    }
    let missing = store
        .assign_entity(
            &cmd(&actor),
            AssignEntity {
                legal_entity_id: None,
                workplace_id: None,
            },
        )
        .await
        .unwrap_err();
    let (_, fields, _) = code(missing);
    assert_eq!(fields, [("legal_entity_id".to_owned(), "required")]);
    let assign = AssignEntity {
        legal_entity_id: Some(entity),
        workplace_id: None,
    };
    assert_eq!(
        store
            .assign_entity(&cmd(&actor), assign.clone())
            .await
            .unwrap(),
        2
    );
    for (id, hire) in waiting {
        let row: (Uuid, Uuid, String, String) = sqlx::query_as(
            "SELECT legal_entity_id, workplace_id, valid_from::text, cause FROM employment_assignments \
             WHERE employee_id = $1 AND superseded_at IS NULL",
        )
        .bind(id)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(
            row,
            (entity, head, hire.to_owned(), "SETUP_BIND".to_owned())
        );
    }
    let untouched: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employment_assignments WHERE employee_id = $1")
            .bind(placed)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(untouched, 1);
    assert_eq!(store.assign_entity(&cmd(&actor), assign).await.unwrap(), 0);
}
