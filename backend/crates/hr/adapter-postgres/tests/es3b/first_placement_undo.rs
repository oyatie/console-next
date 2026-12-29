// SPDX-License-Identifier: LicenseRef-Proprietary
//! Taking back the act that gave a person their first workplace leaves them with none, and with no
//! legal entity, as before it. Placed from the hire date, they are from then on the company's.
use super::initial_placement::{request, target};
use super::*;
use console_hr_domain::import::plan::ENTITY_UNDECIDED as UNDECIDED;

/// An unplaced person of a company past go-live, and a department at an open workplace.
async fn unplaced(pool: PgPool, live: bool) -> (Fixture, Uuid, Uuid) {
    let f = fixture(pool, live).await;
    let (workplace, unit) = target(&f, "2020-03-02", "2021-05-01").await;
    seed(
        &f.owner,
        f.org,
        format!(
            "UPDATE employees SET company = '{UNDECIDED}' WHERE id = '{}'",
            f.employee
        ),
    )
    .await;
    (f, workplace, unit)
}

/// Places the person through the bulk act; the event it recorded and its batch.
async fn placed(f: &Fixture, unit: Uuid, on: &str) -> (Value, Uuid) {
    let done =
        f.hr.bulk_lifecycle_events(
            f.principal.clone(),
            Uuid::new_v4().to_string(),
            request(&[f.employee], unit, on),
        )
        .await
        .unwrap();
    let batch = Uuid::parse_str(done["batch_id"].as_str().unwrap()).unwrap();
    (done["items"][0].clone(), batch)
}

/// `(company, has a department, is in the queue of unplaced people)`.
async fn head(f: &Fixture) -> (String, bool, bool) {
    sqlx::query_as(
        "SELECT e.company, e.org_unit_id IS NOT NULL, \
           EXISTS (SELECT 1 FROM employment_unplaced_people u WHERE u.employee_id = e.id) \
         FROM employees e WHERE e.id = $1",
    )
    .bind(f.employee)
    .fetch_one(&f.owner)
    .await
    .unwrap()
}

fn nowhere() -> (String, bool, bool) {
    (UNDECIDED.into(), false, true)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_placement_taken_back_leaves_no_place_and_can_be_made_again(pool: PgPool) {
    let (f, workplace, unit) = unplaced(pool, true).await;
    let (event, _) = placed(&f, unit, &day(0)).await;
    assert_eq!(head(&f).await, ("Co".into(), true, false));
    f.rescind(&event).await;
    assert_eq!(f.live().await, []);
    assert_eq!(head(&f).await, nowhere());
    placed(&f, unit, &day(-3)).await;
    assert_eq!(
        f.live().await,
        [(day(-3), None, Some(workplace), "HIRE".into())]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_whole_batch_taken_back_takes_back_booked_first_placements_too(pool: PgPool) {
    let (f, _, unit) = unplaced(pool, true).await;
    for on in [day(0), day(5)] {
        let (_, batch) = placed(&f, unit, &on).await;
        assert_eq!(f.live().await.len(), 1);
        let undo: RescindLifecycleEventRequest =
            serde_json::from_value(json!({"reason_code": "INPUT_ERROR", "confirm_cascades": true}))
                .unwrap();
        f.hr.rescind_lifecycle_batch(f.principal.clone(), batch, undo)
            .await
            .unwrap();
        assert_eq!(f.live().await, [], "{on}");
        assert_eq!(head(&f).await, nowhere(), "{on}");
    }
}

/// The correction keeps the placement; the row still names the act it corrected.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_first_placement_is_taken_back_with_its_correction(pool: PgPool) {
    let (f, workplace, unit) = unplaced(pool, false).await;
    let (event, _) = placed(&f, unit, &day(0)).await;
    let from_opening = [(
        "2021-05-01".to_owned(),
        None,
        Some(workplace),
        "SETUP_BIND".to_owned(),
    )];
    let id = Uuid::parse_str(event["id"].as_str().unwrap()).unwrap();
    let corrected =
        f.hr.correct_lifecycle_event(
            f.principal.clone(),
            f.employee,
            id,
            serde_json::from_value(json!({"replacement": event_at(unit)})).unwrap(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(f.live().await, from_opening);
    f.rescind(&json!({ "id": corrected.id })).await;
    assert_eq!(f.live().await, []);
    assert_eq!(head(&f).await, nowhere());
}

fn event_at(unit: Uuid) -> Value {
    event("TRANSFER", &day(0), json!({ "to_org_unit_id": unit }))
}

/// A month whose payroll is closed keeps the people it paid.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_payroll_month_keeps_the_first_placement_it_read(pool: PgPool) {
    let (f, _, unit) = unplaced(pool, true).await;
    let (event, _) = placed(&f, unit, &day(-40)).await;
    close(&f, day(-35), day(-5)).await;
    let id = Uuid::parse_str(event["id"].as_str().unwrap()).unwrap();
    let undo =
        serde_json::from_value(json!({"reason_code": "INPUT_ERROR", "confirm_cascades": true}))
            .unwrap();
    let refused =
        f.hr.rescind_lifecycle_event(f.principal.clone(), f.employee, id, undo)
            .await
            .unwrap_err();
    assert_eq!(refused.code, "period_locked");
    assert_eq!(f.live().await.len(), 1);
}

async fn close(f: &Fixture, from: String, to: String) {
    seed(
        &f.owner,
        f.org,
        format!(
            "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
             VALUES ('{}', 'payroll', '{from}', '{to}', 'closed', '{}')",
            f.org, f.user
        ),
    )
    .await;
}

/// Without a date asked, a person who never had a place is placed as set-up places them: from the
/// hire date, or the opening when that is later. Closed payroll months are named, not reopened.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_first_placement_can_start_at_the_hire_date(pool: PgPool) {
    let (f, workplace, unit) = unplaced(pool, true).await;
    let body = || {
        let mut body = request(&[f.employee], unit, &day(0));
        body.place_from_hire = true;
        body
    };
    close(&f, day(-35), day(-5)).await;
    let checked =
        f.hr.preview_bulk_lifecycle_events(f.principal.clone(), body())
            .await
            .unwrap();
    assert_eq!(checked.refusals[0]["code"], "period_locked");
    seed(
        &f.owner,
        f.org,
        format!(
            "DELETE FROM period_locks WHERE org_id = '{0}'; \
             UPDATE employees SET hire_date = '2024-03-04' WHERE org_id = '{0}'",
            f.org
        ),
    )
    .await;
    f.hr.bulk_lifecycle_events(f.principal.clone(), Uuid::new_v4().to_string(), body())
        .await
        .unwrap();
    assert_eq!(
        f.live().await,
        [("2024-03-04".into(), None, Some(workplace), "HIRE".into())]
    );
}
