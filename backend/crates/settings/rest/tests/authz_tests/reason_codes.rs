// SPDX-License-Identifier: LicenseRef-Proprietary
//! Reason-code writes: a closed domain and a scoped grant.
use super::*;

#[test]
fn closed_reason_domain_returns_reason_domain_closed() {
    let admin = Principal::new(
        UserId::new(),
        OrgId::one(),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    )
    .with_scope_grants(vec![ScopeGrant {
        feature: Feature::ReasonCodeManage,
        kind: NodeKind::Tenant,
        id: *OrgId::one().as_uuid(),
    }]);
    let closed = console_settings_domain::code_lists::ReasonDomain::Exception;
    assert!(!closed.tenant_extensible());
    let err = authorize_manage(&admin, Some(closed)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Forbidden);
    assert_eq!(err.code, Some("reason_domain_closed"));
}

#[test]
fn scoped_grant_for_reason_codes_writing_without_tenant_wide_returns_scope_tenant_wide_only() {
    let entity_id = Uuid::new_v4();
    let user = Principal::new(
        UserId::new(),
        OrgId::one(),
        BTreeSet::from([Role::Member]),
        BranchScope::All,
    )
    .with_scope_grants(vec![ScopeGrant {
        feature: Feature::ReasonCodeManage,
        kind: NodeKind::LegalEntity,
        id: entity_id,
    }]);

    let open = console_settings_domain::code_lists::ReasonDomain::OrgChangeReason;
    for domain in [Some(open), None] {
        let err = authorize_manage(&user, domain).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
        assert_eq!(err.code, Some("scope_tenant_wide_only"));
    }
}
