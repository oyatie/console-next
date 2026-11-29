// SPDX-License-Identifier: LicenseRef-Proprietary
#[derive(Default)]
pub(crate) struct ServedModules {
    pub(crate) equipment: (bool, bool),
    pub(crate) mail: bool,
    pub(crate) notification_center: bool,
    pub(crate) documents: bool,
    pub(crate) analytics_projection: bool,
    pub(crate) integrity: (bool, bool),
    pub(crate) ledger: bool,
    pub(crate) evidence: (bool, bool, bool),
    pub(crate) compliance: (bool, bool),
    pub(crate) consulting: (bool, bool),
    pub(crate) benefits: (bool, bool),
    pub(crate) support: (bool, bool, bool),
    pub(crate) notices: (bool, bool),
    pub(crate) reporting: (bool, bool),
    pub(crate) inspections: (bool, bool),
    pub(crate) calendar: bool,
    pub(crate) polls: bool,
    pub(crate) sales: bool,
    pub(crate) evaluation_tasks: bool,
    pub(crate) evaluation_cycles: (bool, bool),
}
