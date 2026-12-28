//! The records and access that will exist when operations start.
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Breakdown {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub legal_entity_id: String,
    pub people: i64,
    pub units: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoleActivation {
    pub role_id: String,
    pub role: String,
    pub holders: Vec<Account>,
    pub scope_kind: String,
    pub scope_id: String,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TermsVersion {
    pub version: String,
    pub sha256: String,
}

/// Accounts by what they lack; somebody without a passkey can stand in a second list too.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct AccountFacts {
    /// No passkey yet: nobody can sign in with the account.
    pub before_sign_in: Vec<Account>,
    /// Held a role and holds none now: it ran out, was taken away or was deleted.
    pub grants_ended: Vec<Account>,
    /// Never held a role, and nobody on the employee list the account could show own pages of.
    pub no_grant: Vec<Account>,
    /// Employees who never held a role: their own pages are what the account is for.
    pub employees_without_role: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct PreviewDetails {
    pub terms_version: Option<TermsVersion>,
    pub breakdown: Vec<Breakdown>,
    pub roles_becoming_active: Vec<RoleActivation>,
    pub access_admin_holders: Vec<Account>,
    /// Who can accept the service terms: the owner accounts, never a delegated grant.
    pub owner_accounts: Vec<Account>,
    pub hr_accounts_with_no_grant: Vec<Account>,
    pub account_facts: AccountFacts,
}
