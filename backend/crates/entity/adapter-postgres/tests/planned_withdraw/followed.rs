// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace at its certificate's address follows the certificate, whatever is planned for that and taken back.

use super::common::{address, certificate};
use super::support::*;
use console_entity_adapter_postgres::Record;
use console_entity_application::ReadOptions;
use console_entity_domain::registration::RegistrationInput;
use serde_json::json;
use sqlx::PgPool;

const PLANNED: &str = "부산광역시 해운대구 센텀중앙로 79";
const MOVED: &str = "대전광역시 서구 둔산로 100";
const OWN: &str = "인천광역시 연수구 송도과학로 32";

fn at_road(road: Option<&str>) -> RegistrationInput {
    let now = certificate("000-81-00009");
    RegistrationInput {
        business_address: road.map(address).or(now.business_address.clone()),
        ..now
    }
}

/// Where the workplace is on `day`, and whether that is its certificate's address.
async fn place_on(w: &World, day: &str) -> (String, bool) {
    let day = time::Date::parse(day, &time::format_description::well_known::Iso8601::DATE);
    let on = ReadOptions {
        as_of: Some(day.unwrap()),
        known_at: None,
    };
    let read = w.store.get_entity_at(&w.actor, w.entity, true, on).await;
    let state = read.unwrap().workplaces[0].current.clone().unwrap();
    let road = state.address.unwrap().road_addr_part1;
    (road, state.same_address_as_registration)
}

/// The workplace takes a phone today and another later while `plan` stands, which is then taken back.
async fn changed_under(w: &World, plan: RegistrationInput) {
    let here = place_on(w, TODAY).await;
    let then = plan.business_address.clone().unwrap().road_addr_part1;
    w.change_registration(DAY, plan).await;
    let opened = w.place().await["current"]["opened_on"].clone();
    for (on, phone) in [(TODAY, "+8225550178"), (LATER, "+8225550179")] {
        let phoned = office("HQ", opened.as_str().unwrap(), Some(phone));
        w.change_workplace(on, phoned).await.unwrap();
    }
    assert_eq!(place_on(w, TODAY).await, here);
    for on in [DAY, LATER] {
        assert_eq!(place_on(w, on).await, (then.clone().unwrap(), true), "{on}");
    }

    let certificate = w.company().await["registrations"][0].clone();
    let done = w.withdraw(Record::Registration, &certificate, DAY).await;
    done.unwrap();
    for on in [TODAY, DAY, LATER] {
        assert_eq!(place_on(w, on).await, here, "{on}");
    }
    let history = w.store.workplace_history(&w.actor, w.workplace, true).await;
    assert_eq!(
        told(&history.unwrap()),
        [
            json!([TODAY, "CHANGE", ["phone"], false]),
            json!([LATER, "CHANGE", ["phone"], false]),
        ],
        "it never moved"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_stays_when_its_certificates_move_is_taken_back(owner: PgPool) {
    let w = World::new(&owner).await;
    changed_under(&w, at_road(Some(PLANNED))).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_follows_its_certificate_after_another_plan_is_taken_back(owner: PgPool) {
    let w = World::new(&owner).await;
    let named = RegistrationInput {
        e_invoice_email: Some("tax@example.com".into()),
        ..at_road(None)
    };
    changed_under(&w, named).await;
    w.change_registration(TODAY, at_road(Some(MOVED))).await;
    for on in [TODAY, LATER] {
        assert_eq!(place_on(&w, on).await, (MOVED.to_owned(), true), "{on}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_with_an_address_of_its_own_keeps_it(owner: PgPool) {
    let w = World::new(&owner).await;
    w.change_registration(DAY, at_road(Some(PLANNED))).await;
    let opened = w.place().await["current"]["opened_on"].clone();
    let mut own = office("HQ", opened.as_str().unwrap(), None);
    own.same_address_as_registration = false;
    own.address = Some(address(OWN));
    w.change_workplace(TODAY, own).await.unwrap();
    let certificate = w.company().await["registrations"][0].clone();
    let done = w.withdraw(Record::Registration, &certificate, DAY).await;
    done.unwrap();
    for on in [TODAY, DAY] {
        assert_eq!(place_on(&w, on).await, (OWN.to_owned(), false), "{on}");
    }
}
