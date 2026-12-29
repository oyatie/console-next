// SPDX-License-Identifier: LicenseRef-Proprietary
//! The settings read names what really applies to overtime while the work rules are unconfirmed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod settings_support;
use console_platform_db::{DbError, with_org_conn};
use console_settings_adapter_postgres::{
    NewOvertimeAttestation, PgSettingsStore, record_attestation,
    resolve_overtime_recognition_on_date_in_tx,
};
use console_settings_application::Actor;
use console_settings_domain::{SettingKey, SettingValue};
use settings_support::*;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::offset};

const APPROVAL: SettingValue = SettingValue::Code("approval");
const RECORDED: SettingValue = SettingValue::Code("recorded");

fn today() -> Date {
    OffsetDateTime::now_utc().to_offset(offset!(+9)).date()
}

/// The stored value, what applies instead of it, and whether some layer is called the deciding one.
async fn shown(
    store: &PgSettingsStore,
    actor: Actor,
) -> (SettingValue, Option<SettingValue>, bool) {
    let listed = store.list_live_effective(actor.org, None).await.unwrap();
    let waiting = (listed.items.iter())
        .filter(|item| item.until_confirmed.is_some())
        .all(|item| item.key == SettingKey::AttendanceOvertimeRecognition);
    assert!(waiting, "no other setting waits for a confirmation");
    let mut items = listed.items.into_iter();
    let item = items
        .find(|item| item.key == SettingKey::AttendanceOvertimeRecognition)
        .unwrap();
    let decided = item.chain.iter().any(|layer| layer.deciding);
    (item.value.unwrap(), item.until_confirmed, decided)
}

async fn applied_on(pool: &PgPool, actor: Actor, day: Date) -> SettingValue {
    let code = with_org_conn::<_, _, DbError>(pool, actor.org, move |tx| {
        Box::pin(async move {
            let now = sqlx::query_scalar("SELECT clock_timestamp()")
                .fetch_one(tx.as_mut())
                .await?;
            let conn = tx.as_mut();
            Ok(resolve_overtime_recognition_on_date_in_tx(conn, actor.org, None, day, now).await)
        })
    });
    SettingValue::Code(code.await.unwrap().unwrap())
}

async fn confirm(pool: &PgPool, actor: Actor, confirmed_on: Date) {
    let confirmation = NewOvertimeAttestation {
        scope_entity_id: None,
        confirmed_on,
        rule_reference: "Work rules, article 32".into(),
        worker_notice_method: "Notice board".into(),
        statutory_basis: None,
    };
    record_attestation(pool, actor.org, actor.user, confirmation, audit())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_untouched_company_is_shown_that_recorded_overtime_is_paid(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    assert_eq!(applied_on(&pool, actor, today()).await, RECORDED);
    let expected = (APPROVAL, Some(RECORDED), false);
    assert_eq!(shown(&store, actor).await, expected);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmation_applies_from_the_day_after(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    confirm(&pool, actor, today()).await;
    assert_eq!(applied_on(&pool, actor, today()).await, RECORDED);
    let tomorrow = today() + Duration::days(1);
    assert_eq!(applied_on(&pool, actor, tomorrow).await, APPROVAL);
    let expected = (APPROVAL, Some(RECORDED), false);
    assert_eq!(shown(&store, actor).await, expected);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmed_company_is_shown_its_choice(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    confirm(&pool, actor, today() - Duration::days(1)).await;
    assert_eq!(applied_on(&pool, actor, today()).await, APPROVAL);
    assert_eq!(shown(&store, actor).await, (APPROVAL, None, true));
}
