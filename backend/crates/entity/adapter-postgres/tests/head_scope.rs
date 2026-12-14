// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Head lists stop at the caller's reach, as the workplace and chart reads do: a workplace
//! outside it, or a department under one, is not found. The note and its author are
//! personal: only a caller who may manage the record reads them.

mod common;

use common::*;
use console_entity_application::{Actor, AppointHeadRequest, EntityScope};
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use sqlx::PgPool;
use uuid::Uuid;

fn appoint(emp: Uuid) -> AppointHeadRequest {
    AppointHeadRequest {
        employee_id: emp,
        head_role: HeadRole::Primary,
        valid_from: None,
        valid_to: None,
        acting_for_appointment_id: None,
        note: Some("Covering the reorganisation".into()),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn head_lists_stop_at_the_callers_reach_and_hide_the_note(owner: PgPool) {
    let (store, actor) = tenant(&owner, Uuid::new_v4(), "heads-scope").await;
    let (entity, [(hq, _), (factory, _)]) = two_workplaces(&store, &actor).await;
    let dept = store
        .apply_org_setup_batch(&cmd(&actor), vec![under_workplace("a", "Ops", hq)], port())
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let emp = person(&owner, &store, &actor, (entity, hq, dept), "head").await;
    for (kind, target) in [
        (HeadTargetKind::OrgUnit, dept),
        (HeadTargetKind::Workplace, hq),
    ] {
        store
            .appoint_head(&cmd(&actor), kind, target, appoint(emp), Some(port()))
            .await
            .unwrap();
    }

    // A reader whose reach is the factory only: the headquarters and its department are not found.
    let factory_only = Actor {
        scope: EntityScope::Only(vec![factory]),
        ..actor.clone()
    };
    for (kind, target, missing) in [
        (HeadTargetKind::Workplace, hq, "workplace_not_found"),
        (HeadTargetKind::OrgUnit, dept, "org_unit_not_found"),
    ] {
        let err = store
            .list_head_appointments(&factory_only, kind, target, None, true)
            .await
            .unwrap_err();
        assert_eq!(code(err).0, missing);
    }
    // Reach through the legal entity covers both.
    let entity_reach = Actor {
        scope: EntityScope::Only(vec![entity]),
        ..actor.clone()
    };
    for (kind, target) in [
        (HeadTargetKind::Workplace, hq),
        (HeadTargetKind::OrgUnit, dept),
    ] {
        let manager = store
            .list_head_appointments(&entity_reach, kind, target, None, true)
            .await
            .unwrap();
        assert_eq!(
            manager.items[0].note.as_deref(),
            Some("Covering the reorganisation")
        );
        assert_eq!(manager.items[0].created_by, Some(*actor.user.as_uuid()));
        // A reader who may not manage the record sees the head, not the note or its author.
        let reader = store
            .list_head_appointments(&entity_reach, kind, target, None, false)
            .await
            .unwrap();
        assert_eq!(reader.items[0].employee_id, emp);
        assert_eq!(
            (reader.items[0].note.as_deref(), reader.items[0].created_by),
            (None, None)
        );
    }
}
