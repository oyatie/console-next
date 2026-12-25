// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use super::{
    tests::{ordinary, rule},
    *,
};
use time::macros::date;

#[test]
fn completion_does_not_wait_for_an_income_threshold_nobody_has_published() {
    let on = date!(2027 - 01 - 04);
    let a = FilingAnchors {
        acquire_date: Some(on),
        effective_date: Some(on),
        ..FilingAnchors::default()
    };
    let with_threshold = |threshold_won| {
        let mut r = rule("EI", "ACQUIRE");
        r.exclusions
            .retain(|e| !matches!(e, Exclusion::ShortHours { .. }));
        r.exclusions.push(Exclusion::Income {
            threshold_won,
            continuous_months_exception: 3,
        });
        r
    };
    let hire = FilingFacts {
        continuous_months: None,
        ..ordinary()
    };
    let call =
        |r: &FilingRule, f: &FilingFacts| resolution::validate_completion(r, &a, f, on, on, None);
    let refused = Some("filing_applicability_unverified");

    let pending = with_threshold(None);
    assert!(matches!(
        super::coverage::applies(&pending, &a, &hire).unwrap(),
        Applicability::Unknown { missing } if missing.contains(&"income_threshold_pending")
    ));
    assert!(call(&pending, &hire).is_ok());

    // What the operator can answer is still asked, and a published threshold decides again.
    let nationality_open = FilingFacts {
        foreign: None,
        ..hire.clone()
    };
    assert_eq!(call(&pending, &nationality_open).unwrap_err().code, refused);
    let daily = FilingFacts {
        daily: Some(true),
        ..hire.clone()
    };
    assert_eq!(call(&pending, &daily).unwrap_err().code, refused);
    let director = FilingFacts {
        director_without_worker_status: Some(true),
        ..hire.clone()
    };
    assert_eq!(call(&pending, &director).unwrap_err().code, refused);
    let earning = |won| FilingFacts {
        monthly_income_won: Some(won),
        ..hire.clone()
    };
    let published = with_threshold(Some(800_000));
    assert!(call(&published, &earning(800_000)).is_ok());
    assert_eq!(call(&published, &hire).unwrap_err().code, refused);
    assert!(matches!(
        super::coverage::applies(&published, &a, &hire).unwrap(),
        Applicability::Unknown { missing } if missing.contains(&"monthly_income_won")
            && !missing.contains(&"income_threshold_pending")
    ));
    assert_eq!(
        call(&published, &earning(799_999)).unwrap_err().code,
        refused
    );
}

#[test]
fn income_rules_use_the_registered_amount_only_after_exceptions_are_known() {
    let exclusions = [Exclusion::Income {
        threshold_won: Some(100),
        continuous_months_exception: 3,
    }];
    for (income, excluded) in [(99, true), (100, false), (101, false)] {
        let f = FilingFacts {
            monthly_income_won: Some(income),
            multiple_jobs_covered: Some(false),
            ..ordinary()
        };
        assert_eq!(
            matches!(
                applicability(&exclusions, &f, date!(2027 - 01 - 01)).unwrap(),
                Applicability::NotApplicable { .. }
            ),
            excluded
        );
    }
    let f = FilingFacts {
        monthly_income_won: Some(1),
        multiple_jobs_covered: Some(true),
        ..ordinary()
    };
    assert_eq!(
        applicability(&exclusions, &f, date!(2027 - 01 - 01)).unwrap(),
        Applicability::Applies
    );
}
