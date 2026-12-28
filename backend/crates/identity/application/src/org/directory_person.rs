//! The directory read of an account: its summary without the phone.

use serde::{Deserialize, Serialize};

use super::{AccountStatus, EmployeeLinkStatus, UserPage};
use console_identity_domain::Team;
use console_kernel_core::{BranchId, Timestamp, UserId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSummary {
    pub id: UserId,
    #[serde(default)]
    pub person_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub principal_kind: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_unset: Option<bool>,
    /// The current sign-in ID: a sign-in ID part, `@`, then the company domain
    /// (decisions #33). A label:
    /// the account is keyed by `id` only.
    pub sign_in_id: Option<String>,
    pub employee_id: Option<uuid::Uuid>,
    pub employee_name: Option<String>,
    pub employee_number: Option<String>,
    pub employee_company: Option<String>,
    pub employee_org_unit: Option<String>,
    pub employee_position: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_org_unit_id: Option<uuid::Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_hire_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_employment_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_grade: Option<String>,
    pub employee_identity_review_required: Option<bool>,
    pub employee_identity_resolution_confidence: Option<String>,
    pub employee_link_status: EmployeeLinkStatus,
    pub phone: Option<String>,
    pub team: Option<Team>,
    pub roles: Vec<String>,
    pub branch_ids: Vec<BranchId>,
    pub is_active: bool,
    /// On a login that is off: until when it still opens the leaver's own pay slips and certificates.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub former_until: Option<Timestamp>,
    /// The tenant's one ops account (break-glass; never a role). The console
    /// shows it as "Operations account" and offers no "Deactivate" on it.
    pub is_tenant_ops: bool,
    /// Whether the user has at least one enrolled passkey credential. A user can
    /// only actually sign in once this is true; until then they are pending setup.
    pub has_passkey: bool,
    /// Derived setup state (`is_active` + `has_passkey`) for the console badge.
    pub account_status: AccountStatus,
    /// When a login that is closed today was closed, by an exit or by hand.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub login_closed_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: Timestamp,
}

/// Directory list item: [`UserSummary`] fields except `phone`.
///
/// Org user get/list still use [`UserSummary`] (phone included). Mapping
/// `phone: None` onto `UserSummary` still serializes a `phone` key; this type
/// omits the field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryPerson {
    pub id: UserId,
    #[serde(default)]
    pub person_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub principal_kind: String,
    pub display_name: String,
    pub sign_in_id: Option<String>,
    pub employee_id: Option<uuid::Uuid>,
    pub employee_name: Option<String>,
    pub employee_number: Option<String>,
    pub employee_company: Option<String>,
    pub employee_org_unit: Option<String>,
    pub employee_position: Option<String>,
    pub employee_identity_review_required: Option<bool>,
    pub employee_identity_resolution_confidence: Option<String>,
    pub employee_link_status: EmployeeLinkStatus,
    pub team: Option<Team>,
    pub roles: Vec<String>,
    pub branch_ids: Vec<BranchId>,
    pub is_active: bool,
    /// On a login that is off: until when it still opens the leaver's own pay slips and certificates.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub former_until: Option<Timestamp>,
    /// The tenant's one ops account (break-glass; never a role). The console
    /// shows it as "Operations account" and offers no "Deactivate" on it.
    pub is_tenant_ops: bool,
    pub has_passkey: bool,
    pub account_status: AccountStatus,
    /// When a login that is closed today was closed, by an exit or by hand.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub login_closed_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: Timestamp,
}

impl From<UserSummary> for DirectoryPerson {
    fn from(user: UserSummary) -> Self {
        let UserSummary {
            id,
            person_id,
            principal_kind,
            display_name,
            name_unset: _,
            sign_in_id,
            employee_id,
            employee_name,
            employee_number,
            employee_company,
            employee_org_unit,
            employee_position,
            employee_org_unit_id: _,
            employee_hire_date: _,
            employee_employment_status: _,
            employee_grade: _,
            employee_identity_review_required,
            employee_identity_resolution_confidence,
            employee_link_status,
            phone: _,
            team,
            roles,
            branch_ids,
            is_active,
            former_until,
            is_tenant_ops,
            has_passkey,
            account_status,
            login_closed_at,
            created_at,
        } = user;
        Self {
            id,
            person_id,
            principal_kind,
            display_name,
            sign_in_id,
            employee_id,
            employee_name,
            employee_number,
            employee_company,
            employee_org_unit,
            employee_position,
            employee_identity_review_required,
            employee_identity_resolution_confidence,
            employee_link_status,
            team,
            roles,
            branch_ids,
            is_active,
            former_until,
            is_tenant_ops,
            has_passkey,
            account_status,
            login_closed_at,
            created_at,
        }
    }
}

/// One page of directory people plus the unpaged `total` for the caller's
/// filtered branch scope. Items never include a `phone` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryPage {
    pub items: Vec<DirectoryPerson>,
    pub limit: i64,
    pub offset: i64,
    pub total: i64,
}

impl From<UserPage> for DirectoryPage {
    fn from(page: UserPage) -> Self {
        let UserPage {
            items,
            limit,
            offset,
            total,
        } = page;
        Self {
            items: items.into_iter().map(DirectoryPerson::from).collect(),
            limit,
            offset,
            total,
        }
    }
}

/// Branch-scoped user listing query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserListQuery {
    pub include_inactive: bool,
    /// Page size; the adapter clamps to `1..=200` and defaults a missing value.
    pub limit: Option<i64>,
    /// Zero-based row offset into the scope-ordered roster (`None` starts at 0).
    pub offset: Option<i64>,
    #[serde(default)]
    pub search: Option<String>,
}

/// Maximum directory page size accepted at the public REST boundary.
///
/// Persistence retains a defensive clamp for non-REST callers, but external
/// requests above this limit are rejected rather than silently rewritten.
pub const MAX_DIRECTORY_PAGE_LIMIT: i64 = 200;

/// Validated filters for a tenant people-directory query.
///
/// The persistence adapter must apply every filter to both its count and page
/// queries, and order by `(display_name, id)` — `display_name` under the
/// `und-x-icu` (ICU root) collation, so paging is identical on every server
/// without abandoning human name order — before applying pagination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryListQuery {
    /// Lowercase, trimmed search term; `None` means no name search filter.
    pub search: Option<String>,
    /// Only the accounts linked to this employee.
    #[serde(default)]
    pub employee_id: Option<uuid::Uuid>,
    /// Only employees' accounts that never held a role.
    #[serde(default)]
    pub without_role: bool,
    /// Optional exact team affiliation.
    pub team: Option<Team>,
    /// Optional branch filter, intersected with the caller's effective scope.
    pub branch_id: Option<BranchId>,
    /// System role keys; a person matches when they hold any of them. Empty
    /// means no role filter.
    #[serde(default)]
    pub roles: Vec<String>,
    pub include_inactive: bool,
    /// Page size; REST accepts `1..=MAX_DIRECTORY_PAGE_LIMIT` and defaults a
    /// missing value. The adapter retains a defensive bound for non-REST calls.
    pub limit: Option<i64>,
    /// Zero-based row offset into the fully filtered, `(display_name, id)`
    /// ordered roster. `None` starts at the first page.
    pub offset: Option<i64>,
}
