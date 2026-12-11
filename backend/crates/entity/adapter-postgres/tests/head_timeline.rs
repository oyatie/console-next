// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! One PRIMARY head per target per day, whatever order the appointments arrive in:
//! a PRIMARY dated between two others slots in, a backdated one ends where the
//! current head starts, and a legacy head write leaves a scheduled successor alone.

mod common;

use common::*;
use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::{
    Actor, AppointHeadRequest, OrgSetupOp, OrgStructureNode, ReadOptions, SetWorkplaceHead,
};
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

struct Unit {
    owner: PgPool,
    store: PgEntityStore,
    actor: Actor,
    entity: Uuid,
    workplace: Uuid,
    unit: Uuid,
    today: Date,
}

async fn unit(owner: &PgPool, tag: &str) -> Unit {
    let (store, actor) = tenant(owner, Uuid::new_v4(), tag).await;
    let (entity, [(workplace, _), _]) = two_workplaces(&store, &actor).await;
    let unit = store
        .apply_org_setup_batch(
            &cmd(&actor),
            vec![under_workplace("a", "Ops", workplace)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let today = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(owner)
        .await
        .unwrap();
    Unit {
        owner: owner.clone(),
        store,
        actor,
        entity,
        workplace,
        unit,
        today,
    }
}

impl Unit {
    async fn person(&self, key: &str) -> Uuid {
        let at = (self.entity, self.workplace, self.unit);
        person(&self.owner, &self.store, &self.actor, at, key).await
    }

    async fn primary(&self, kind: HeadTargetKind, target: Uuid, emp: Uuid, from: Date) -> Uuid {
        let request = AppointHeadRequest {
            employee_id: emp,
            head_role: HeadRole::Primary,
            valid_from: Some(from.to_string()),
            valid_to: None,
            acting_for_appointment_id: None,
            note: None,
        };
        self.store
            .appoint_head(&cmd(&self.actor), kind, target, request, Some(port()))
            .await
            .unwrap()
            .id
    }

    /// The PRIMARY heads in effect on `on`.
    async fn heads_on(&self, kind: HeadTargetKind, target: Uuid, on: Date) -> Vec<Uuid> {
        let list = self
            .store
            .list_head_appointments(&self.actor, kind, target, Some(on), true)
            .await
            .unwrap();
        list.items
            .iter()
            .filter(|a| a.active && a.head_role == HeadRole::Primary)
            .map(|a| a.employee_id)
            .collect()
    }

    /// (valid_to, superseded_by) of one appointment.
    async fn row(&self, id: Uuid) -> (Option<Date>, Option<Uuid>) {
        sqlx::query_as(
            "SELECT valid_to, superseded_by FROM org_unit_head_appointments WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    /// The org chart's department and workplace head as of today.
    async fn chart_heads(&self) -> (Option<Uuid>, Option<Uuid>) {
        fn find(nodes: &[OrgStructureNode], id: Uuid) -> Option<&OrgStructureNode> {
            nodes
                .iter()
                .find_map(|n| (n.id == id).then_some(n).or_else(|| find(&n.children, id)))
        }
        let chart = self
            .store
            .org_structure_at(&self.actor, ReadOptions::default())
            .await
            .unwrap();
        let head = |id| {
            find(&chart.entities, id)
                .unwrap()
                .head
                .as_ref()
                .map(|h| h.employee_id)
        };
        (head(self.unit), head(self.workplace))
    }

    /// Moves every head appointment of the unit and workplace `days` into the past.
    async fn days_pass(&self, days: i32) {
        sqlx::query(
            "UPDATE org_unit_head_appointments SET valid_from = valid_from - $2, \
             valid_to = valid_to - $2 WHERE target_id = ANY($1)",
        )
        .bind(vec![self.unit, self.workplace])
        .bind(days)
        .execute(&self.owner)
        .await
        .unwrap();
    }

    async fn legacy_unit_head(&self) -> Option<String> {
        sqlx::query_scalar(
            "SELECT attributes->>'head_employee_id' FROM org_unit_revisions \
             WHERE org_unit_id = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(self.unit)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_primary_dated_between_two_others_slots_into_the_timeline(owner: PgPool) {
    let u = unit(&owner, "heads-out-of-order").await;
    let (a, b, c) = (
        u.person("a").await,
        u.person("b").await,
        u.person("c").await,
    );
    let kind = HeadTargetKind::OrgUnit;
    let (t, d) = (u.today, Duration::days);
    let a_id = u.primary(kind, u.unit, a, t - d(100)).await;
    let b_id = u.primary(kind, u.unit, b, t + d(60)).await;
    // Recorded last, takes effect between A and B.
    let c_id = u.primary(kind, u.unit, c, t + d(30)).await;

    assert_eq!(u.row(a_id).await, (Some(t + d(29)), Some(c_id)));
    assert_eq!(u.row(c_id).await, (Some(t + d(59)), Some(b_id)));
    assert_eq!(u.row(b_id).await, (None, None));
    for (on, head) in [
        (t, a),
        (t + d(29), a),
        (t + d(30), c),
        (t + d(59), c),
        (t + d(60), b),
        (t + d(400), b),
    ] {
        assert_eq!(u.heads_on(kind, u.unit, on).await, vec![head], "on {on}");
    }
    // Today's head is still A: the legacy department head never moved.
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_backdated_primary_ends_where_the_current_head_starts(owner: PgPool) {
    let u = unit(&owner, "heads-backdated").await;
    let (a, c) = (u.person("a").await, u.person("c").await);
    let kind = HeadTargetKind::OrgUnit;
    let (t, d) = (u.today, Duration::days);
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
    // Recorded after A, but dated before A started.
    let c_id = u.primary(kind, u.unit, c, t - d(90)).await;

    assert_eq!(u.row(a_id).await, (None, None), "A is untouched");
    assert_eq!(u.row(c_id).await, (Some(t - d(31)), Some(a_id)));
    assert_eq!(u.heads_on(kind, u.unit, t - d(60)).await, vec![c]);
    assert_eq!(u.heads_on(kind, u.unit, t - d(30)).await, vec![a]);
    assert_eq!(u.heads_on(kind, u.unit, t).await, vec![a]);
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_primary_on_the_same_day_replaces_the_first(owner: PgPool) {
    let u = unit(&owner, "heads-same-day").await;
    let (a, b) = (u.person("a").await, u.person("b").await);
    let kind = HeadTargetKind::OrgUnit;
    let a_id = u.primary(kind, u.unit, a, u.today).await;
    let b_id = u.primary(kind, u.unit, b, u.today).await;
    assert_eq!(u.row(a_id).await, (Some(u.today), Some(b_id)));
    assert_eq!(u.heads_on(kind, u.unit, u.today).await, vec![b]);
    assert_eq!(u.legacy_unit_head().await, Some(b.to_string()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legacy_workplace_head_write_keeps_a_scheduled_successor(owner: PgPool) {
    let u = unit(&owner, "heads-legacy-successor").await;
    let (w1, w2, w3) = (
        u.person("w1").await,
        u.person("w2").await,
        u.person("w3").await,
    );
    let kind = HeadTargetKind::Workplace;
    let (t, d) = (u.today, Duration::days);
    let set = |emp: Option<Uuid>| {
        let (store, actor, wp) = (u.store.clone(), cmd(&u.actor), u.workplace);
        async move {
            let head = SetWorkplaceHead {
                head_employee_id: emp,
            };
            store.set_workplace_head(&actor, wp, head).await.unwrap();
        }
    };
    set(Some(w1)).await;
    let w3_id = u.primary(kind, u.workplace, w3, t + d(30)).await;
    // The old head screen writes the legacy column; the scheduled successor still takes over.
    set(Some(w2)).await;
    assert_eq!(u.row(w3_id).await, (None, None));
    assert_eq!(u.heads_on(kind, u.workplace, t).await, vec![w2]);
    assert_eq!(u.heads_on(kind, u.workplace, t + d(29)).await, vec![w2]);
    assert_eq!(u.heads_on(kind, u.workplace, t + d(30)).await, vec![w3]);
    // Clearing the head ends today's head only.
    set(None).await;
    assert_eq!(u.row(w3_id).await, (None, None));
    assert!(u.heads_on(kind, u.workplace, t).await.is_empty());
    assert_eq!(u.heads_on(kind, u.workplace, t + d(30)).await, vec![w3]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_head_heads_the_chart_once_its_day_comes(owner: PgPool) {
    let u = unit(&owner, "heads-day-comes").await;
    let (a, b, w1, w2) = (
        u.person("a").await,
        u.person("b").await,
        u.person("w1").await,
        u.person("w2").await,
    );
    let (t, d) = (u.today, Duration::days);
    let (unit, workplace) = (HeadTargetKind::OrgUnit, HeadTargetKind::Workplace);
    u.primary(unit, u.unit, a, t - d(30)).await;
    u.primary(unit, u.unit, b, t + d(1)).await;
    u.primary(workplace, u.workplace, w1, t - d(30)).await;
    let ended = u.primary(workplace, u.workplace, w2, t - d(10)).await;
    let end = console_entity_application::EndHeadRequest {
        valid_to: Some((t + d(1)).to_string()),
    };
    u.store
        .end_head_appointment(&cmd(&u.actor), ended, end, Some(port()))
        .await
        .unwrap();
    assert_eq!(u.chart_heads().await, (Some(a), Some(w2)));

    // Two days on, B has started and W2's term is over; the legacy columns never moved.
    u.days_pass(2).await;
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
    assert_eq!(u.chart_heads().await, (Some(b), None));

    // A code edit sends back the head the chart shows and keeps B.
    let version: i32 = sqlx::query_scalar(
        "SELECT max(version)::int4 FROM org_unit_revisions WHERE org_unit_id = $1",
    )
    .bind(u.unit)
    .fetch_one(&owner)
    .await
    .unwrap();
    let details = OrgSetupOp::SetDetails {
        org_unit_id: Some(u.unit),
        expected_version: Some(version),
        code: Some("OPS-2".into()),
        head_employee_id: u.chart_heads().await.0,
    };
    u.store
        .apply_org_setup_batch(&cmd(&u.actor), vec![details], port())
        .await
        .unwrap();
    assert_eq!(u.heads_on(unit, u.unit, t).await, vec![b]);
    assert_eq!(u.chart_heads().await, (Some(b), None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_head_is_withdrawn_before_it_starts(owner: PgPool) {
    let u = unit(&owner, "heads-withdrawn").await;
    let (a, b, c) = (
        u.person("a").await,
        u.person("b").await,
        u.person("c").await,
    );
    let kind = HeadTargetKind::OrgUnit;
    let (t, d) = (u.today, Duration::days);
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    let b_id = u.primary(kind, u.unit, b, t + d(30)).await;
    let c_id = u.primary(kind, u.unit, c, t + d(60)).await;
    // Ending a head that has not started, with no date, withdraws it; twice changes nothing.
    for _ in 0..2 {
        let withdraw = console_entity_application::EndHeadRequest { valid_to: None };
        let withdrawn = u
            .store
            .end_head_appointment(&cmd(&u.actor), b_id, withdraw, Some(port()))
            .await
            .unwrap();
        assert_eq!(withdrawn.superseded_by, Some(b_id), "never takes effect");
        assert_eq!(u.row(a_id).await, (Some(t + d(59)), Some(c_id)));
    }
    assert_eq!(u.heads_on(kind, u.unit, t + d(30)).await, vec![a]);
    assert_eq!(u.heads_on(kind, u.unit, t + d(60)).await, vec![c]);
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dissolved_department_leaves_no_head_in_office(owner: PgPool) {
    let u = unit(&owner, "heads-dissolved").await;
    // The heads belong to another department, so this one has nobody to move out first.
    let home = u
        .store
        .apply_org_setup_batch(
            &cmd(&u.actor),
            vec![under_workplace("b", "Home", u.workplace)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let at = (u.entity, u.workplace, home);
    let a = person(&u.owner, &u.store, &u.actor, at, "a").await;
    let b = person(&u.owner, &u.store, &u.actor, at, "b").await;
    let (t, d) = (u.today, Duration::days);
    let kind = HeadTargetKind::OrgUnit;
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    let b_id = u.primary(kind, u.unit, b, t + d(30)).await;
    let version: i32 = sqlx::query_scalar(
        "SELECT max(version)::int4 FROM org_unit_revisions WHERE org_unit_id = $1",
    )
    .bind(u.unit)
    .fetch_one(&owner)
    .await
    .unwrap();
    let dissolve = OrgSetupOp::Dissolve {
        org_unit_id: Some(u.unit),
        expected_version: Some(version),
    };
    let batch = u
        .store
        .apply_org_setup_batch(&cmd(&u.actor), vec![dissolve], port())
        .await
        .unwrap()
        .batch_id;
    assert_eq!(u.row(a_id).await, (Some(t - d(1)), Some(b_id)));
    assert_eq!(
        u.row(b_id).await.1,
        Some(b_id),
        "the scheduled head never starts"
    );
    assert!(u.heads_on(kind, u.unit, t).await.is_empty());
    assert!(u.heads_on(kind, u.unit, t + d(30)).await.is_empty());
    // Undoing the dissolution brings the department back with the head it had.
    u.store
        .undo_org_setup_batch(&cmd(&u.actor), batch, port())
        .await
        .unwrap();
    assert_eq!(u.chart_heads().await.0, Some(a));
}
