// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Closing a workplace ends its head appointments with its legacy head column, so `head`
//! and `heads` agree after the close; reopening restores neither.

mod close_support;
mod common;

use close_support::*;
use common::*;
use console_entity_adapter_postgres::close_workplace_in_tx;
use console_entity_application::AppointHeadRequest;
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

async fn today(owner: &PgPool) -> Date {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn appoint(w: &World, emp: Uuid, role: HeadRole, from: Date) -> Uuid {
    let request = AppointHeadRequest {
        employee_id: emp,
        head_role: role,
        valid_from: Some(from.to_string()),
        valid_to: None,
        acting_for_appointment_id: None,
        note: None,
    };
    w.store
        .appoint_head(
            &cmd(&w.actor),
            HeadTargetKind::Workplace,
            w.branch,
            request,
            None,
        )
        .await
        .unwrap()
        .id
}

/// The branch's legacy head and its heads in effect today, as the entity read shows them.
async fn head_and_heads(w: &World) -> (Option<Uuid>, Vec<Uuid>) {
    let entity = w.store.get_entity(&w.actor, w.entity, true).await.unwrap();
    let wp = entity.workplaces.iter().find(|p| p.id == w.branch).unwrap();
    (
        wp.head.as_ref().map(|h| h.employee_id),
        wp.heads.iter().map(|h| h.employee_id).collect(),
    )
}

async fn row(w: &World, id: Uuid) -> (Option<Date>, Option<Uuid>) {
    sqlx::query_as("SELECT valid_to, superseded_by FROM org_unit_head_appointments WHERE id = $1")
        .bind(id)
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn closing_a_workplace_ends_its_heads_and_reopening_restores_none(owner: PgPool) {
    let w = world(&owner).await;
    let t = today(&owner).await;
    let (head, co, next) = (
        employee(&owner, "head").await,
        employee(&owner, "co").await,
        employee(&owner, "next").await,
    );
    let head_id = appoint(&w, head, HeadRole::Primary, date("2026-01-02")).await;
    let co_id = appoint(&w, co, HeadRole::CoHead, date("2026-01-02")).await;
    let next_id = appoint(&w, next, HeadRole::Primary, t + Duration::days(30)).await;
    let (legacy, heads) = head_and_heads(&w).await;
    assert_eq!(legacy, Some(head));
    assert_eq!(heads.len(), 2);

    set_status(&w, w.branch, "Busan Branch", "CLOSED", Some("2026-01-31"))
        .await
        .unwrap();
    // Every head ends the day before the closure date.
    assert_eq!(
        row(&w, head_id).await,
        (Some(date("2026-01-30")), Some(next_id))
    );
    assert_eq!(row(&w, co_id).await, (Some(date("2026-01-30")), None));
    // A head scheduled after the closure never takes effect: it is marked superseded by
    // itself, because the runtime role cannot delete it.
    assert_eq!(
        row(&w, next_id).await,
        (Some(t + Duration::days(30)), Some(next_id))
    );
    assert_eq!(head_and_heads(&w).await, (None, vec![]));
    let later = w
        .store
        .list_head_appointments(
            &w.actor,
            HeadTargetKind::Workplace,
            w.branch,
            Some(t + Duration::days(30)),
            true,
        )
        .await
        .unwrap();
    assert!(later.items.iter().all(|a| !a.active));

    // An earlier closure date ends them earlier.
    set_status(&w, w.branch, "Busan Branch", "CLOSED", Some("2026-01-20"))
        .await
        .unwrap();
    assert_eq!(row(&w, co_id).await, (Some(date("2026-01-19")), None));

    // Reopening restores neither the legacy head nor an appointment.
    set_status(&w, w.branch, "Busan Branch", "CONTINUING", None)
        .await
        .unwrap();
    assert_eq!(head_and_heads(&w).await, (None, vec![]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_who_starts_on_the_closure_date_never_takes_effect(owner: PgPool) {
    let w = world(&owner).await;
    let t = today(&owner).await;
    let head = employee(&owner, "head").await;
    let head_id = appoint(&w, head, HeadRole::Primary, t).await;
    assert_eq!(head_and_heads(&w).await, (Some(head), vec![head]));

    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(ORG.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    close_workplace_in_tx(&mut tx, w.actor.user, Uuid::new_v4(), w.branch, t)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(row(&w, head_id).await, (Some(t), Some(head_id)));
    assert_eq!(head_and_heads(&w).await, (None, vec![]));
}
