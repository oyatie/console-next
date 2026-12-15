// SPDX-License-Identifier: LicenseRef-Proprietary
//! The contract's working day over HTTP: recorded whole, read back, refused in part or past its week.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_contract_working_day_is_recorded_read_back_and_refused_when_it_does_not_fit(
    pool: PgPool,
) {
    let (c, id, _, _) = fixture(&pool).await;
    let path = format!("/api/v1/employees/{id}/contracts");
    let four_days = json!({"kind":"OPEN_ENDED","start_date":"2026-01-02","wage_won":3_000_000,
        "pay_unit":"MONTHLY","weekly_minutes":1920,"daily_minutes":480,
        "scheduled_days_per_week":4,"weekly_paid_minutes":384});
    let (s, row) = c.call("POST", &path, Some(four_days.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{row}");
    let (s, list) = c.call("GET", &path, None).await;
    assert_eq!(s, StatusCode::OK, "{list}");
    let read = &list["items"][0];
    for field in [
        "weekly_minutes",
        "daily_minutes",
        "scheduled_days_per_week",
        "weekly_paid_minutes",
    ] {
        assert_eq!(read[field], four_days[field], "{field}: {list}");
    }
    for (change, code) in [
        (
            json!({"weekly_paid_minutes": null}),
            "contract_schedule_incomplete",
        ),
        (
            json!({"scheduled_days_per_week": 3}),
            "contract_schedule_invalid",
        ),
        (
            json!({"weekly_paid_minutes": 2304}),
            "contract_schedule_invalid",
        ),
    ] {
        let mut body = four_days.clone();
        body["supersedes_id"] = row["id"].clone();
        for (key, value) in change.as_object().unwrap() {
            body[key] = value.clone();
        }
        let (s, v) = c.call("POST", &path, Some(body)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(v["error"]["code"], code, "{v}");
    }
    let (_, after) = c.call("GET", &path, None).await;
    assert_eq!(after["items"].as_array().unwrap().len(), 1, "{after}");
}
