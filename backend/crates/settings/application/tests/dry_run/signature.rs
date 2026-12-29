// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which change asks for a signature, and which one spends it.
use super::*;

#[tokio::test]
async fn loosen_reports_step_up_delayed_with_earliest() {
    let mut change = cmd(json!(40));
    change.effective_from = Some(NOW + LOOSENING_DELAY);
    let (plan, _) = plan_setting(
        &mut Fake::default(),
        |facts| {
            assert!(facts.step_up);
            Ok(())
        },
        actor(),
        change.clone(),
        true,
    )
    .await
    .unwrap();
    assert_eq!(plan.path, "step_up_delayed");
    assert_eq!(plan.earliest_effective_from, NOW + LOOSENING_DELAY);
    assert!(plan.requires.reason && plan.requires.step_up && !plan.requires.second_person);
    let error = change_setting(
        &mut Fake::default(),
        |facts| {
            if facts.direction == Direction::Neutral {
                return Ok(());
            }
            assert!(!facts.step_up);
            Err(KernelError::forbidden("step-up").with_code("step_up_required"))
        },
        actor(),
        change,
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error).code, Some("step_up_required"));
}

#[tokio::test]
async fn onboarding_and_neutral_report_only_current_enforcement() {
    for (onboarding, value, path, step_up) in
        [(true, 40, "step_up", true), (false, 30, "direct", false)]
    {
        let (plan, _) = plan_setting(
            &mut Fake {
                onboarding,
                ..Fake::default()
            },
            |_| Ok(()),
            actor(),
            cmd(json!(value)),
            true,
        )
        .await
        .unwrap();
        assert_eq!(plan.path, path);
        assert_eq!(plan.requires.step_up, step_up);
        assert_eq!(plan.earliest_effective_from, NOW);
    }
}

#[tokio::test]
async fn only_a_loosening_that_is_written_spends_the_signature() {
    let signature = Uuid::new_v4();
    for (value, signed, dry_run, stored) in [
        (40, Some(signature), false, Some(signature)),
        (40, None, false, None),
        (40, Some(signature), true, None),
        (20, Some(signature), false, None),
    ] {
        let mut store = Fake {
            signed,
            ..Fake::default()
        };
        let (_, row) = plan_setting(
            &mut store,
            |facts| {
                if facts.direction != Direction::Neutral {
                    assert_eq!(facts.step_up, dry_run || stored.is_some());
                }
                Ok(())
            },
            actor(),
            cmd(json!(value)),
            dry_run,
        )
        .await
        .unwrap();
        assert_eq!(row.step_up_assertion_id, stored);
        assert_eq!(store.step_up_reads, usize::from(value == 40 && !dry_run));
    }
}
