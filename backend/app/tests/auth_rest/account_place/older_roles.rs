// SPDX-License-Identifier: LicenseRef-Proprietary
//! regression: a login without a role title may still hold a custom role of the older kind. No comparison of access
//! grants sees it, so whoever managed logins in one company could take over a login that reads payroll there.
use super::*;
use console_kernel_core::BranchScope;
use console_platform_authz::{Feature, resolve_effective_feature_grants_in_org};

impl Fixture {
    /// The person's login shows payroll in `place` through a role of the older kind and a membership.
    pub(super) async fn older_role(&self, login: Uuid, place: &Place) -> Uuid {
        let role = Uuid::new_v4();
        self.run("INSERT INTO policy_roles (org_id, id, role_key, display_name, status) VALUES ($1, $2, 'older_' || replace($2::text, '-', ''), 'Older role', 'ACTIVE')", &[role]).await;
        self.run("INSERT INTO policy_role_permissions (org_id, role_id, feature_key, permission_level) VALUES ($1, $2, 'payroll_run_read', 'allow')", &[role]).await;
        self.run(
            "INSERT INTO user_role_assignments (org_id, user_id, role_id) VALUES ($1, $2, $3)",
            &[login, role],
        )
        .await;
        self.run(
            "INSERT INTO user_branches (org_id, user_id, branch_id) VALUES ($1, $2, $3)",
            &[login, *place.branch.as_uuid()],
        )
        .await;
        role
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_login_with_an_older_role_waits_for_who_manages_every_account(pool: PgPool) {
    let f = fixture(pool).await;
    let (here, there) = (f.company("Here").await, f.company("There").await);
    let mut local = f.manager(Some(here.entity)).await;
    let mut company_wide = f.manager(None).await;
    let mut logins = Vec::new();
    for place in [&here, &there] {
        let login = f.login(Some(f.employee(Some(&here)).await)).await;
        let role = f.older_role(login, place).await;
        let shown = resolve_effective_feature_grants_in_org(
            &f.pool,
            OrgId::one(),
            UserId::from_uuid(login),
            &BranchScope::single(place.branch),
        )
        .await
        .unwrap();
        assert_eq!(shown[0].feature, Feature::PayrollRunRead);
        logins.push((login, role));
    }

    // Managing every login is not reading payroll: who has only the first may not take over the second.
    for (route, _) in &ROUTES[..2] {
        let before = f.held(logins[0].0).await;
        let (status, body) = f.call(&mut company_wide, route, logins[0].0).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{route} {body}");
        assert_eq!(body["error"]["code"], "credential_reset_authority_required");
        assert_eq!(f.held(logins[0].0).await, before, "{route}: untouched");
    }
    f.give(*company_wide.id.as_uuid(), "pay", &["view"], None)
        .await;

    for (route, _) in &ROUTES[..2] {
        for (login, _) in &logins {
            let before = f.held(*login).await;
            let (status, body) = f.call(&mut local, route, *login).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{route} {body}");
            assert_eq!(body["error"]["code"], "older_role_kind", "{route}");
            assert_eq!(f.held(*login).await, before, "{route}: untouched");

            let (status, body) = f.call(&mut company_wide, route, *login).await;
            assert!(status.is_success(), "{route} {status} {body}");
            // As before for the next route.
            f.run(
                "DELETE FROM auth_bootstrap_credentials WHERE org_id = $1 AND user_id = $2",
                &[*login],
            )
            .await;
        }
    }
    // A role of the older kind that is no longer in force opens nothing.
    let (login, role) = logins[0];
    f.run(
        "UPDATE policy_roles SET status = 'RETIRED' WHERE org_id = $1 AND id = $2",
        &[role],
    )
    .await;
    let (status, body) = f.call(&mut local, ROUTES[0].0, login).await;
    assert!(status.is_success(), "{status} {body}");

    // The ops account holds everything, by its flag and its title: it needs no grant.
    let id = f.login(None).await;
    f.run(
        "UPDATE users SET is_tenant_ops = true, roles = '{SUPER_ADMIN}' WHERE org_id = $1 AND id = $2",
        &[id],
    )
    .await;
    let id = UserId::from_uuid(id);
    let (token, key, credential) = passkey_session_with_key(&f.service, &f.pool, id).await;
    let mut ops = Manager {
        id,
        token,
        key,
        credential,
    };
    let (status, body) = f.call(&mut ops, ROUTES[1].0, logins[1].0).await;
    assert!(status.is_success(), "{status} {body}");
}

/// Reading people in more companies than one manages logins in closes none of the doors, and opens none.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_wider_reading_right_changes_nothing_about_logins(pool: PgPool) {
    let f = fixture(pool).await;
    let (here, there) = (f.company("Here").await, f.company("There").await);
    let mut local = f.manager(Some(here.entity)).await;
    f.give(
        *local.id.as_uuid(),
        "hr_basic",
        &["view"],
        Some(there.entity),
    )
    .await;
    let own = f.login(Some(f.employee(Some(&here)).await)).await;
    let elsewhere = f.login(Some(f.employee(Some(&there)).await)).await;

    assert_eq!(f.open(&local, own).await, StatusCode::OK);
    assert_eq!(f.open(&local, elsewhere).await, StatusCode::NOT_FOUND);
    for (route, _) in ROUTES {
        let before = f.held(elsewhere).await;
        let (status, body) = f.call(&mut local, route, elsewhere).await;
        assert!(status.is_client_error(), "{route} {status} {body}");
        assert_eq!(f.held(elsewhere).await, before, "{route}: untouched");
        let (status, body) = f.call(&mut local, route, own).await;
        assert!(status.is_success(), "{route} {status} {body}");
    }
}
