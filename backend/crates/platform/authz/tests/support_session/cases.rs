// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[test]
fn support_bundle_validates_strictly() {
    crate::cedar_stack::with_cedar_stack(|| {
        assert!(super::super::compile().is_ok());
    });
}

#[test]
fn request_messages_are_separate_from_support_sessions() {
    let tenant = Facts {
        vendor: false,
        actor_holds_permission: false,
        step_up: false,
        ..eligible()
    };
    let cases = |kind, target| decide(Action::Cases, kind, "user", "tenant", target, tenant);
    assert!(cases(PrincipalKind::Tenant, "tenant"));
    assert!(!cases(PrincipalKind::Tenant, "another"));
    assert!(!cases(PrincipalKind::Support, "tenant"));
    assert!(vendor(Action::Cases, eligible()));
    assert!(!vendor(
        Action::Cases,
        Facts {
            actor_holds_permission: false,
            ..eligible()
        }
    ));
}
