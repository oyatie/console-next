// SPDX-License-Identifier: LicenseRef-Proprietary
//! A transfer never says "done" when it moved nobody: without a legal entity on its day it is
//! refused, and whoever has only a department can be placed.
use super::first_placement_undo::{head, nowhere, placed, unplaced};
use super::initial_placement::{request, target};
use super::*;

const NOBODY: &str = "employee_unassigned";
const TOO_EARLY: &str = "effective_date_before_placement";

/// `(person has a department, events on record)`.
async fn written(f: &Fixture) -> (bool, i64) {
    sqlx::query_as(
        "SELECT org_unit_id IS NOT NULL, (SELECT count(*) FROM employee_lifecycle_events l \
           WHERE l.employee_id = e.id) FROM employees e WHERE id = $1",
    )
    .bind(f.employee)
    .fetch_one(&f.owner)
    .await
    .unwrap()
}

/// Leaves the person in `unit` without a legal entity, as older transfers and imports did.
async fn only_department(f: &Fixture, unit: Uuid) {
    let sql = format!(
        "UPDATE employees SET org_unit_id = '{unit}', org_unit = 'Sales' WHERE id = '{}'",
        f.employee
    );
    seed(&f.owner, f.org, sql).await;
}

fn transfer(unit: Uuid, on: &str) -> Value {
    event("TRANSFER", on, json!({ "to_org_unit_id": unit }))
}

pub(super) async fn from_hire(f: &Fixture, unit: Uuid) -> Value {
    let mut body = request(&[f.employee], unit, &day(0));
    body.place_from_hire = true;
    f.hr.bulk_lifecycle_events(f.principal.clone(), Uuid::new_v4().to_string(), body)
        .await
        .map_err(|e| (e.code, e.refusals))
        .unwrap()
}

/// Corrects an act of today to `unit`: the event that replaces it.
pub(super) async fn correct(f: &Fixture, act: &Value, unit: Uuid) -> Result<Uuid, &'static str> {
    let id = Uuid::parse_str(act["id"].as_str().unwrap()).unwrap();
    let body = json!({"replacement": transfer(unit, &day(0)), "reason_code": "INPUT_ERROR"});
    let body = serde_json::from_value(body).unwrap();
    f.hr.correct_lifecycle_event(f.principal.clone(), f.employee, id, body, None)
        .await
        .map(|done| done.id)
        .map_err(|e| e.code)
}

/// Placed, taken back, transferred (refused, nothing written), placed from the hire date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_taken_back_is_placed_not_transferred(pool: PgPool) {
    let (f, workplace, unit) = unplaced(pool, true).await;
    let hired = "UPDATE employees SET hire_date = '2024-03-04' WHERE org_id = ";
    seed(&f.owner, f.org, format!("{hired}'{}'", f.org)).await;
    let (event, _) = placed(&f, unit, &day(-3)).await;
    f.rescind(&event).await;
    let before = written(&f).await;
    for on in ["2024-03-04".to_owned(), day(0), day(5)] {
        let refused = f.record(transfer(unit, &on)).await.unwrap_err();
        assert_eq!(refused, (409, NOBODY.to_owned()), "{on}");
    }
    assert_eq!(written(&f).await, before);
    assert_eq!(head(&f).await, nowhere());
    from_hire(&f, unit).await;
    let from_the_hire_date = [("2024-03-04".into(), None, Some(workplace), "HIRE".into())];
    assert_eq!(f.live().await, from_the_hire_date);
}

/// A company may have departments before it has a legal entity.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_without_a_workplace_takes_people_without_a_legal_entity(pool: PgPool) {
    let (f, _, unit) = unplaced(pool, true).await;
    let off = format!("DELETE FROM org_unit_placements WHERE org_unit_id = '{unit}'");
    seed(&f.owner, f.org, off).await;
    f.record(transfer(unit, &day(0))).await.unwrap();
    assert_eq!((written(&f).await, f.live().await), ((true, 1), vec![]));
}

/// The placement itself is the change, today or on a day named; taking it back leaves the department.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_has_only_the_department_is_placed_there(pool: PgPool) {
    let (f, workplace, unit) = unplaced(pool, true).await;
    only_department(&f, unit).await;
    let done = from_hire(&f, unit).await;
    let from_the_opening = [("2021-05-01".into(), None, Some(workplace), "HIRE".into())];
    assert_eq!(f.live().await, from_the_opening);
    // Its note can be corrected, though the department was the same before.
    let corrected = correct(&f, &done["items"][0], unit).await.unwrap();
    assert_eq!(f.live().await, from_the_opening);
    f.rescind(&json!({ "id": corrected })).await;
    let (company, department, unplaced) = head(&f).await;
    assert_eq!((company, department, unplaced), (nowhere().0, true, true));

    placed(&f, unit, &day(5)).await;
    f.hr.apply_due(today() + Duration::days(5)).await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT state FROM employee_lifecycle_events WHERE employee_id = $1 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(f.employee)
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert_eq!(state, "APPLIED");
    // Placed there, the same act again changes nothing.
    let again = request(&[f.employee], unit, &day(6));
    let checked =
        f.hr.preview_bulk_lifecycle_events(f.principal.clone(), again)
            .await
            .unwrap();
    assert_eq!(checked.refusals[0]["code"], "lifecycle_noop");
}

/// Somebody who left and came back into a department at no workplace is placed from their return,
/// whether or not their first time here had a placement, and only once.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_came_back_is_placed_from_their_return(pool: PgPool) {
    for had_a_placement in [false, true] {
        let (f, workplace, unit) = unplaced(pool.clone(), true).await;
        let (entity, places) = f.entity(1).await;
        if had_a_placement {
            f.place_from(entity, places[0], "2022-01-03").await;
        }
        let left = format!(
            "UPDATE employment_assignments SET valid_to = '2024-02-01' WHERE employee_id = '{0}'; \
             UPDATE employees SET employment_status = 'EXITED', exit_date = '2024-01-31', \
               exit_on = '2024-01-31' WHERE id = '{0}'",
            f.employee
        );
        seed(&f.owner, f.org, left).await;
        let first = f.live().await;
        assert_eq!(first.len(), usize::from(had_a_placement));
        let without = f.unit_at(entity, places[0]).await;
        let off = format!("DELETE FROM org_unit_placements WHERE org_unit_id = '{without}'");
        seed(&f.owner, f.org, off).await;
        let back = json!({"hire_date": day(-2), "employment_type": "REGULAR", "org_unit_id": without,
            "position": "Staff", "phone": "010-0000-7601", "base_pay_won": 2_500_000, "acknowledge_open_exit_case": false, "idempotency_key": "back"});
        let back = serde_json::from_value(back).unwrap();
        f.hr.rehire_employee(f.principal.clone(), f.employee, back)
            .await
            .unwrap();
        assert_eq!(f.live().await, first);

        let done = from_hire(&f, unit).await;
        let mut both = first.clone();
        both.push((day(-2), None, Some(workplace), "HIRE".into()));
        assert_eq!(f.live().await, both);
        let twice = request(&[f.employee], unit, &day(0));
        let twice =
            f.hr.preview_bulk_lifecycle_events(f.principal.clone(), twice);
        assert_eq!(twice.await.unwrap().refusals[0]["code"], "lifecycle_noop");
        f.rescind(&done["items"][0]).await;
        assert_eq!(f.live().await, first);
        from_hire(&f, unit).await;
        assert_eq!(f.live().await, both);
    }
}

/// Leaving on a day already named, with no hire date on record: still placed, so a transfer moves them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_about_to_leave_without_a_hire_date_is_moved_not_placed(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, places) = f.entity(2).await;
    f.place_from(entity, places[0], "2022-01-03").await;
    let unit = f.unit_at(entity, places[1]).await;
    let leaving = format!(
        "UPDATE employment_assignments SET valid_to = '{1}' WHERE employee_id = '{0}'; \
         UPDATE employees SET hire_date = NULL, hire_on = NULL WHERE id = '{0}'",
        f.employee,
        day(10)
    );
    seed(&f.owner, f.org, leaving).await;
    let body = request(&[f.employee], unit, &day(0));
    f.hr.bulk_lifecycle_events(f.principal.clone(), Uuid::new_v4().to_string(), body)
        .await
        .map_err(|e| (e.code, e.refusals))
        .unwrap();
    let moved = (day(0), Some(day(10)), Some(places[1]), "TRANSFER".into());
    assert_eq!(f.live().await.last(), Some(&moved));
}

/// Placed today where work starts later: a correction to another place of work moves nobody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_placement_does_not_wander_before_it_starts(pool: PgPool) {
    let f = fixture(pool, false).await;
    let (workplace, unit) = target(&f, "2020-03-02", &day(30)).await;
    only_department(&f, unit).await;
    let (act, _) = placed(&f, unit, &day(0)).await;
    let from_the_opening = [(day(30), None, Some(workplace), "SETUP_BIND".into())];
    assert_eq!(f.live().await, from_the_opening);
    let (entity, elsewhere) = f.entity(1).await;
    let other = f.unit_at(entity, elsewhere[0]).await;
    assert_eq!(correct(&f, &act, other).await, Err(TOO_EARLY));
    correct(&f, &act, unit).await.unwrap();
    assert_eq!(f.live().await, from_the_opening);
}

/// Their placement at the same place of work starts later: only the department changes, on its true date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_changed_before_the_placement_keeps_its_date(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, workplaces) = f.entity(1).await;
    let unit = f.unit_at(entity, workplaces[0]).await;
    f.place_from(entity, workplaces[0], &day(-3)).await;
    let (live, before) = (f.live().await, written(&f).await.1);
    let done = f.record(transfer(unit, &day(-9))).await.unwrap();
    assert_eq!(done["effective_date"], day(-9));
    let many = request(&[f.employee], unit, &day(-8));
    let checked =
        f.hr.preview_bulk_lifecycle_events(f.principal.clone(), many);
    assert_eq!(checked.await.unwrap().refusals[0]["code"], "lifecycle_noop");
    assert_eq!(
        (f.live().await, written(&f).await),
        (live, (true, before + 1))
    );
}

/// Their placement elsewhere starts later: the refusal names its first day, on the card and for many people.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_before_the_first_day_of_the_placement_names_that_day(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, workplaces) = f.entity(2).await;
    let unit = f.unit_at(entity, workplaces[1]).await;
    f.place_from(entity, workplaces[0], &day(-3)).await;
    let (live, before) = (f.live().await, written(&f).await);
    for to in [
        json!({ "to_org_unit_id": unit }),
        json!({ "to_workplace_id": workplaces[1] }),
    ] {
        let body = serde_json::from_value(event("TRANSFER", &day(-9), to)).unwrap();
        let key = Uuid::new_v4().to_string();
        let refused =
            f.hr.record_lifecycle_event(f.principal.clone(), f.employee, key, body)
                .await
                .unwrap_err();
        assert_eq!((refused.status.as_u16(), refused.code), (422, TOO_EARLY));
        let named = json!([{ "field": "effective_date", "code": TOO_EARLY,
            "value": day(-9), "placed_from": day(-3) }]);
        assert_eq!(*refused.refusals.unwrap(), named);
    }
    let many = request(&[f.employee], unit, &day(-9));
    let checked =
        f.hr.preview_bulk_lifecycle_events(f.principal.clone(), many)
            .await
            .unwrap();
    assert_eq!(checked.refusals[0]["code"], TOO_EARLY);
    assert_eq!(checked.refusals[0]["field"], "effective_date");
    assert_eq!((f.live().await, written(&f).await), (live, before));
}
