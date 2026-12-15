// SPDX-License-Identifier: LicenseRef-Proprietary
//! In setup a loosening applies at once with no step-up.
use super::*;

#[tokio::test]
async fn in_setup_a_loosening_applies_at_once_with_no_step_up() {
    let store = || Fake {
        onboarding: true,
        setup: true,
        ..Fake::default()
    };
    let (plan, _) = plan_setting(&mut store(), |_| Ok(()), actor(), cmd(json!(40)), true)
        .await
        .unwrap();
    assert_eq!(plan.path, "direct");
    assert!(!plan.requires.step_up);
    assert_eq!(plan.earliest_effective_from, NOW);
    change_setting(
        &mut store(),
        |facts| {
            assert!(facts.setup && !facts.step_up);
            Ok(())
        },
        actor(),
        cmd(json!(40)),
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn in_setup_a_change_dated_later_takes_effect_now() {
    let store = || Fake {
        onboarding: true,
        setup: true,
        ..Fake::default()
    };
    let mut later = cmd(json!(40));
    later.effective_from = Some(NOW + time::Duration::days(3));
    let (plan, _) = plan_setting(&mut store(), |_| Ok(()), actor(), later, true)
        .await
        .unwrap();
    // A date after go-live would land unseen with no step-up or wait: setup changes apply now.
    assert_eq!(plan.effective_from, NOW);
}

#[tokio::test]
async fn in_setup_after_a_paid_payroll_a_loosening_keeps_a_date_that_waits_the_delay() {
    // A paid payroll ends the at-once loosening even before go-live, so the date stays.
    let store = || Fake {
        onboarding: false,
        setup: true,
        ..Fake::default()
    };
    let mut later = cmd(json!(40));
    later.effective_from = Some(NOW + LOOSENING_DELAY);
    let (plan, _) = plan_setting(&mut store(), |_| Ok(()), actor(), later, true)
        .await
        .unwrap();
    assert_eq!(plan.effective_from, NOW + LOOSENING_DELAY);
}
