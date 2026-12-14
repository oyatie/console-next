// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn row(id: u128, role: &str, acting_for: Option<u128>, user: Option<u128>) -> ActiveHeadRow {
    ActiveHeadRow {
        id: Uuid::from_u128(id),
        head_role: role.to_owned(),
        acting_for_appointment_id: acting_for.map(Uuid::from_u128),
        active_user_id: user.map(Uuid::from_u128),
    }
}

#[test]
fn acting_substitution_dedupe_and_co_head_rules_work() {
    let rows = vec![
        row(1, "PRIMARY", None, Some(10)),
        row(2, "CO_HEAD", None, Some(20)),
        row(3, "ACTING", Some(1), Some(30)),
        row(4, "ACTING", None, Some(40)),
        row(5, "ACTING", None, Some(20)),
    ];
    let allowed = select_head_users(&rows, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap();
    assert_eq!(
        allowed,
        vec![
            Uuid::from_u128(30),
            Uuid::from_u128(20),
            Uuid::from_u128(40)
        ]
    );
    let any_steps = expand_head_steps(allowed.clone(), CoHeadRule::Any);
    assert_eq!(any_steps.len(), 1);
    assert_eq!(any_steps[0].assigned_user_id, Some(Uuid::from_u128(30)));
    assert_eq!(any_steps[0].eligible_user_ids.as_ref(), Some(&allowed));
    let all_steps = expand_head_steps(allowed, CoHeadRule::All);
    assert_eq!(all_steps.len(), 3);
    let no_acting = select_head_users(&rows, false, CoHeadRule::All, "ORG_UNIT_HEAD").unwrap();
    assert_eq!(no_acting, vec![Uuid::from_u128(10), Uuid::from_u128(20)]);
}

#[test]
fn vacant_and_unlinked_heads_fail_closed() {
    assert!(select_head_users(&[], true, CoHeadRule::Any, "ORG_UNIT_HEAD").is_err());
    let acting_only = vec![row(1, "ACTING", None, Some(10))];
    assert!(select_head_users(&acting_only, false, CoHeadRule::Any, "ORG_UNIT_HEAD").is_err());
    assert_eq!(
        select_head_users(&acting_only, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap(),
        vec![Uuid::from_u128(10)]
    );
    let unlinked = vec![
        row(1, "PRIMARY", None, Some(10)),
        row(2, "CO_HEAD", None, None),
    ];
    assert!(select_head_users(&unlinked, true, CoHeadRule::All, "ORG_UNIT_HEAD").is_err());
    assert_eq!(
        select_head_users(&unlinked, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap(),
        vec![Uuid::from_u128(10)]
    );
}
