// SPDX-License-Identifier: LicenseRef-Proprietary
//! The compile's validation memo: a role line validated once is not validated
//! again, and a level the domain does not offer is still refused. And whom a line lets its holder name.

use super::catalog::{Domain, Level};
use super::cedar::{AccessEngineError, AccessSlice, PAST_PEOPLE_NAMES, PEOPLE_NAMES};
use super::model::RoleLine;
use super::tests::{Tree, all_grant, allows, line, subject, tree};
use crate::Feature;

/// Every grantable domain at every level it offers: the widest tenant-made role.
fn full_role() -> Vec<RoleLine> {
    Domain::ALL
        .into_iter()
        .filter(|d| !d.offered().is_empty())
        .map(|d| line(d, d.offered()))
        .collect()
}

#[test]
fn a_role_line_already_validated_is_not_validated_again_for_the_next_account() {
    use super::cedar::VALIDATED_POLICIES;
    let t = tree();
    let holder = |t: &Tree| {
        let role = full_role();
        subject(
            t,
            false,
            vec![
                all_grant(t.tenant(), role.clone()),
                all_grant(t.dept_a1(), role),
            ],
        )
    };
    AccessSlice::compile(&holder(&t)).expect("first account compiles");
    // Another account, its own grant and role ids, the same lines on the same kinds of node.
    let next = holder(&t);
    let before = VALIDATED_POLICIES.get();
    let slice = AccessSlice::compile(&next).expect("next account compiles");
    assert_eq!(
        VALIDATED_POLICIES.get() - before,
        0,
        "a compile re-validated policies and role lines that had already passed"
    );
    assert!(allows(
        &slice,
        Feature::EmployeeDirectoryManage.as_str(),
        &t.tenant()
    ));
    // Facts still come from this subject: without the grants nothing is allowed.
    let revoked = AccessSlice::compile(&subject(&t, false, vec![])).expect("compiles");
    assert!(!allows(
        &revoked,
        Feature::EmployeeDirectoryManage.as_str(),
        &t.tenant()
    ));
    // And a department grant alone stays in its department.
    let narrow = AccessSlice::compile(&subject(
        &t,
        false,
        vec![all_grant(t.dept_a1(), full_role())],
    ))
    .expect("compiles");
    assert!(allows(
        &narrow,
        Feature::EmployeeDirectoryManage.as_str(),
        &t.dept_a1()
    ));
    assert!(!allows(
        &narrow,
        Feature::EmployeeDirectoryManage.as_str(),
        &t.wp_a1()
    ));
}

#[test]
fn a_level_the_domain_does_not_offer_is_refused_even_after_its_domain_validated() {
    let t = tree();
    let sensitive = |levels: Vec<Level>| {
        all_grant(
            t.tenant(),
            vec![RoleLine {
                domain: Domain::Sensitive,
                levels,
            }],
        )
    };
    AccessSlice::compile(&subject(&t, false, vec![sensitive(vec![Level::View])]))
        .expect("an offered level compiles");
    // Two grants of one role version link one template: the first grant's text is
    // the one that runs and passes, never the second's.
    let first = sensitive(vec![Level::View]);
    let mut second = sensitive(vec![Level::Approve]);
    second.role_id = first.role_id;
    AccessSlice::compile(&subject(&t, false, vec![first, second]))
        .expect("both grants link the first grant's template");
    for _ in 0..2 {
        assert!(matches!(
            AccessSlice::compile(&subject(&t, false, vec![sensitive(vec![Level::Approve])])),
            Err(AccessEngineError::Compile(_))
        ));
    }
}

#[test]
fn a_line_about_people_names_them_at_its_own_scope_only() {
    let t = tree();
    for (domain, level, after_exit) in [
        (Domain::Exit, Level::Edit, true),
        (Domain::Bank, Level::Export, true),
        (Domain::Appointment, Level::Edit, false),
    ] {
        let named = all_grant(t.wp_a1(), vec![line(domain, &[level])]);
        let wide = all_grant(t.tenant(), vec![line(Domain::Attendance, &[Level::View])]);
        let slice = AccessSlice::compile(&subject(&t, false, vec![named, wide])).expect("compiles");
        for at in [t.wp_a1(), t.dept_a1()] {
            assert!(allows(&slice, PEOPLE_NAMES, &at), "{domain:?}");
            assert_eq!(allows(&slice, PAST_PEOPLE_NAMES, &at), after_exit);
        }
        assert!(!allows(&slice, PEOPLE_NAMES, &t.le(t.le_a)), "{domain:?}");
        assert!(!allows(
            &slice,
            Feature::EmployeeDirectoryRead.as_str(),
            &t.wp_a1()
        ));
    }
    let reads = all_grant(t.tenant(), vec![line(Domain::Appointment, &[Level::View])]);
    let slice = AccessSlice::compile(&subject(&t, false, vec![reads])).expect("compiles");
    assert!(!allows(&slice, PEOPLE_NAMES, &t.tenant()));
}
