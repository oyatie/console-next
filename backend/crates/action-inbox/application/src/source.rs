//! Registered action-inbox source identifiers.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionInboxSource {
    Workflow,
    Dispatch,
    Support,
    WorkOrder,
    Payroll,
    Governance,
    EntityCorrections,
    RegistrationChecks,
    // Pre-registered lane sources (PREREG-1); each composition arm starts as
    // an empty-page stub that its lane fills.
    OrgChange,
    HrExit,
    HrLifecycle,
    HrRequests,
    HrRegister,
    HrInsurance,
    HrIdentity,
    /// N-1 source identifier; current composition emits HrUnplaced.
    HrBranch,
    HrUnplaced,
    HrContract,
    /// A contract recorded without a wage, for whoever holds the payroll right over that person.
    HrContractPay,
    /// A stay whose last day is near or past.
    HrResidence,
    PeriodUnlock,
    Setup,
    GrantNotice,
    SupportAccess,
    PrivacyRequests,
    AccountBindingReview,
    /// A leave request waiting for the caller's decision.
    Leave,
    /// A decision taken alone on a sole-holder exception, until someone else reviews it.
    SoleHolderReview,
    /// Access on a closing department, for whoever manages access there.
    AccessMoves,
    /// A loosening somebody else planned, for whoever may take it back, until it starts.
    PlannedSettings,
    /// A phone reported lost from the sign-in page, for whoever hands out logins.
    LostPhone,
    /// A first sign-in code that wrong birth dates used up, for whoever hands out logins.
    LoginCodeFailed,
    /// A to-do request the caller was asked to do, while it is open.
    TodoAssigned,
    /// A to-do request the caller made, while it is open or sent back.
    TodoRequested,
}

impl ActionInboxSource {
    pub const ALL: [Self; 33] = [
        Self::Workflow,
        Self::Dispatch,
        Self::Support,
        Self::WorkOrder,
        Self::Payroll,
        Self::Governance,
        Self::EntityCorrections,
        Self::RegistrationChecks,
        Self::OrgChange,
        Self::HrExit,
        Self::HrLifecycle,
        Self::HrRequests,
        Self::HrRegister,
        Self::HrInsurance,
        Self::HrIdentity,
        Self::HrUnplaced,
        Self::HrContract,
        Self::HrContractPay,
        Self::HrResidence,
        Self::PeriodUnlock,
        Self::Setup,
        Self::GrantNotice,
        Self::SupportAccess,
        Self::PrivacyRequests,
        Self::AccountBindingReview,
        Self::Leave,
        Self::SoleHolderReview,
        Self::AccessMoves,
        Self::PlannedSettings,
        Self::LostPhone,
        Self::LoginCodeFailed,
        Self::TodoAssigned,
        Self::TodoRequested,
    ];
}
