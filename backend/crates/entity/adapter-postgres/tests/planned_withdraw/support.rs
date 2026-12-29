// SPDX-License-Identifier: LicenseRef-Proprietary
//! An operating company to plan changes for, and what its pages read of them.

use super::common::*;
use console_entity_adapter_postgres::{PgEntityError, PgEntityStore, Record};
use console_entity_application::{Actor, RegistrationStatusInput, Revision, WithdrawPlanned};
use console_entity_domain::legal_entity::LegalEntityInput;
use console_entity_domain::registration::RegistrationInput;
use console_entity_domain::workplace::WorkplaceInput;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_7B4C);
pub const DAY: &str = "2099-03-01";
pub const LATER: &str = "2099-06-01";
pub const TODAY: &str = "2026-02-02";

/// An operating company with its certificate and its workplace.
pub struct World {
    pub store: PgEntityStore,
    pub actor: Actor,
    pub entity: Uuid,
    pub registration: Uuid,
    pub workplace: Uuid,
}

impl World {
    pub async fn new(owner: &PgPool) -> Self {
        let (store, actor) = tenant(owner, ORG, "P").await;
        let company = corporation(ENTITY_NAME, "000211-0006241");
        let entity = store.create_entity(&cmd(&actor), company).await.unwrap();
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

    pub async fn company(&self) -> Value {
        let entity = self.store.get_entity(&self.actor, self.entity, true).await;
        serde_json::to_value(entity.unwrap()).unwrap()
    }

    pub async fn place(&self) -> Value {
        self.company().await["workplaces"][0].clone()
    }

    pub async fn change_workplace(
        &self,
        on: &str,
        over: WorkplaceInput,
    ) -> Result<(), PgEntityError> {
        let input = WorkplaceInput {
            registration_id: Some(self.registration),
            status: Some("CONTINUING".into()),
            insurance: None,
            ..over
        };
        let rev = change(&self.place().await, on, input);
        let (by, id) = (cmd(&self.actor), self.workplace);
        let saved = self.store.revise_workplace(&by, id, rev, port()).await;
        saved.map(|_| ())
    }

    pub async fn change_registration(&self, on: &str, over: RegistrationInput) {
        let rev = change(&self.company().await["registrations"][0], on, over);
        let status = RegistrationStatusInput {
            status: Some("CONTINUING".into()),
            ..Default::default()
        };
        let (by, id) = (cmd(&self.actor), self.registration);
        let saved = self.store.revise_registration(&by, id, rev, status).await;
        saved.unwrap();
    }

    pub async fn change_company(&self, on: &str, phone: &str) {
        let input = LegalEntityInput {
            main_phone: Some(phone.into()),
            ..corporation(ENTITY_NAME, "000211-0006241")
        };
        let rev = change(&self.company().await, on, input);
        let by = cmd(&self.actor);
        let saved = self.store.revise_entity(&by, self.entity, rev).await;
        saved.unwrap();
    }

    /// Take back what is planned for `day`, naming the version `read` gives; the refusal's code.
    pub async fn withdraw(&self, of: Record, read: &Value, day: &str) -> Result<(), &'static str> {
        let id = match of {
            Record::Entity => self.entity,
            Record::Registration => self.registration,
            Record::Workplace => self.workplace,
        };
        let body = WithdrawPlanned {
            expected_version: Some(version(read)),
            effective_from: Some(day.into()),
        };
        let by = cmd(&self.actor);
        let done = self.store.withdraw_planned(&by, of, id, body).await;
        done.map_err(|error| code(error).0)
    }
}

pub fn version(read: &Value) -> i32 {
    i32::try_from(read["newest_version"].as_i64().unwrap()).unwrap()
}

/// A change from `on` that names the version the read gives, as the page does.
pub fn change<T>(read: &Value, on: &str, input: T) -> Revision<T> {
    Revision {
        expected_version: Some(version(read)),
        effective_from: Some(on.into()),
        reason_code: Some("CHANGE".into()),
        input,
    }
}

pub fn office(name: &str, opened_on: &str, phone: Option<&str>) -> WorkplaceInput {
    WorkplaceInput {
        name: Some(name.into()),
        opened_on: Some(opened_on.into()),
        phone: phone.map(Into::into),
        ..workplace_from(Uuid::nil(), "HQ").input
    }
}

/// The history as its page lists it, oldest first: the day, the reason, the fields changed and whether it was taken back.
pub fn told(history: &[console_entity_application::RevisionEntry]) -> Vec<Value> {
    let line = |r: &console_entity_application::RevisionEntry| {
        let fields: Vec<_> = r.changes.iter().map(|c| c.field.clone()).collect();
        json!([
            r.effective_from.to_string(),
            r.reason_code,
            fields,
            r.withdrawn_at.is_some()
        ])
    };
    let changes = history
        .iter()
        .rev()
        .filter(|r| r.reason_code.as_deref() != Some("CREATE"));
    changes.map(line).collect()
}
