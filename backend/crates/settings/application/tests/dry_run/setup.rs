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
