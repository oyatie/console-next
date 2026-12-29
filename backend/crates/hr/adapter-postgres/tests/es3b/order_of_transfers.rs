// SPDX-License-Identifier: LicenseRef-Proprietary
//! An order recorded late, for a day before an order that already took effect, adds its step to
//! the history. The present department stays what the order of the latest day says, as in the chart.

use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::{Actor, EntityScope, ReadOptions};
use console_kernel_core::TraceContext;
use serde_json::json;
use sqlx::PgPool;

use super::*;

fn transfer(on: i64, unit: Uuid) -> Value {
    event("TRANSFER", &day(on), json!({"to_org_unit_id": unit}))
}

fn undo() -> RescindLifecycleEventRequest {
    serde_json::from_value(json!({"reason_code": "INPUT_ERROR", "confirm_cascades": true})).unwrap()
}

/// A person in the first of four departments of one workplace.
async fn placed(pool: PgPool) -> (Fixture, [Uuid; 4]) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(1).await;
    f.place(entity, w[0]).await;
    let mut units = [Uuid::nil(); 4];
    for unit in &mut units {
        *unit = f.unit_at(entity, w[0]).await;
    }
    f.date_departments().await;
    sqlx::query("UPDATE employees SET org_unit_id = $2, org_unit = 'First' WHERE id = $1")
        .bind(f.employee)
        .bind(units[0])
        .execute(&f.owner)
        .await
        .unwrap();
    (f, units)
}

impl Fixture {
    /// The chart shows a department from its day on, not from the minute the fixture made it.
    pub(super) async fn date_departments(&self) {
        let since = "UPDATE org_unit_revisions SET attributes = attributes || '{\"effective_from\": \"2026-01-01\"}'";
        seed(&self.owner, self.org, since.to_owned()).await;
    }

    pub(super) async fn transfer(&self, on: i64, unit: Uuid) -> Value {
        self.record(transfer(on, unit)).await.unwrap()
    }

    /// The department that `act` says it left.
    pub(super) async fn left(&self, act: &Value) -> Option<Uuid> {
        sqlx::query_scalar(
            "SELECT from_org_unit_id FROM employee_lifecycle_events WHERE id = $1::uuid",
        )
        .bind(act["id"].as_str().unwrap())
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    /// The department on the record (card, staff list, grants), then the chart's on `days`.
    pub(super) async fn departments(
        &self,
        units: &[Uuid],
        days: &[i64],
    ) -> (Option<Uuid>, Vec<Option<Uuid>>) {
        let record = sqlx::query_scalar("SELECT org_unit_id FROM employees WHERE id = $1")
            .bind(self.employee)
            .fetch_one(&self.owner)
            .await
            .unwrap();
        let store =
            PgEntityStore::new(console_platform_test_support::runtime_role_pool(&self.owner).await);
        let actor = Actor {
            org: OrgId::from_uuid(self.org),
            user: UserId::from_uuid(self.user),
            trace: TraceContext::generate(),
            command_id: None,
            scope: EntityScope::Tenant,
        };
        let mut chart = Vec::new();
        for on in days {
            let at = ReadOptions {
                as_of: Some(today() + Duration::days(*on)),
                known_at: None,
            };
            let mut there = None;
            for unit in units {
                let members = store.structure_members_at(&actor, *unit, at).await.unwrap();
                if members.items.iter().any(|m| m.employee_id == self.employee) {
                    there = Some(*unit);
                }
            }
            chart.push(there);
        }
        (record, chart)
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_order_for_an_earlier_day_leaves_the_present_department(pool: PgPool) {
    let (f, units) = placed(pool).await;
    let [first, second, third, fourth] = units.map(Some);
    let days = [-25, -15, -5, 0];
    // A later order that names no department leaves the question to the transfers.
    let promoted = event("PROMOTE", &day(-1), json!({"to_position": "Lead"}));
    f.record(promoted).await.unwrap();
    let later = f.transfer(-10, units[1]).await;
    let earlier = f.transfer(-20, units[2]).await;
    // It left the department of its own day, which the days before it still show.
    assert_eq!(earlier["from_org_unit"], json!("First"));
    // The answer names the department that stays, and an order that is the present one names none.
    let stays = json!([{"field": "org_unit", "value": later["to_org_unit"]}]);
    assert_eq!((&later["kept"], &earlier["kept"]), (&Value::Null, &stays));
    let on_each_day = vec![first, third, second, second];
    assert_eq!(f.departments(&units, &days).await, (second, on_each_day));
    // Where the late one had become the present department, taking it back and recording it again
    // puts the record right.
    sqlx::query("UPDATE employees SET org_unit_id = $2 WHERE id = $1")
        .bind(f.employee)
        .bind(units[2])
        .execute(&f.owner)
        .await
        .unwrap();
    f.rescind(&earlier).await;
    assert_eq!(f.departments(&units, &[]).await.0, second);
    let earlier = f.transfer(-20, units[2]).await;
    assert_eq!(f.departments(&units, &[]).await.0, second);
    // One between the two is a step of the history as well; one for a later day is the present.
    let between = f.transfer(-15, units[3]).await;
    let on_each_day = vec![first, fourth, second, second];
    assert_eq!(f.departments(&units, &days).await, (second, on_each_day));
    // Whoever was in the present department before that day as well: no change today, one then.
    let once_before = f.transfer(-30, units[1]).await;
    assert_eq!(once_before["kept"], Value::Null);
    let at = f.departments(&units, &[-35, -25, -15]).await;
    assert_eq!(at, (second, vec![first, second, fourth]));
    f.rescind(&once_before).await;
    let last = f.transfer(-5, units[2]).await;
    assert_eq!(f.departments(&units, &[0]).await, (third, vec![third]));

    // Each undone in turn, the last recorded first.
    f.rescind(&last).await;
    assert_eq!(f.departments(&units, &[0]).await, (second, vec![second]));
    // A corrected step stays one, and so does a step that an order for several people makes.
    let correction = serde_json::from_value(
        json!({"replacement": transfer(-15, units[0]), "reason_code": "INPUT_ERROR"}),
    )
    .unwrap();
    let id = Uuid::parse_str(between["id"].as_str().unwrap()).unwrap();
    let corrected =
        f.hr.correct_lifecycle_event(f.principal.clone(), f.employee, id, correction, None)
            .await
            .unwrap();
    // It left what the one it replaces had left.
    let corrected = serde_json::to_value(corrected).unwrap();
    assert_eq!(f.left(&corrected).await, third);
    let on_each_day = vec![first, first, second, second];
    assert_eq!(f.departments(&units, &days).await, (second, on_each_day));
    let mut several = transfer(-12, units[3]);
    several["employee_ids"] = json!([f.employee]);
    let key = Uuid::new_v4().to_string();
    let several = serde_json::from_value(several).unwrap();
    let several =
        f.hr.bulk_lifecycle_events(f.principal.clone(), key, several)
            .await
            .unwrap();
    assert_eq!(several["items"][0]["kept"], stays);
    let at = f.departments(&units, &[-12, -5]).await;
    assert_eq!(at, (second, vec![fourth, second]));
    let batch: Uuid = sqlx::query_scalar(
        "SELECT batch_id FROM employee_lifecycle_events WHERE employee_id = $1 AND batch_id IS NOT NULL",
    )
    .bind(f.employee)
    .fetch_one(&f.owner)
    .await
    .unwrap();
    f.hr.rescind_lifecycle_batch(f.principal.clone(), batch, undo())
        .await
        .unwrap();
    f.rescind(&corrected).await;
    f.rescind(&earlier).await;
    let on_each_day = vec![first, first, second, second];
    assert_eq!(f.departments(&units, &days).await, (second, on_each_day));
    f.rescind(&later).await;
    assert_eq!(f.departments(&units, &[]).await.0, first);
}

/// The later order's department sits at the present workplace, so a move elsewhere before it has no
/// end day to be given: it is refused by name, and recorded once the later order is out of the way.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_to_another_workplace_before_a_later_order_is_refused(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(2).await;
    f.place(entity, w[0]).await;
    let (here, there) = (f.unit_at(entity, w[0]).await, f.unit_at(entity, w[1]).await);
    f.date_departments().await;
    let later = f.transfer(-10, here).await;
    let before = f.live().await;
    let refused = f.record(transfer(-20, there)).await.unwrap_err();
    assert_eq!(refused, (409, "assignment_after_move".to_owned()));
    assert_eq!(f.live().await, before);
    f.rescind(&later).await;
    f.transfer(-20, there).await;
    f.transfer(-10, here).await;
    let places: Vec<_> = f
        .live()
        .await
        .into_iter()
        .map(|(from, _, at, _)| (from, at))
        .collect();
    let expected = [(HIRE.to_owned(), w[0]), (day(-20), w[1]), (day(-10), w[0])];
    assert_eq!(places, expected.map(|(from, at)| (from, Some(at))));
    assert_eq!(
        f.departments(&[here, there], &[-15, 0]).await,
        (Some(here), vec![Some(there), Some(here)])
    );
}

/// A planned order whose day passed before it was applied, with an order of a later day recorded in
/// between, is one recorded late.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_planned_order_applied_after_a_later_one_is_a_step_of_the_history(pool: PgPool) {
    let (f, units) = placed(pool).await;
    let planned = f.transfer(1, units[2]).await;
    assert_eq!(planned["state"], "SCHEDULED");
    let (id, on) = (planned["id"].as_str().unwrap(), day(-3));
    let overdue = format!(
        "UPDATE employee_lifecycle_events SET effective_date = '{on}', \
         scheduled_request = scheduled_request || '{{\"effective_date\": \"{on}\"}}' WHERE id = '{id}'"
    );
    seed(&f.owner, f.org, overdue).await;
    f.transfer(-1, units[1]).await;
    assert_eq!(f.hr.apply_due(today()).await.unwrap(), 1);
    let [first, second, third, _] = units.map(Some);
    let at = f.departments(&units, &[-4, -2, 0]).await;
    assert_eq!(at, (second, vec![first, third, second]));
}
