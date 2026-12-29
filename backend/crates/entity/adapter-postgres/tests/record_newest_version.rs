// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A change dated before the row in force, or planned after it, leaves the next change of the record open: the read
//! gives the newest version whatever its date. A change made since the read is still refused.

mod common;

use common::*;
use console_entity_adapter_postgres::{PgEntityError, PgEntityStore};
use console_entity_application::{Actor, CloseLegalEntity, RegistrationStatusInput, Revision};
use console_entity_domain::legal_entity::LegalEntityInput;
use console_entity_domain::registration::RegistrationInput;
use console_entity_domain::workplace::WorkplaceInput;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_4E57);
const EARLIER: &str = "2019-03-04";
const PLANNED: &str = "2099-01-01";

type Refused = (&'static str, Vec<(String, &'static str)>);

fn refused<T>(saved: Result<T, PgEntityError>) -> Result<(), Refused> {
    saved.map(|_| ()).map_err(|error| {
        let (kind, fields, _) = code(error);
        (kind, fields)
    })
}

/// An operating company with its certificate and its workplace, the two on record since 2020-03-02.
struct World {
    store: PgEntityStore,
    actor: Actor,
    entity: Uuid,
    registration: Uuid,
    workplace: Uuid,
}

impl World {
    async fn new(owner: &PgPool) -> Self {
        let (store, actor) = tenant(owner, ORG, "N").await;
        let entity = corporation(ENTITY_NAME, "000211-0006241");
        let entity = store.create_entity(&cmd(&actor), entity).await.unwrap();
        let entity = entity.record.id;
        let registration = store
            .create_registration(&cmd(&actor), entity, certificate("000-81-00009"))
            .await
            .unwrap()
            .record
            .id;
        let office = workplace_from(registration, "HQ");
        let workplace = store
            .create_workplace(&cmd(&actor), entity, office, port())
            .await
            .unwrap()
            .record
            .id;
        set_operating(owner, ORG).await;
        Self {
            store,
            actor,
            entity,
            registration,
            workplace,
        }
    }

    /// The company as the page gets it.
    async fn read(&self) -> Value {
        let entity = self.store.get_entity(&self.actor, self.entity, true).await;
        serde_json::to_value(entity.unwrap()).unwrap()
    }

    async fn change_workplace(
        &self,
        read: &Value,
        on: &str,
        over: WorkplaceInput,
    ) -> Result<(), Refused> {
        let input = WorkplaceInput {
            registration_id: Some(self.registration),
            status: Some("CONTINUING".into()),
            ..over
        };
        let rev = revision(&read["workplaces"][0], on, input);
        let (by, id) = (cmd(&self.actor), self.workplace);
        refused(self.store.revise_workplace(&by, id, rev, port()).await)
    }

    async fn change_registration(
        &self,
        read: &Value,
        on: &str,
        over: RegistrationInput,
    ) -> Result<(), Refused> {
        let rev = revision(&read["registrations"][0], on, over);
        let status = RegistrationStatusInput {
            status: Some("CONTINUING".into()),
            ..Default::default()
        };
        let (by, id) = (cmd(&self.actor), self.registration);
        refused(self.store.revise_registration(&by, id, rev, status).await)
    }

    async fn change_entity(
        &self,
        read: &Value,
        on: &str,
        over: LegalEntityInput,
    ) -> Result<(), Refused> {
        let rev = revision(read, on, over);
        let by = cmd(&self.actor);
        refused(self.store.revise_entity(&by, self.entity, rev).await)
    }
}

/// A change from `on` that names the version the read gives, as the page does.
fn revision<T>(read: &Value, on: &str, input: T) -> Revision<T> {
    Revision {
        expected_version: read["newest_version"]
            .as_i64()
            .map(|v| i32::try_from(v).unwrap()),
        effective_from: Some(on.into()),
        reason_code: Some("CHANGE".into()),
        input,
    }
}

fn office(opened_on: &str, phone: Option<&str>) -> WorkplaceInput {
    WorkplaceInput {
        opened_on: Some(opened_on.into()),
        phone: phone.map(Into::into),
        insurance: None,
        ..workplace_from(Uuid::nil(), "HQ").input
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_opening_day_corrected_back_shows_and_leaves_the_workplace_open(owner: PgPool) {
    let w = World::new(&owner).await;
    let first = w.read().await;
    w.change_workplace(&first, EARLIER, office(EARLIER, None))
        .await
        .unwrap();

    // The row in force is still the first one; the opening day is the one the server counts placements from.
    let corrected = w.read().await;
    let place = &corrected["workplaces"][0];
    assert_eq!(place["current"]["version"], 1);
    assert_eq!(place["current"]["opened_on"], EARLIER);
    assert_eq!(place["newest_version"], 2);

    let phoned = office(EARLIER, Some("+8225550178"));
    w.change_workplace(&corrected, "2026-02-02", phoned.clone())
        .await
        .unwrap();
    let read = w.read().await;
    let now = &read["workplaces"][0]["current"];
    assert_eq!(now["phone"]["value"], "+8225550178");
    assert_eq!(now["opened_on"], EARLIER);

    // Read before the telephone number was recorded: somebody else's change is never written over.
    let late = w
        .change_workplace(&corrected, "2026-02-02", phoned)
        .await
        .unwrap_err();
    assert_eq!(late.0, "stale_revision");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_keeps_the_opening_day_corrected_back(owner: PgPool) {
    let w = World::new(&owner).await;
    let read = w.read().await;
    w.change_workplace(&read, EARLIER, office(EARLIER, None))
        .await
        .unwrap();
    let close = CloseLegalEntity {
        closed_on: Some("2026-01-31".into()),
        reason_code: Some("DISSOLVED".into()),
    };
    w.store
        .close_entity(&cmd(&w.actor), w.entity, close, port())
        .await
        .unwrap();
    let place = w.read().await["workplaces"][0].clone();
    assert_eq!(place["current"]["status"], "CLOSED");
    assert_eq!(place["current"]["opened_on"], EARLIER);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certificate_stays_open_after_a_backdated_and_a_planned_change(owner: PgPool) {
    let w = World::new(&owner).await;
    let with = |office: &str, email: Option<&str>| RegistrationInput {
        tax_office_label: Some(office.into()),
        e_invoice_email: email.map(Into::into),
        ..certificate("000-81-00009")
    };
    let first = w.read().await;
    w.change_registration(&first, EARLIER, with("Office B", None))
        .await
        .unwrap();
    let stale = w
        .change_registration(&first, "2026-02-02", with("Office B", None))
        .await
        .unwrap_err();
    assert_eq!(stale.0, "stale_revision");

    let read = w.read().await;
    w.change_registration(&read, PLANNED, with("Office C", None))
        .await
        .unwrap();

    // The planned state holds everything, so a change dated before it would be undone from its day on.
    let read = w.read().await;
    let certificate = &read["registrations"][0];
    let in_force = &first["registrations"][0]["current"];
    assert_eq!(&certificate["current"], in_force);
    let planned = certificate["scheduled"].as_array().unwrap();
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0]["effective_from"], PLANNED);
    assert_eq!(planned[0]["tax_office_label"], "Office C");
    assert_eq!(planned[0]["trade_name"], ENTITY_NAME);
    let mail = with("Office C", Some("tax@example.com"));
    let before = w
        .change_registration(&read, "2026-02-02", mail.clone())
        .await
        .unwrap_err();
    let from = "effective_from".to_owned();
    assert_eq!(before.1, [(from, "registration_change_scheduled")]);
    w.change_registration(&read, PLANNED, mail).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_stays_open_after_a_backdated_change(owner: PgPool) {
    let w = World::new(&owner).await;
    let with = |phone: &str| LegalEntityInput {
        main_phone: Some(phone.into()),
        ..corporation(ENTITY_NAME, "000211-0006241")
    };
    let first = w.read().await;
    w.change_entity(&first, EARLIER, with("+8225550177"))
        .await
        .unwrap();
    let read = w.read().await;
    let since = read["current"]["effective_from"].as_str().unwrap();
    assert_ne!(since, EARLIER, "the backdated row is not in force");
    w.change_entity(&read, since, with("+8225550178"))
        .await
        .unwrap();
    let now = w.read().await["current"].clone();
    assert_eq!(now["main_phone"]["value"], "+8225550178");
    let stale = w
        .change_entity(&read, since, with("+8225550179"))
        .await
        .unwrap_err();
    assert_eq!(stale.0, "stale_revision");
}
