// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody placed from the hire date on has worked there since then, though the act carries the day
//! it was typed. A real transfer of an earlier day than that typed one is no late one: it moves them.

use console_entity_adapter_postgres::employment_hire_date::follow_hire_date_in_tx;
use sqlx::PgPool;

use super::first_placement_undo::unplaced;
use super::placed_again::{correct, from_hire};
use super::*;

/// An unplaced person hired on `hired`, two departments of one open workplace, one of another.
async fn hired(pool: PgPool, live: bool, hired: Date) -> (Fixture, [Uuid; 3], [Uuid; 2]) {
    let (f, here, first) = unplaced(pool, live).await;
    let there = Uuid::new_v4();
    seed(&f.owner, f.org, format!(
        "UPDATE employees SET hire_date = '{hired}', hire_on = '{hired}' WHERE id = '{}'; \
         INSERT INTO workplaces (org_id, id, legal_entity_id, needs_confirmation, default_branch_id, created_change_mode) \
         SELECT org_id, '{there}', legal_entity_id, false, gen_random_uuid(), 'MIGRATION' FROM workplaces WHERE id = '{here}'; \
         INSERT INTO workplace_revisions (org_id,workplace_id,version,command_id,effective_from,name,status,change_mode,reason_code,payload_digest,settings_snapshot) \
         VALUES ('{}','{there}',1,gen_random_uuid(),'2021-05-01','Second','CONTINUING','MIGRATION','TEST',sha256('x'::bytea),'{{}}')",
        f.employee, f.org
    ))
    .await;
    let entity = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
        .bind(here)
        .fetch_one(&f.owner)
        .await
        .unwrap();
    let units = [
        first,
        f.unit_at(entity, here).await,
        f.unit_at(entity, there).await,
    ];
    f.date_departments().await;
    (f, units, [here, there])
}

impl Fixture {
    async fn record_unit(&self) -> Option<Uuid> {
        self.departments(&[], &[]).await.0
    }

    /// The hire date was wrong and is put right, as a correction of the record does.
    async fn hire_date_corrected(&self, from: Date, to: Date) {
        let mut tx = self.owner.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(self.org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        follow_hire_date_in_tx(
            tx.as_mut(),
            self.org,
            self.employee,
            self.user,
            Some(from),
            to,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let sql = format!(
            "UPDATE employees SET hire_date = '{to}', hire_on = '{to}' WHERE id = '{}'",
            self.employee
        );
        seed(&self.owner, self.org, sql).await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_before_the_day_a_first_placement_was_typed_moves_the_person(pool: PgPool) {
    for live in [true, false] {
        let since = Date::from_calendar_date(2020, time::Month::March, 2).unwrap();
        let (f, units, places) = hired(pool.clone(), live, since).await;
        let [first, second, away] = units;
        let act = from_hire(&f, first).await["items"][0].clone();
        assert_eq!(f.record_unit().await, Some(first));

        let moved = f.transfer(-20, second).await;
        assert_eq!(f.left(&moved).await, Some(first), "live: {live}");
        assert_eq!(moved["kept"], Value::Null, "live: {live}");
        let before_and_after = vec![Some(first), Some(second)];
        assert_eq!(
            f.departments(&units, &[-25, -10]).await,
            (Some(second), before_and_after),
            "live: {live}"
        );
        f.rescind(&moved).await;
        assert_eq!(f.record_unit().await, Some(first));

        let moved = f.transfer(-20, away).await;
        assert_eq!(f.left(&moved).await, Some(first), "live: {live}");
        assert_eq!(f.record_unit().await, Some(away));
        let at: Vec<_> = f
            .live()
            .await
            .into_iter()
            .map(|row| (row.0, row.2))
            .collect();
        let expected = [
            ("2021-05-01".to_owned(), Some(places[0])),
            (day(-20), Some(places[1])),
        ];
        assert_eq!(at, expected, "live: {live}");
        f.rescind(&moved).await;

        // Its correction is the same act.
        correct(&f, &act, second).await.unwrap();
        let moved = f.transfer(-20, first).await;
        assert_eq!(f.left(&moved).await, Some(second), "live: {live}");
        assert_eq!(f.record_unit().await, Some(first));
    }
}

/// Hired by a wrong date first, and typed on that day: a transfer of a day between the right hire date
/// and the wrong one moves them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_placement_or_hire_follows_the_corrected_hire_date(pool: PgPool) {
    let (wrong, right) = (today() - Duration::days(10), today() - Duration::days(40));
    for opened_by_a_hire in [false, true] {
        let (f, [first, second, _], [here, _]) = hired(pool.clone(), true, wrong).await;
        if opened_by_a_hire {
            let entity: Uuid =
                sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
                    .bind(here)
                    .fetch_one(&f.owner)
                    .await
                    .unwrap();
            f.place_from(entity, here, &wrong.to_string()).await;
            let hire = format!(
                "UPDATE employees SET org_unit_id = '{first}', org_unit = 'First' WHERE id = '{employee}'; \
                 INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, to_status, \
                   to_org_unit, to_org_unit_id, effective_date, comment, created_by) \
                 VALUES ('{}', '{employee}', 'ONBOARD', 'ACTIVE', 'First', '{first}', '{wrong}', 'hire', '{}')",
                f.org,
                f.user,
                employee = f.employee,
            );
            seed(&f.owner, f.org, hire).await;
        } else {
            from_hire(&f, first).await;
        }
        f.hire_date_corrected(wrong, right).await;
        let moved = f.transfer(-20, second).await;
        let (now, left) = (f.record_unit().await, f.left(&moved).await);
        assert_eq!(
            (now, left),
            (Some(second), Some(first)),
            "hire: {opened_by_a_hire}"
        );
    }
}

/// They had a department on a day of its own before the act, which changed it on the day it was typed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_placement_after_a_dated_department_counts_from_its_own_day(pool: PgPool) {
    let since = today() - Duration::days(400);
    let (f, [first, second, _], _) = hired(pool, true, since).await;
    let off = format!("DELETE FROM org_unit_placements WHERE org_unit_id = '{second}'");
    seed(&f.owner, f.org, off).await;
    f.transfer(-5, second).await;
    from_hire(&f, first).await;
    let late = f.transfer(-10, first).await;
    assert_eq!(f.record_unit().await, Some(first));
    f.rescind(&late).await;
    assert_eq!(f.record_unit().await, Some(first));
}
