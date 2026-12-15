// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use console_payroll_domain::employer_insurance::{
    AccidentAssessment as W, EmployerClass as C, EmploymentAssessment as E,
};
use time::macros::date;

#[test]
fn every_2026_industry_and_commuting_component_match_notice_2025_91() -> Result<(), KernelError> {
    let day = date!(2026 - 11 - 30);
    let classifications = [
        ("100", 185),
        ("103", 57),
        ("200", 16),
        ("202", 11),
        ("204", 20),
        ("206", 9),
        ("209", 13),
        ("210", 7),
        ("218", 13),
        ("219", 10),
        ("224", 6),
        ("226", 24),
        ("229", 12),
        ("300", 7),
        ("400", 35),
        ("500", 8),
        ("501", 18),
        ("510", 9),
        ("600", 58),
        ("700", 27),
        ("800", 20),
        ("901", 8),
        ("905", 8),
        ("907", 6),
        ("910", 8),
        ("911", 7),
        ("913", 9),
        ("000", 5),
        ("OVERSEAS_DISPATCH", 14),
    ];
    for (industry, per_thousand) in classifications {
        for commuting in [false, true] {
            let p = W::Published {
                assessment_base_won: 1_000_000,
                industry_code: industry.into(),
                commuting_covered: commuting,
            }
            .premium(day)?;
            let expected = per_thousand * 1_000 + if commuting { 600 } else { 0 };
            assert_eq!(p.rate_ppm, Some(expected));
            assert_eq!(p.amount_won, Some(i64::from(expected)));
        }
    }
    let adjusted = W::Individual {
        assessment_base_won: 3_000_000,
        industry_code: "907".into(),
        commuting_covered: true,
        assigned_industry_rate_ppm: 4800,
    }
    .premium(day)?;
    assert_eq!(
        (adjusted.rate_ppm, adjusted.amount_won),
        (Some(5400), Some(16200))
    );
    let unknown = W::Published {
        assessment_base_won: 1_000_000,
        industry_code: "999".into(),
        commuting_covered: false,
    };
    assert!(unknown.premium(day).is_err());
    let exempt = W::Exempt.premium(day)?;
    assert_eq!(exempt.amount_won, Some(0));
    assert!(!exempt.provisional);
    assert!(W::Exempt.premium(date!(2028 - 01 - 01)).is_err());
    Ok(())
}

#[test]
fn employer_insurance_marks_2027_rated_premiums_provisional_and_rejects_2028()
-> Result<(), KernelError> {
    let day = date!(2027 - 01 - 01);
    let employment = E::Published {
        assessment_base_won: 3_000_000,
        employer_class: C::Below150,
    };
    let january = employment.premium(day)?;
    assert_eq!(january.amount_won, Some(7_500));
    assert!(january.provisional);
    assert!(!employment.premium(date!(2026 - 12 - 01))?.provisional);
    assert_eq!(
        employment
            .premium(date!(2028 - 01 - 01))
            .err()
            .and_then(|e| e.code),
        Some("employer_insurance_year_unsupported")
    );

    let accident = W::Published {
        assessment_base_won: 1_000_000,
        industry_code: "907".into(),
        commuting_covered: true,
    }
    .premium(day)?;
    assert_eq!(
        (accident.rate_ppm, accident.amount_won),
        (Some(6_600), Some(6_600))
    );
    assert!(accident.provisional);

    // An agency's own figure and an exemption are not computed from a carried-forward rate.
    let agency = E::AgencyAmount {
        assessed_amount_won: 12_340,
    }
    .premium(day)?;
    assert!(!agency.provisional);
    assert!(!W::Exempt.premium(day)?.provisional);
    Ok(())
}

#[test]
fn employer_classes_and_fractional_assessments_keep_their_evidence() -> Result<(), KernelError> {
    let day = date!(2026 - 01 - 01);
    for (class, amount) in [
        (C::Below150, 7500),
        (C::PrioritySupport150Plus, 13500),
        (C::NonPriority150To999, 19500),
        (C::NonPriority1000PlusOrPublic, 25500),
    ] {
        let p = E::Published {
            assessment_base_won: 3_000_000,
            employer_class: class,
        }
        .premium(day)?;
        assert_eq!(p.amount_won, Some(amount));
    }
    let fractional = E::Published {
        assessment_base_won: 3_000_001,
        employer_class: C::Below150,
    }
    .premium(day)?;
    assert!(fractional.requires_agency_amount);
    assert_eq!(fractional.amount_won, None);
    assert_eq!(
        E::AgencyAmount {
            assessed_amount_won: 7509
        }
        .premium(day)?
        .amount_won,
        Some(7509)
    );
    assert!(
        E::AgencyAmount {
            assessed_amount_won: -1
        }
        .premium(day)
        .is_err()
    );
    assert!(
        E::Published {
            assessment_base_won: -1,
            employer_class: C::Below150
        }
        .premium(day)
        .is_err()
    );
    Ok(())
}

/// The carried-forward 2027 tariffs have no register row, so the statutory coverage watches
/// cannot see them; this holds them to the same deadline as the employee employment insurance watch.
#[test]
fn the_carried_forward_2027_employer_tariffs_are_reverified_by_the_watch_deadline() {
    let today = time::OffsetDateTime::now_utc().date();
    assert!(
        today < date!(2027 - 01 - 29),
        "EXPIRED: re-read the 2027 employment and accident insurance tariff notices, then settle \
         the carried-forward rates in employer_insurance.rs or extend this watch"
    );
}
