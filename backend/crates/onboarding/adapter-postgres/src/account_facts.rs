// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the accounts of a tenant lack, by the same rule as the access pages; the ops accounts are left out.
use console_onboarding_domain::{Account, AccountFacts};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::PgOnboardingError;

/// A grant is held until it is revoked, its period is over or its role is deleted; one that
/// starts later or waits for its confirmation is held too.
const ACCOUNTS: &str = "\
    SELECT u.id, u.display_name, u.employee_id IS NOT NULL AS employee, \
           EXISTS (SELECT 1 FROM auth_webauthn_credentials w WHERE w.user_id = u.id) AS enrolled, \
           EXISTS (SELECT 1 FROM access_grants g WHERE g.account_id = u.id) AS ever, \
           EXISTS (SELECT 1 FROM access_grants g JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id \
               WHERE g.account_id = u.id AND (g.status = 'PENDING' OR (g.status <> 'REVOKED' AND r.status = 'ACTIVE' \
                   AND (g.valid_to IS NULL OR g.valid_to > now())))) AS held \
    FROM person_accounts_current u WHERE u.is_active AND NOT u.is_tenant_ops \
    ORDER BY u.display_name, u.id";

pub(crate) async fn load(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<AccountFacts, PgOnboardingError> {
    let mut facts = AccountFacts::default();
    for r in sqlx::query(ACCOUNTS).fetch_all(tx.as_mut()).await? {
        let account = Account {
            id: r.try_get::<Uuid, _>("id")?.to_string(),
            name: r.try_get("display_name")?,
        };
        if !r.try_get::<bool, _>("enrolled")? {
            facts.before_sign_in.push(account.clone());
        }
        if r.try_get("held")? {
            continue;
        }
        if r.try_get("ever")? {
            facts.grants_ended.push(account);
        } else if r.try_get("employee")? {
            facts.employees_without_role += 1;
        } else {
            facts.no_grant.push(account);
        }
    }
    Ok(facts)
}
