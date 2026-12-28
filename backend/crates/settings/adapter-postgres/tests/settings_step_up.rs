// SPDX-License-Identifier: LicenseRef-Proprietary
//! After go-live a loosening needs a passkey signature over exactly this setting, value and scope.
//! Every signature here comes from a real ceremony; no row is put in by hand.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod settings_support;
use console_kernel_core::KernelError;
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use console_settings_adapter_postgres::{StepUp, settings_change_binding};
use console_settings_application::{Actor, ChangeFacts};
use console_settings_domain::{Direction, SettingValue};
use serde_json::{Value, json};
use settings_support::*;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// What Cedar asks for: a loosening carries a verified signature.
fn needs_signature(facts: &ChangeFacts) -> Result<(), KernelError> {
    if facts.direction == Direction::Loosen && !facts.step_up {
        return Err(KernelError::forbidden("step-up").with_code("step_up_required"));
    }
    Ok(())
}

/// The envelope the page sends for `value` of `key` at `scope`, as JSON so that it can be sent twice.
async fn sign(
    pool: &PgPool,
    passkey: &mut SoftKey,
    actor: Actor,
    (scope, key, value): (Option<Uuid>, &str, i64),
) -> Value {
    let binding = settings_change_binding(scope, key.parse().unwrap(), &SettingValue::Int(value));
    passkey.bound_step_up(pool, actor.user, binding).await
}

fn step_up(envelope: &Value) -> Option<StepUp> {
    Some(StepUp {
        passkeys: passkey_service(),
        envelope: serde_json::from_value(envelope.clone()).unwrap(),
    })
}

async fn written(pool: &PgPool, actor: Actor) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM tenant_setting_overrides WHERE org_id = $1), \
         (SELECT count(*) FROM step_up_assertions WHERE org_id = $1)",
    )
    .bind(actor.org.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_signed_loosening_after_go_live_is_kept_with_its_signature(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    hire_someone(&pool, actor.org).await;
    go_live(&pool, actor).await;
    let mut passkey = SoftKey::enroll(&pool, actor.org, actor.user).await;

    let unsigned = store
        .change_setting(
            actor,
            change(json!(60), None),
            None,
            audit(),
            needs_signature,
        )
        .await;
    assert_eq!(code(unsigned), "step_up_required");
    assert_eq!(written(&pool, actor).await, (0, 0));

    let envelope = sign(&pool, &mut passkey, actor, (None, KEY, 60)).await;
    let before = OffsetDateTime::now_utc();
    let view = store
        .change_setting(
            actor,
            change(json!(60), None),
            step_up(&envelope),
            audit(),
            needs_signature,
        )
        .await
        .unwrap();
    assert_eq!(view.direction, Direction::Loosen);
    let wait = view.effective_from - before;
    assert!(
        wait >= Duration::hours(24) && wait < Duration::hours(25),
        "no date = the earliest allowed, got {wait}"
    );

    let (ceremony, kind, object, audited): (Uuid, String, Uuid, String) = sqlx::query_as(
        "SELECT s.ceremony_id, s.action_kind, s.object_id, a.after_snap->>'step_up_assertion_id' \
         FROM tenant_setting_overrides o \
         JOIN step_up_assertions s ON s.org_id = o.org_id AND s.ceremony_id = o.step_up_assertion_id \
         JOIN audit_events a ON a.org_id = o.org_id AND a.target_id = o.id::text \
         WHERE o.org_id = $1 AND o.id = $2",
    )
    .bind(actor.org.as_uuid())
    .bind(view.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(json!(ceremony), envelope["assertion"]["ceremony_id"]);
    assert_eq!((kind.as_str(), object), ("SETTINGS_CHANGE", Uuid::nil()));
    assert_eq!(audited, ceremony.to_string());

    // 45 days after the 60 are fewer than those, and still more than the 30 of today: the history says
    // what the save said.
    let envelope = sign(&pool, &mut passkey, actor, (None, KEY, 45)).await;
    let later = Some(OffsetDateTime::now_utc() + Duration::days(3));
    let view = store
        .change_setting(
            actor,
            change(json!(45), later),
            step_up(&envelope),
            audit(),
            needs_signature,
        )
        .await
        .unwrap();
    assert_eq!(view.direction, Direction::Loosen);
    let history = store.history(actor.org, KEY.parse().unwrap(), None).await;
    let said: Vec<_> = (history.unwrap().items.into_iter())
        .map(|row| (row.value, row.direction))
        .collect();
    assert_eq!(
        said,
        [
            (json!(45), Direction::Loosen),
            (json!(60), Direction::Loosen)
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_signature_covers_one_setting_one_value_one_scope_and_one_use(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    hire_someone(&pool, actor.org).await;
    go_live(&pool, actor).await;
    let mut passkey = SoftKey::enroll(&pool, actor.org, actor.user).await;

    for signed_for in [
        (None, KEY, 61),
        (None, "approval.overdue.escalate_after_business_days", 60),
        (Some(Uuid::new_v4()), KEY, 60),
    ] {
        let envelope = sign(&pool, &mut passkey, actor, signed_for).await;
        let refused = store
            .change_setting(
                actor,
                change(json!(60), None),
                step_up(&envelope),
                audit(),
                needs_signature,
            )
            .await;
        assert_eq!(code(refused), "passkey_step_up_failed", "{signed_for:?}");
        assert_eq!(written(&pool, actor).await, (0, 0));
    }

    let envelope = sign(&pool, &mut passkey, actor, (None, KEY, 60)).await;
    let send = |wait: i64| {
        store.change_setting(
            actor,
            change(
                json!(60),
                Some(OffsetDateTime::now_utc() + Duration::hours(wait)),
            ),
            step_up(&envelope),
            audit(),
            needs_signature,
        )
    };
    send(48).await.unwrap();
    assert_eq!(code(send(30).await), "passkey_step_up_failed");
    assert_eq!(written(&pool, actor).await, (1, 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tightening_leaves_the_signature_unspent(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let mut passkey = SoftKey::enroll(&pool, actor.org, actor.user).await;
    let envelope = sign(&pool, &mut passkey, actor, (None, KEY, 20)).await;
    store
        .change_setting(
            actor,
            change(json!(20), None),
            step_up(&envelope),
            audit(),
            needs_signature,
        )
        .await
        .unwrap();
    assert_eq!(written(&pool, actor).await, (1, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unknown_reason_code_is_refused_and_writes_no_row(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let mut cmd = change(json!(20), None);
    cmd.reason_code = "UNKNOWN_REASON_CODE".to_owned();
    let refused = store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await;
    assert_eq!(code(refused), "reason_code_invalid");
    assert_eq!(written(&pool, actor).await, (0, 0));
}
