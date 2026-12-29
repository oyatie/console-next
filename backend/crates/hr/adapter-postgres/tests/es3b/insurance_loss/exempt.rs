// SPDX-License-Identifier: LicenseRef-Proprietary
//! Daily workers and freelancers: insurance applies to them by exception, so what was reported decides.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_daily_worker_who_was_reported_as_insured_leaves_a_case_that_waits_for_the_loss(
    pool: PgPool,
) {
    let (f, entity, workplace) = operating(pool).await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    f.files((hired, "ACQUIRE", "EI")).await;
    f.works_as("DAILY").await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.losses(left).await, losses_are(true, "OPEN"));

    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Err("lifecycle.refuse.close_blocked"));
    // One report to employment insurance serves both, in the list and in the case.
    f.files((left, "LOSE", "EI")).await;
    let covered = f.filings(left).await;
    let covered = covered.iter().find(|t| t.insurer == "IACI").unwrap();
    assert_eq!(
        (covered.kind.as_str(), covered.state.as_str()),
        ("LOSE", "COVERED")
    );
    assert_eq!(f.steps(left, "IACI").await, ["DONE_OBSERVED"]);
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    // Withdrawn, it is missing for both again.
    f.undoes((left, "LOSE", "EI"), 1).await;
    assert_eq!(f.state(case).await, "OPEN");
    for insurer in ["EI", "IACI"] {
        assert_eq!(f.steps(left, insurer).await, ["CORRECTION_NEEDED", "OPEN"]);
    }
}

/// The acquisition may be reported after the person has left, and even after the case is closed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_loss_that_is_due_later_comes_back_into_the_exit_case(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("DAILY").await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.losses(left).await, losses_are(false, "NOT_APPLICABLE"));
    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    f.files((hired, "ACQUIRE", "EI")).await;
    assert_eq!(f.state(case).await, "OPEN");
    let reopened = f.exit_case(left).await;
    let back = |i: &&CaseItem| i.item_key.starts_with("AH");
    let back: Vec<_> = reopened.items.iter().filter(back).collect();
    assert_eq!(back.len(), 2);
    for step in back {
        assert!(step.due_date.is_some() && step.filing_obligation_id.is_some());
    }
    assert_eq!(f.closes(case).await, Err("lifecycle.refuse.close_blocked"));

    f.undoes((hired, "ACQUIRE", "EI"), 1).await;
    for insurer in ["EI", "IACI"] {
        let steps = f.steps(left, insurer).await;
        assert_eq!(steps, ["NOT_APPLICABLE", "NOT_APPLICABLE"]);
    }
    let versions = async || {
        let case = f.exit_case(left).await;
        case.items
            .iter()
            .map(|i| (i.id, i.version))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        versions().await,
        versions().await,
        "reading settles it once"
    );
    f.files((hired, "ACQUIRE", "EI")).await;
    for insurer in ["EI", "IACI"] {
        let steps = f.steps(left, insurer).await;
        assert_eq!(steps, ["NOT_APPLICABLE", "NOT_APPLICABLE", "OPEN"]);
    }
    f.files((left, "LOSE", "EI")).await;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));
}

/// The list judges an earlier exit by what the person is today, so it asks for these losses. Nobody reported them as
/// insured then: the closed case stays closed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_employment_does_not_open_the_case_of_an_earlier_exit(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("DAILY").await;
    f.starts("ONBOARD", &day(-60), entity, workplace).await;
    let left = f.leaves(&day(-40)).await;
    assert_eq!(f.losses(left).await, losses_are(false, "NOT_APPLICABLE"));
    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    f.settle().await;
    f.works_as("REGULAR").await;
    f.starts("REHIRE", &day(-30), entity, workplace).await;
    assert_eq!(f.exit_case(left).await.state, "CLOSED");
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE"]);
}

/// Whoever works as a freelancer or is dispatched in is not insured through this company. What was reported while they
/// were employed stays in sight all the same, and its loss is due when they leave.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_freelancer_who_was_reported_as_insured_has_the_losses_of_that_report(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("FREELANCE").await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    assert!(f.listed(hired).await.is_empty());

    f.works_as("REGULAR").await;
    f.files((hired, "ACQUIRE", "EI")).await;
    f.files((hired, "ACQUIRE", "NHIS")).await;
    f.works_as("FREELANCE").await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.listed(hired).await, ["ACQUIRE EI", "ACQUIRE NHIS"]);
    // The report to employment insurance covers accident insurance; the pension was never reported.
    assert_eq!(f.listed(left).await, ["LOSE EI", "LOSE IACI", "LOSE NHIS"]);
    assert_eq!(f.losses(left).await, losses_are(true, "OPEN"));
    assert_eq!(f.steps(left, "NPS").await, ["NOT_APPLICABLE"]);

    // A report withdrawn by mistake can be made again.
    f.undoes((hired, "ACQUIRE", "EI"), 1).await;
    assert_eq!(f.listed(left).await, ["LOSE NHIS"]);
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE"]);
    f.files((hired, "ACQUIRE", "EI")).await;
    assert_eq!(f.listed(left).await, ["LOSE EI", "LOSE IACI", "LOSE NHIS"]);
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE", "OPEN"]);
}
