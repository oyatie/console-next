// SPDX-License-Identifier: LicenseRef-Proprietary
//! Planned changes: what a new value is measured against, what it takes back, and taking one back.
use super::*;
use console_settings_application::ChangeFacts;
use time::macros::datetime;

const DAY: Duration = Duration::days(1);

/// 30 days are in force; `days` are planned for `at`.
fn planned(days: i64, at: Timestamp) -> OverrideRow {
    OverrideRow {
        id: Uuid::new_v4(),
        scope_entity_id: None,
        value: SettingValue::Int(days),
        effective_from: at,
    }
}

fn with(rows: &[OverrideRow]) -> Fake {
    Fake {
        rows: rows.to_vec(),
        ..Fake::default()
    }
}

fn dated(value: i64, at: Timestamp) -> ChangeSetting {
    ChangeSetting {
        effective_from: Some(at),
        ..cmd(json!(value))
    }
}

async fn plan(
    store: &mut Fake,
    change: ChangeSetting,
) -> console_settings_application::SettingChangePlan {
    plan_setting(store, |_| Ok(()), actor(), change, true)
        .await
        .unwrap()
        .0
}

async fn save(
    store: &mut Fake,
    change: ChangeSetting,
) -> Result<Vec<console_kernel_core::AuditEvent>, ChangeError> {
    change_setting(
        store,
        |_| Ok(()),
        actor(),
        change,
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .map(|(_, events)| events)
}

#[tokio::test]
async fn a_tightening_takes_back_the_looser_values_planned_and_says_so_before() {
    let looser = planned(60, NOW + DAY);
    let between = planned(25, NOW + DAY * 2);
    let stricter = planned(10, NOW + DAY * 3);
    let mut store = with(&[looser, between, stricter]);

    let preview = plan(&mut store, cmd(json!(20))).await;
    assert_eq!(preview.direction, Direction::Tighten);
    assert_eq!(
        serde_json::to_value(&preview).unwrap()["ends"],
        json!([
            {"id": looser.id, "value": 60, "effective_from": "2026-10-28T09:00:00Z"},
            {"id": between.id, "value": 25, "effective_from": "2026-10-29T09:00:00Z"},
        ])
    );
    assert!(store.cancelled.is_empty(), "a preview changes nothing");

    let events = save(&mut store, cmd(json!(20))).await.unwrap();
    assert_eq!(store.cancelled, [looser.id, between.id]);
    let recorded: Vec<_> = events
        .iter()
        .map(|e| (e.action.as_str(), e.target_id.clone()))
        .collect();
    assert_eq!(
        recorded[..2],
        [
            ("settings.override_cancel", looser.id.to_string()),
            ("settings.override_cancel", between.id.to_string()),
        ]
    );
    let gone = events[0].before.as_ref().unwrap();
    assert_eq!(
        (&gone["key"], &gone["value"]),
        (&json!("approval.delegation.max_days"), &json!(60))
    );
    let changed = events[2].before.as_ref().unwrap();
    assert_eq!(changed["value"], 30);
}

#[tokio::test]
async fn a_value_is_a_loosening_when_it_is_looser_than_today_or_than_what_is_planned() {
    let after = NOW + DAY * 3;
    for (rows, change) in [
        // Looser than today's 30, though stricter than the 60 planned before it.
        (vec![planned(60, NOW + DAY * 2)], dated(45, after)),
        // Stricter than today's 30, though looser than the 10 planned before it.
        (vec![planned(10, NOW + DAY * 2)], dated(20, after)),
        // The planned 60 would go, and the 10 would come back into force.
        (
            vec![planned(10, NOW + DAY), planned(60, NOW + DAY * 2)],
            dated(20, after),
        ),
    ] {
        let mut store = with(&rows);
        let preview = plan(&mut store, change.clone()).await;
        assert_eq!(preview.direction, Direction::Loosen);
        assert!(preview.requires.step_up && preview.ends.is_empty());
        save(&mut store, change).await.unwrap();
        assert!(store.cancelled.is_empty());
    }
}

#[tokio::test]
async fn setting_the_value_in_force_again_takes_back_what_was_planned_to_loosen_it() {
    let looser = planned(60, NOW + DAY);
    let mut store = with(&[looser]);
    let preview = plan(&mut store, cmd(json!(30))).await;
    assert_eq!(preview.direction, Direction::Tighten);
    assert!(!preview.requires.step_up);
    save(&mut store, cmd(json!(30))).await.unwrap();
    assert_eq!(store.cancelled, [looser.id]);
}

#[tokio::test]
async fn a_planned_change_is_cancelled_without_a_signature_until_it_starts() {
    let looser = planned(60, NOW + DAY);
    let started = planned(40, NOW - DAY);
    let mut store = with(&[looser, started]);
    let audit = || (TraceContext::generate(), AuditRequestContext::default());
    let key = "approval.delegation.max_days";

    let refused_for = cancel_planned(
        &mut store,
        |_| Err(KernelError::forbidden("denied")),
        actor(),
        (key, looser.id),
        audit(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused(refused_for).kind,
        console_kernel_core::ErrorKind::Forbidden
    );
    assert!(store.cancelled.is_empty());

    let events = cancel_planned(
        &mut store,
        |facts| {
            assert!(facts.direction == Direction::Neutral && !facts.step_up);
            Ok(())
        },
        actor(),
        (key, looser.id),
        audit(),
    )
    .await
    .unwrap();
    assert_eq!(store.cancelled, [looser.id]);
    assert_eq!(events[0].action.as_str(), "settings.override_cancel");

    for id in [started.id, Uuid::new_v4()] {
        // Too late is told as that, also to whoever holds a right for one place only.
        let denied = |_: &ChangeFacts| Err(KernelError::forbidden("denied"));
        let gone = cancel_planned(&mut store, denied, actor(), (key, id), audit())
            .await
            .unwrap_err();
        assert_eq!(refused(gone).code, Some("setting_planned_gone"));
    }
}

#[tokio::test]
async fn a_day_that_has_begun_means_as_early_as_that_day_allows() {
    // 18:00 in Korea: today and tomorrow have both begun when the change may start.
    let today = datetime!(2026-10-27 00:00 +9);
    let tomorrow = today + DAY;
    let mut store = Fake::default();
    assert_eq!(
        plan(&mut store, dated(20, today)).await.effective_from,
        NOW,
        "a tightening today"
    );
    assert_eq!(
        plan(&mut store, dated(40, tomorrow)).await.effective_from,
        NOW + LOOSENING_DELAY,
        "a loosening tomorrow"
    );
    assert_eq!(store.counts, 2, "one press counts the people once");

    for (change, code, first) in [
        (dated(40, today), "setting_backdated", NOW + LOOSENING_DELAY),
        (dated(20, today - DAY), "setting_backdated", NOW),
    ] {
        let error = plan_setting(&mut store, |_| Ok(()), actor(), change, true)
            .await
            .unwrap_err();
        let ChangeError::TooSoon { error, earliest } = error else {
            panic!("{error:?}")
        };
        assert_eq!((error.code, earliest), (Some(code), first));
    }
    assert_eq!(store.counts, 2, "a refused day counts nobody");
}

#[tokio::test]
async fn a_change_to_the_workers_disadvantage_is_kept_only_with_their_consent() {
    let change = |worker_consent| ChangeSetting {
        key: "attendance.overtime_recognition".into(),
        scope_entity_id: Some(Uuid::from_u128(1)),
        worker_consent,
        ..cmd(json!("recorded"))
    };
    let store = |disfavored, setup| Fake {
        layer: Some(ScopeCeiling::Workplace),
        disfavored,
        setup,
        onboarding: setup,
        ..Fake::default()
    };
    let preview = plan(&mut store(3, false), change(false)).await;
    assert!(preview.requires.worker_consent, "a preview asks for it");

    let mut unconfirmed = store(3, false);
    let error = save(&mut unconfirmed, change(false)).await.unwrap_err();
    assert_eq!(refused(error).code, Some("setting_worker_consent_required"));
    assert_eq!((unconfirmed.inserted, unconfirmed.step_up_reads), (0, 0));

    for (mut store, consent) in [
        (store(3, false), true),
        (store(0, false), false),
        (store(3, true), false),
    ] {
        save(&mut store, change(consent)).await.unwrap();
        assert_eq!((store.inserted, store.counts), (1, 1));
    }
}
