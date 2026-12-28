// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::directory::dto::DirectoryPerson;
use console_identity_application::UserPage;
use serde::Serialize;

/// Directory-only page. Items never include a `phone` key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct DirectoryPage {
    pub(crate) items: Vec<DirectoryPerson>,
    /// Only for the accounts of one employee: the caller manages accounts where the person works, but not everywhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) works_elsewhere: Option<bool>,
    pub(crate) limit: i64,
    pub(crate) offset: i64,
    pub(crate) total: i64,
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
            works_elsewhere: None,
            limit,
            offset,
            total,
        }
    }
}
