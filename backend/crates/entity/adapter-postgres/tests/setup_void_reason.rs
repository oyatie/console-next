// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a legal entity or a certificate is deleted with no reason asked;
//! the record keeps the setup-delete marker. After go-live the same request without one is refused.

mod common;

use common::*;
use console_entity_application::VoidRecord;
use sqlx::PgPool;
use uuid::Uuid;

const NONE: fn() -> VoidRecord = || VoidRecord { reason_code: None };

const ENTITY: &str = "SELECT void_reason_code FROM legal_entities WHERE id = $1";
const CERTIFICATE: &str = "SELECT void_reason_code FROM business_registrations WHERE id = $1";

async fn void_reason(owner: &PgPool, sql: &'static str, id: Uuid) -> Option<String> {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn entity_and_certificate(
    store: &console_entity_adapter_postgres::PgEntityStore,
    actor: &console_entity_application::Actor,
) -> (Uuid, Uuid) {
    let entity = store
        .create_entity(&cmd(actor), corporation(ENTITY_NAME, "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(actor), entity, certificate("000-81-00009"))
        .await
        .unwrap()
        .record
        .id;
    (entity, reg)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_certificate_and_an_entity_are_deleted_without_a_reason(owner: PgPool) {
    const ORG: Uuid = Uuid::from_u128(0xA300_0000_0000_0000_0000_0000_0C0D_0104);
    let (store, actor) = tenant(&owner, ORG, "A").await;
    let (entity, reg) = entity_and_certificate(&store, &actor).await;
    store
        .void_registration(&cmd(&actor), reg, NONE())
        .await
        .unwrap();
    assert_eq!(
        void_reason(&owner, CERTIFICATE, reg).await.as_deref(),
        Some("SETUP_DELETE")
    );
    store
        .void_entity(&cmd(&actor), entity, NONE(), port())
        .await
        .unwrap();
    assert_eq!(
        void_reason(&owner, ENTITY, entity).await.as_deref(),
        Some("SETUP_DELETE")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_an_entity_delete_without_a_reason_is_refused(owner: PgPool) {
    const ORG: Uuid = Uuid::from_u128(0xA400_0000_0000_0000_0000_0000_0C0D_0105);
    let (store, actor) = tenant(&owner, ORG, "B").await;
    let (entity, _) = entity_and_certificate(&store, &actor).await;
    set_operating(&owner, ORG).await;
    let (_, fields, _) = code(
        store
            .void_entity(&cmd(&actor), entity, NONE(), port())
            .await
            .unwrap_err(),
    );
    assert_eq!(fields, [("reason_code".to_owned(), "required")]);
    assert_eq!(void_reason(&owner, ENTITY, entity).await, None);
}
