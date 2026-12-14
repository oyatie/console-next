// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Dated org-unit and workplace head appointments: legacy dual-write, co-head/acting
//! resolution across `as_of` dates, appointment ending, and `known_at` snapshot safety.

mod common;

use common::*;
use console_entity_application::{
    AppointHeadRequest, EndHeadRequest, OrgSetupOp, ReadOptions, SetWorkplaceHead,
};
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use sqlx::PgPool;
use time::{Date, Month, OffsetDateTime};
use uuid::Uuid;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn legacy_dual_write_and_dated_co_head_acting_resolution(owner: PgPool) {
    let (store, actor) = tenant(&owner, Uuid::new_v4(), "heads-dual-write").await;
    let (entity, [(hq, _), _]) = two_workplaces(&store, &actor).await;
    let dept = store
        .apply_org_setup_batch(&cmd(&actor), vec![under_workplace("a", "Ops", hq)], port())
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let primary_emp = person(&owner, &store, &actor, (entity, hq, dept), "primary").await;
    let co_emp = person(&owner, &store, &actor, (entity, hq, dept), "co-head").await;
    let acting_emp = person(&owner, &store, &actor, (entity, hq, dept), "acting").await;

    // Legacy department details write dual-writes a PRIMARY appointment row.
    store
        .apply_org_setup_batch(
            &cmd(&actor),
            vec![OrgSetupOp::SetDetails {
                org_unit_id: Some(dept),
                expected_version: Some(1),
                code: Some("OPS".into()),
                head_employee_id: Some(primary_emp),
            }],
            port(),
        )
        .await
        .unwrap();
    let list = store
        .list_head_appointments(&actor, HeadTargetKind::OrgUnit, dept, None, true)
        .await
        .unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].employee_id, primary_emp);
    assert_eq!(list.items[0].head_role, HeadRole::Primary);
    assert!(list.items[0].active);
    let primary_appt_id = list.items[0].id;

    // Appoint co-head and dated acting head covering primary.
    let co = store
        .appoint_head(
            &cmd(&actor),
            HeadTargetKind::OrgUnit,
            dept,
            AppointHeadRequest {
                employee_id: co_emp,
                head_role: HeadRole::CoHead,
                valid_from: Some("2026-06-01".into()),
                valid_to: None,
                acting_for_appointment_id: None,
                note: Some("Shared lead".into()),
            },
            Some(port()),
        )
        .await
        .unwrap();
    assert_eq!(co.head_role, HeadRole::CoHead);

    let acting = store
        .appoint_head(
            &cmd(&actor),
            HeadTargetKind::OrgUnit,
            dept,
            AppointHeadRequest {
                employee_id: acting_emp,
                head_role: HeadRole::Acting,
                valid_from: Some("2026-07-01".into()),
                valid_to: Some("2026-07-15".into()),
                acting_for_appointment_id: Some(primary_appt_id),
                note: Some("Leave cover".into()),
            },
            Some(port()),
        )
        .await
        .unwrap();
    assert_eq!(acting.head_role, HeadRole::Acting);
    assert_eq!(acting.acting_for_appointment_id, Some(primary_appt_id));

    // Acting head is active only inside [2026-07-01, 2026-07-15].
    let mid_july = store
        .list_head_appointments(
            &actor,
            HeadTargetKind::OrgUnit,
            dept,
            Some(d(2026, 7, 10)),
            true,
        )
        .await
        .unwrap();
    let active_july: Vec<Uuid> = mid_july
        .items
        .iter()
        .filter(|a| a.active)
        .map(|a| a.employee_id)
        .collect();
    assert!(active_july.contains(&co_emp));
    assert!(active_july.contains(&acting_emp));

    let aug = store
        .list_head_appointments(
            &actor,
            HeadTargetKind::OrgUnit,
            dept,
            Some(d(2026, 8, 1)),
            true,
        )
        .await
        .unwrap();
    let active_aug: Vec<Uuid> = aug
        .items
        .iter()
        .filter(|a| a.active)
        .map(|a| a.employee_id)
        .collect();
    assert!(active_aug.contains(&co_emp));
    assert!(!active_aug.contains(&acting_emp));

    // Ending co-head updates valid_to and marks it inactive after end date.
    let ended = store
        .end_head_appointment(
            &cmd(&actor),
            co.id,
            EndHeadRequest {
                valid_to: Some("2026-06-30".into()),
            },
            Some(port()),
        )
        .await
        .unwrap();
    assert_eq!(ended.valid_to, Some(d(2026, 6, 30)));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn workplace_dual_write_and_known_at_omits_non_bitemporal_heads(owner: PgPool) {
    let (store, actor) = tenant(&owner, Uuid::new_v4(), "heads-wp-known-at").await;
    let (entity, [(hq, site), _]) = two_workplaces(&store, &actor).await;
    let wp_head = person(&owner, &store, &actor, (entity, hq, site), "wp-head").await;

    store
        .set_workplace_head(
            &cmd(&actor),
            hq,
            SetWorkplaceHead {
                head_employee_id: Some(wp_head),
            },
        )
        .await
        .unwrap();

    let today: Date = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(&owner)
        .await
        .unwrap();
    let now_ts: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&owner)
        .await
        .unwrap();

    // Valid-time read includes active workplace head appointments.
    let current = store
        .org_structure_at(
            &actor,
            ReadOptions {
                as_of: Some(today),
                known_at: None,
            },
        )
        .await
        .unwrap();
    let wp_node = current.entities[0]
        .children
        .iter()
        .find(|n| n.id == hq)
        .unwrap();
    assert_eq!(wp_node.heads.len(), 1);
    assert_eq!(wp_node.heads[0].employee_id, wp_head);

    // Bitemporal known_at read omits non-bitemporal head appointments instead of exposing in-place updates.
    let snapshot = store
        .org_structure_at(
            &actor,
            ReadOptions {
                as_of: Some(today),
                known_at: Some(now_ts),
            },
        )
        .await
        .unwrap();
    let wp_snap = snapshot.entities[0]
        .children
        .iter()
        .find(|n| n.id == hq)
        .unwrap();
    assert!(wp_snap.heads.is_empty());
}
