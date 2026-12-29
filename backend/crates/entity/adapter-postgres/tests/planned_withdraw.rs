// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A planned change is taken back before its day: it leaves every read but the history, and the record takes other
//! changes again. One whose day has come stays as it was written.

mod common;
#[path = "planned_withdraw/followed.rs"]
mod followed;
#[path = "planned_withdraw/support.rs"]
mod support;

use common::*;
use console_entity_adapter_postgres::Record;
use console_entity_application::WithdrawPlanned;
use console_entity_domain::registration::RegistrationInput;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_change_is_taken_back_and_the_next_one_applies(owner: PgPool) {
    let w = World::new(&owner).await;
    let before = w.place().await;
    let opened = before["current"]["opened_on"].as_str().unwrap();
    w.change_workplace(DAY, office("New name", opened, None))
        .await
        .unwrap();
    w.change_workplace(DAY, office("New name", opened, Some("+8225550177")))
        .await
        .unwrap();
    let phoned = office("HQ", opened, Some("+8225550178"));
    let locked = w.change_workplace(TODAY, phoned.clone()).await.unwrap_err();
    assert_eq!(
        code(locked).1,
        [("effective_from".to_owned(), "workplace_change_scheduled")]
    );

    w.withdraw(Record::Workplace, &w.place().await, DAY)
        .await
        .unwrap();

    let read = w.place().await;
    assert_eq!(read["scheduled"], json!([]));
    assert_eq!(
        read["newest_version"], 4,
        "an open page is told that the record moved on"
    );
    let same = |state: &Value| {
        let mut state = state.clone();
        // Written again after go-live, so with that day's version and way of changing.
        for k in ["version", "change_mode"] {
            state.as_object_mut().unwrap().remove(k);
        }
        state
    };
    assert_eq!(same(&read["current"]), same(&before["current"]));
    w.change_workplace(TODAY, phoned).await.unwrap();
    assert_eq!(w.place().await["current"]["phone"]["value"], "+8225550178");

    let history = w
        .store
        .workplace_history(&w.actor, w.workplace, true)
        .await
        .unwrap();
    assert_eq!(
        told(&history),
        [
            json!([DAY, "CHANGE", ["name"], true]),
            json!([DAY, "CHANGE", ["phone"], true]),
            json!([DAY, "PLANNED_WITHDRAWN", [], false]),
            json!([TODAY, "CHANGE", ["phone"], false]),
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_opening_day_corrected_in_the_planned_state_stays(owner: PgPool) {
    let w = World::new(&owner).await;
    let opened = w.place().await["current"]["opened_on"]
        .as_str()
        .unwrap()
        .to_owned();
    w.change_workplace(DAY, office("New name", &opened, None))
        .await
        .unwrap();
    w.change_workplace(DAY, office("New name", "2019-03-04", None))
        .await
        .unwrap();
    w.withdraw(Record::Workplace, &w.place().await, DAY)
        .await
        .unwrap();
    let now = w.place().await["current"].clone();
    assert_eq!(
        (&now["name"], &now["opened_on"]),
        (&json!("HQ"), &json!("2019-03-04"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_cannot_be_taken_back_is_refused_and_nothing_changes(owner: PgPool) {
    let w = World::new(&owner).await;
    let first = w.place().await;
    let of = Record::Workplace;
    let since = first["current"]["effective_from"].as_str().unwrap();
    let opened = first["current"]["opened_on"].as_str().unwrap();
    assert_eq!(
        w.withdraw(of, &first, DAY).await,
        Err("planned_change_gone")
    );
    assert_eq!(
        w.withdraw(of, &first, since).await,
        Err("planned_change_gone")
    );

    w.change_workplace(DAY, office("New name", opened, None))
        .await
        .unwrap();
    assert_eq!(w.withdraw(of, &first, DAY).await, Err("stale_revision"));
    w.change_workplace(LATER, office("Newer name", opened, None))
        .await
        .unwrap();
    let read = w.place().await;
    assert_eq!(
        w.withdraw(of, &read, DAY).await,
        Err("planned_change_followed")
    );
    assert_eq!(w.place().await, read);
    w.withdraw(of, &read, LATER).await.unwrap();
    w.withdraw(of, &w.place().await, DAY).await.unwrap();
    assert_eq!(w.place().await["scheduled"], json!([]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_sent_twice_takes_back_once(owner: PgPool) {
    let w = World::new(&owner).await;
    let opened = w.place().await["current"]["opened_on"]
        .as_str()
        .unwrap()
        .to_owned();
    w.change_workplace(DAY, office("New name", &opened, None))
        .await
        .unwrap();
    let body = WithdrawPlanned {
        expected_version: Some(2),
        effective_from: Some(DAY.into()),
    };
    let by = cmd(&w.actor);
    for _ in 0..2 {
        let again = w
            .store
            .withdraw_planned(&by, Record::Workplace, w.workplace, body.clone());
        again.await.unwrap();
    }
    assert_eq!(w.place().await["newest_version"], 3);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_change_is_taken_back(owner: PgPool) {
    let w = World::new(&owner).await;
    let before = w.company().await;
    w.change_company(DAY, "+8225550177").await;
    w.withdraw(Record::Entity, &w.company().await, DAY)
        .await
        .unwrap();
    let read = w.company().await;
    assert_eq!(read["scheduled"], json!([]));
    assert_eq!(
        read["current"]["representatives"],
        before["current"]["representatives"]
    );
    assert_eq!(
        read["current"]["main_phone"],
        before["current"]["main_phone"]
    );
    let history = w
        .store
        .entity_history(&w.actor, w.entity, true)
        .await
        .unwrap();
    assert_eq!(
        told(&history).split_off(1),
        [
            json!([DAY, "CHANGE", ["main_phone"], true]),
            json!([DAY, "PLANNED_WITHDRAWN", [], false]),
        ],
        "after the VAT unit its certificate gave it"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certificate_change_is_taken_back_with_the_vat_unit_it_gave_the_company(owner: PgPool) {
    let w = World::new(&owner).await;
    let before = w.company().await;
    let united = RegistrationInput {
        unit_taxation: Some(true),
        ..certificate("000-81-00009")
    };
    w.change_registration(DAY, united).await;
    let given = w.company().await;
    assert_eq!(given["scheduled"].as_array().unwrap().len(), 1);
    let certificate = &given["registrations"][0];
    assert_eq!(
        w.withdraw(Record::Entity, &given, DAY).await,
        Err("planned_change_certificate")
    );
    // The company's own change of that day stands on the unit, and goes without it.
    w.change_company(DAY, "+8225550177").await;
    assert_eq!(
        w.withdraw(Record::Registration, certificate, DAY).await,
        Err("planned_change_followed")
    );
    w.withdraw(Record::Entity, &w.company().await, DAY)
        .await
        .unwrap();
    let unit = |read: &Value| read["scheduled"][0]["vat_unit_mode"].clone();
    assert_eq!(unit(&w.company().await), unit(&given));

    w.withdraw(Record::Registration, certificate, DAY)
        .await
        .unwrap();
    let read = w.company().await;
    assert_eq!(read["scheduled"], json!([]));
    assert_eq!(
        read["current"]["vat_unit_mode"],
        before["current"]["vat_unit_mode"]
    );
    let certificate = &read["registrations"][0];
    assert_eq!(certificate["scheduled"], json!([]));
    let types = |read: &Value| read["registrations"][0]["current"]["business_types"].clone();
    assert_eq!(types(&read), types(&before));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_whose_day_has_come_is_never_marked(owner: PgPool) {
    let w = World::new(&owner).await;
    for (table, set) in [
        ("workplace_revisions", "withdrawn_at = now()"),
        ("legal_entity_revisions", "withdrawn_at = now()"),
        ("business_registration_revisions", "withdrawn_at = now()"),
    ] {
        let sql = sqlx::AssertSqlSafe(format!("UPDATE {table} SET {set}"));
        let error = sqlx::query(sql).execute(&owner).await.unwrap_err();
        assert!(
            error.to_string().contains("append-only entity record"),
            "{table}: {error}"
        );
    }
    let opened = w.place().await["current"]["opened_on"]
        .as_str()
        .unwrap()
        .to_owned();
    w.change_workplace(DAY, office("New name", &opened, None))
        .await
        .unwrap();
    let other = "UPDATE workplace_revisions SET withdrawn_at = now(), name = 'x' WHERE version = 2";
    let error = sqlx::query(other).execute(&owner).await.unwrap_err();
    assert!(
        error.to_string().contains("append-only entity record"),
        "{error}"
    );
}
