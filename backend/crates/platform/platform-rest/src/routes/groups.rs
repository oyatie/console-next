// SPDX-License-Identifier: LicenseRef-Proprietary
//! Paths of the company groups and their invitations.
pub const PLATFORM_GROUPS_PATH: &str = "/api/platform/groups";
pub const PLATFORM_GROUP_PATH_TEMPLATE: &str = "/api/platform/groups/{id}";
pub const PLATFORM_GROUP_ACCOUNTS_PATH_TEMPLATE: &str = "/api/platform/groups/{id}/accounts";
pub const PLATFORM_GROUP_ACCOUNT_ROLE_PATH_TEMPLATE: &str =
    "/api/platform/groups/{id}/accounts/{user_id}/roles/{group_role}";
pub const PLATFORM_GROUP_ORG_PATH_TEMPLATE: &str =
    "/api/platform/groups/{id}/organizations/{org_id}";
pub const PLATFORM_GROUP_INVITATIONS_PATH_TEMPLATE: &str = "/api/platform/groups/{id}/invitations";
pub const PLATFORM_GROUP_INVITATION_PATH_TEMPLATE: &str =
    "/api/platform/groups/{id}/invitations/{invitation_id}";
pub const TENANT_GROUP_INVITATIONS_PATH: &str = "/api/v1/tenant/group-invitations";
pub const TENANT_GROUP_INVITATION_ACCEPT_PATH: &str =
    "/api/v1/tenant/group-invitations/{invitation_id}/accept";
pub const TENANT_GROUP_INVITATION_DECLINE_PATH: &str =
    "/api/v1/tenant/group-invitations/{invitation_id}/decline";
