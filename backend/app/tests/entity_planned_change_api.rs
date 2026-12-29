// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A planned change taken back over HTTP: by whoever may make it and by nobody else, for a workplace, a company and a
//! certificate; the record is open again and the history keeps the plan.

use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

#[path = "support/http.rs"]
mod support;
use support::{Ctx, add_user, ctx, entity_body, structure, tenant};

#[path = "support/refusals.rs"]
mod refusals;
use refusals::refused;

const ADMIN: &[&str] = &["SUPER_ADMIN"];
const DAY: &str = "2099-03-01";

async fn get(c: &Ctx, uri: &str) -> Value {
    let (status, body) = c.call("GET", uri, None).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    body
}

/// Plans `body` for the day; the press that takes it back.
async fn plan(c: &Ctx, uri: &str, mut body: Value, newest: &Value) -> Value {
    body["expected_version"] = newest.clone();
    body["effective_from"] = json!(DAY);
    body["reason_code"] = json!("CHANGE");
    let (status, saved) = c.call("PUT", uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {saved}");
    json!({ "effective_from": DAY, "expected_version": newest.as_i64().unwrap() + 1 })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn who_may_change_a_record_takes_its_planned_change_back(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    let c = ctx(&pool, org, owner, ADMIN, None).await;
    let (entity, place, ..) = structure(&c).await;
    let company = format!("/api/v1/legal-entities/{entity}");
    let uri = format!("/api/v1/workplaces/{place}");
    let read = get(&c, &company).await;
    let w = &read["workplaces"][0];
    let renamed = json!({
        "name": "New name", "registration_id": w["registration_id"], "same_address_as_registration": true,
        "opened_on": w["current"]["opened_on"], "status": "CONTINUING",
    });
    let press = plan(&c, &uri, renamed, &w["newest_version"]).await;
    let member = add_user(&pool, org, &["MEMBER"]).await;
    let member = ctx(&pool, org, member, &["MEMBER"], None).await;
    let path = format!("{uri}/planned-change/withdraw");
    refused(
        &pool,
        &member,
        "POST",
        &path,
        Some(press.clone()),
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;
    let (status, body) = c.call("POST", &path, Some(press.clone())).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let read = get(&c, &company).await;
    assert_eq!(read["workplaces"][0]["scheduled"], json!([]));
    let told = get(&c, &format!("{uri}/revisions")).await;
    assert_eq!(told["items"][0]["reason_code"], "PLANNED_WITHDRAWN");
    assert!(told["items"][0]["withdrawn_at"].is_null());
    assert_eq!(told["items"][1]["effective_from"], DAY);
    assert!(told["items"][1]["withdrawn_at"].is_string(), "{told}");
    refused(
        &pool,
        &c,
        "POST",
        &path,
        Some(json!({ "effective_from": DAY, "expected_version": read["workplaces"][0]["newest_version"] })),
        StatusCode::CONFLICT,
        "planned_change_gone",
    )
    .await;

    let mut phoned = entity_body();
    phoned["main_phone"] = json!("+8225550177");
    let press = plan(&c, &company, phoned, &read["newest_version"]).await;
    let (status, body) = c
        .call(
            "POST",
            &format!("{company}/planned-change/withdraw"),
            Some(press),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(get(&c, &company).await["scheduled"], json!([]));

    let certificate = &read["registrations"][0];
    refused(
        &pool,
        &c,
        "POST",
        &format!(
            "/api/v1/business-registrations/{}/planned-change/withdraw",
            certificate["id"].as_str().unwrap()
        ),
        Some(json!({ "effective_from": DAY, "expected_version": certificate["newest_version"] })),
        StatusCode::CONFLICT,
        "planned_change_gone",
    )
    .await;
}
