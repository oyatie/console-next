// SPDX-License-Identifier: LicenseRef-Proprietary
/// The session transition or read being authorized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Cases,
    ActiveList,
    List,
    Request,
    OperatorApprove,
    TenantApprove,
    Start,
    End,
    Read,
    FieldRead,
    Write,
}

impl Action {
    pub(super) const ALL: [Self; 11] = [
        Self::Cases,
        Self::ActiveList,
        Self::List,
        Self::Request,
        Self::OperatorApprove,
        Self::TenantApprove,
        Self::Start,
        Self::End,
        Self::Read,
        Self::FieldRead,
        Self::Write,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Cases => "support_cases",
            Self::ActiveList => "support_active_list",
            Self::List => "support_list",
            Self::Request => "support_request",
            Self::OperatorApprove => "support_operator_approve",
            Self::TenantApprove => "support_tenant_approve",
            Self::Start => "support_start",
            Self::End => "support_end",
            Self::Read => "support_read",
            Self::FieldRead => "support_field_read",
            Self::Write => "support_write",
        }
    }
}
