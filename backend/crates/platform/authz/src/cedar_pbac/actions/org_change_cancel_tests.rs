// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[test]
fn a_drafter_knows_their_document_but_still_needs_live_authority_to_cancel_a_draft() {
    let facts = Facts {
        holds_permission: false,
        actor_is_drafter: true,
        in_approval: false,
        administers: false,
    };
    let refusal = enforce("u", "o", "o", facts).unwrap_err();
    assert_eq!(refusal.kind, console_kernel_core::ErrorKind::Forbidden);
    assert_eq!(refusal.code, Some("org_change.refuse.missing_grant"));
    assert_eq!(
        enforce("u", "o", "foreign", facts).unwrap_err().kind,
        console_kernel_core::ErrorKind::NotFound
    );
    assert!(
        enforce(
            "u",
            "o",
            "o",
            Facts {
                in_approval: true,
                ..facts
            }
        )
        .is_ok()
    );
}

#[test]
fn withdrawal_is_owned_by_the_drafter_and_administrators_and_other_cancels_need_live_authority() {
    for holds_permission in [false, true] {
        for actor_is_drafter in [false, true] {
            for in_approval in [false, true] {
                for administers in [false, true] {
                    let facts = Facts {
                        holds_permission,
                        actor_is_drafter,
                        in_approval,
                        administers,
                    };
                    assert_eq!(
                        enforce("u", "o", "o", facts).is_ok(),
                        if in_approval {
                            actor_is_drafter || administers
                        } else {
                            holds_permission
                        }
                    );
                    assert!(enforce("u", "o", "foreign", facts).is_err());
                    if in_approval && !actor_is_drafter && !administers && holds_permission {
                        assert_eq!(
                            enforce("u", "o", "o", facts).err().and_then(|e| e.code),
                            Some("org_change.refuse.withdraw_not_allowed")
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn missing_facts_fail_closed() {
    let bundle = ActionBundle::compile(ACTION, SCHEMA, POLICIES).unwrap();
    assert!(bundle.decide("u", "o", &[], "o", &[]).is_err());
    assert!(
        bundle
            .decide(
                "u",
                "o",
                &[],
                "o",
                &[
                    ("holds_permission", Fact::Bool(true)),
                    ("actor_is_drafter", Fact::Str("true".into())),
                    ("in_approval", Fact::Bool(true)),
                ]
            )
            .is_err()
    );
}
