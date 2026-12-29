// SPDX-License-Identifier: LicenseRef-Proprietary
//! A transfer that names the recorded place of work: dated, scheduled, read as of a date and undone.

use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Fixture, event, fixture};
use console_hr_adapter_postgres::directory::read_filters::EmployeeListQuery;

type Place = (Option<String>, Option<String>);

async fn place(f: &Fixture, employee: Uuid) -> Place {
    sqlx::query_as("SELECT worksite_name, worksite_address FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_one(&f.owner)
        .await
        .unwrap()
}

async fn place_on(f: &Fixture, on: &str) -> Value {
    let query: EmployeeListQuery = serde_json::from_value(json!({ "as_of": on })).unwrap();
    let page = (f.hr.list_employees(f.principal.clone(), query).await).unwrap();
    let page = serde_json::to_value(page).unwrap();
    json!([
        page["items"][0]["worksite_name"],
        page["items"][0]["worksite"]
    ])
}

fn at(name: &str, address: Option<&str>) -> Place {
    (Some(name.into()), address.map(Into::into))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_writes_the_recorded_place_of_work_and_a_rescission_restores_it(pool: PgPool) {
    let f = fixture(pool).await;
    let e = f.employee(None).await;
    sqlx::query("UPDATE employees SET worksite_name = 'Plant 1', worksite_address = '9 Hill Road'")
        .execute(&f.owner)
        .await
        .unwrap();
    let to = |on: &str, name: &str, address: Option<&str>| {
        let place = json!({"to_worksite_name": name, "to_worksite_address": address});
        event("TRANSFER", on, place)
    };

    let same = f.record(e, to("2026-09-01", " Plant 1 ", None)).await;
    assert_eq!(same.unwrap_err(), (422, "lifecycle_noop".to_owned()));
    let nowhere = json!({"to_worksite_address": "1 Harbour Road"});
    let nowhere = f.record(e, event("TRANSFER", "2026-09-01", nowhere)).await;
    assert_eq!(nowhere.unwrap_err().0, 422);

    // Neither a department nor a workplace is needed; the old place's address does not stay on.
    let moved = f
        .record(e, to("2026-09-01", "Plant 2", None))
        .await
        .unwrap();
    assert_eq!(
        (
            &moved["from_worksite_name"],
            &moved["from_worksite_address"],
            &moved["to_worksite_name"]
        ),
        (&json!("Plant 1"), &json!("9 Hill Road"), &json!("Plant 2"))
    );
    assert_eq!(place(&f, e).await, at("Plant 2", None));
    assert_eq!(
        place_on(&f, "2026-08-31").await,
        json!(["Plant 1", "9 Hill Road"])
    );
    assert_eq!(place_on(&f, "2026-09-01").await, json!(["Plant 2", null]));

    f.rescind(e, &moved).await;
    assert_eq!(place(&f, e).await, at("Plant 1", Some("9 Hill Road")));

    // A scheduled one waits for its date and records the place it then met.
    let on = time::OffsetDateTime::now_utc().date() + time::Duration::days(30);
    let later = to(&on.to_string(), "Plant 3", Some("5 Mill Lane"));
    let later = f.record(e, later).await.unwrap();
    assert_eq!(later["state"], "SCHEDULED");
    assert_eq!(place(&f, e).await, at("Plant 1", Some("9 Hill Road")));
    sqlx::query("UPDATE employees SET worksite_address = '11 Hill Road'")
        .execute(&f.owner)
        .await
        .unwrap();
    f.hr.apply_due(on).await.unwrap();
    assert_eq!(place(&f, e).await, at("Plant 3", Some("5 Mill Lane")));
    let met: Option<String> = sqlx::query_scalar(
        "SELECT from_worksite_address FROM employee_lifecycle_events WHERE id = $1",
    )
    .bind(Uuid::parse_str(later["id"].as_str().unwrap()).unwrap())
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert_eq!(met.as_deref(), Some("11 Hill Road"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_place_of_work_put_right_since_stays_when_its_transfer_is_taken_back(pool: PgPool) {
    let f = fixture(pool).await;
    let e = f.employee(None).await;
    let put = async |place: &str| {
        let sql = format!("UPDATE employees SET worksite_name = '{place}'");
        let done = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&f.owner);
        done.await.unwrap();
    };
    put("Plant 1").await;
    let moved = json!({"to_worksite_name": "Plant 2"});
    let moved = f
        .record(e, event("TRANSFER", "2026-09-01", moved))
        .await
        .unwrap();
    put("Plant 2 East").await;
    f.rescind(e, &moved).await;
    assert_eq!(place(&f, e).await, at("Plant 2 East", None));
}
