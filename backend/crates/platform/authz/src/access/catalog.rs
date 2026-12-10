//! AX-2: the platform-fixed data-domain × level catalog (access-model §2.6).
//! The operation-key tags live in `tags.rs`.

use serde::{Deserialize, Serialize};

/// A platform data domain. Wire names are the snake-case keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Org,
    HrBasic,
    Appointment,
    Exit,
    Attendance,
    Leave,
    Pay,
    Bank,
    Evaluation,
    Discipline,
    Sensitive,
    Documents,
    Notice,
    Access,
    Audit,
    Integrity,
    Settings,
    Exceptions,
    Retention,
    Tenant,
    SupportAccess,
    TodoRequest,
    Consulting,
    ConsultingActions,
    InspectionScheduling,
    InspectionRounds,
    OrderRead,
    OrderIntake,
    OrderAssignment,
    OrderWork,
    OrderTarget,
    OrderReview,
    PlanRequest,
    PlanReview,
    EquipmentRegister,
    EquipmentImport,
    EquipmentLedger,
    EquipmentQuotes,
    RentalObservation,
    RentalRegistration,
    RentalQuoting,
    RentalApproval,
    RentalDelivery,
    RentalInspection,
    RentalAssessment,
    RentalDisposition,
}

/// View · edit · approve · export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    View,
    Edit,
    Approve,
    Export,
}

/// Why a role line does not fit the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogError {
    DomainUnknown,
    DomainNotGrantable,
    LevelNotOffered,
    LevelUnknown,
    LevelsEmpty,
}

impl CatalogError {
    /// The stable wire code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::DomainUnknown => "domain_unknown",
            Self::DomainNotGrantable => "domain_not_grantable",
            Self::LevelNotOffered => "level_not_offered",
            Self::LevelUnknown => "level_unknown",
            Self::LevelsEmpty => "lines_empty",
        }
    }
}

const ALL4: &[Level] = &[Level::View, Level::Edit, Level::Approve, Level::Export];
const VIEW_EDIT_EXPORT: &[Level] = &[Level::View, Level::Edit, Level::Export];
const VIEW_EDIT_APPROVE: &[Level] = &[Level::View, Level::Edit, Level::Approve];

impl Domain {
    pub const ALL: [Self; 46] = [
        Self::Org,
        Self::HrBasic,
        Self::Appointment,
        Self::Exit,
        Self::Attendance,
        Self::Leave,
        Self::Pay,
        Self::Bank,
        Self::Evaluation,
        Self::Discipline,
        Self::Sensitive,
        Self::Documents,
        Self::Notice,
        Self::Access,
        Self::Audit,
        Self::Integrity,
        Self::Settings,
        Self::Exceptions,
        Self::Retention,
        Self::Tenant,
        Self::SupportAccess,
        Self::TodoRequest,
        Self::Consulting,
        Self::ConsultingActions,
        Self::InspectionScheduling,
        Self::InspectionRounds,
        Self::OrderRead,
        Self::OrderIntake,
        Self::OrderAssignment,
        Self::OrderWork,
        Self::OrderTarget,
        Self::OrderReview,
        Self::PlanRequest,
        Self::PlanReview,
        Self::EquipmentRegister,
        Self::EquipmentImport,
        Self::EquipmentLedger,
        Self::EquipmentQuotes,
        Self::RentalObservation,
        Self::RentalRegistration,
        Self::RentalQuoting,
        Self::RentalApproval,
        Self::RentalDelivery,
        Self::RentalInspection,
        Self::RentalAssessment,
        Self::RentalDisposition,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Org => "org",
            Self::HrBasic => "hr_basic",
            Self::Appointment => "appointment",
            Self::Exit => "exit",
            Self::Attendance => "attendance",
            Self::Leave => "leave",
            Self::Pay => "pay",
            Self::Bank => "bank",
            Self::Evaluation => "evaluation",
            Self::Discipline => "discipline",
            Self::Sensitive => "sensitive",
            Self::Documents => "documents",
            Self::Notice => "notice",
            Self::Access => "access",
            Self::Audit => "audit",
            Self::Integrity => "integrity",
            Self::Settings => "settings",
            Self::Exceptions => "exceptions",
            Self::Retention => "retention",
            Self::Tenant => "tenant",
            Self::SupportAccess => "support_access",
            Self::TodoRequest => "todo_request",
            Self::Consulting => "consulting",
            Self::ConsultingActions => "consulting_actions",
            Self::InspectionScheduling => "inspection_scheduling",
            Self::InspectionRounds => "inspection_rounds",
            Self::OrderRead => "order_read",
            Self::OrderIntake => "order_intake",
            Self::OrderAssignment => "order_assignment",
            Self::OrderWork => "order_work",
            Self::OrderTarget => "order_target",
            Self::OrderReview => "order_review",
            Self::PlanRequest => "plan_request",
            Self::PlanReview => "plan_review",
            Self::EquipmentRegister => "equipment_register",
            Self::EquipmentImport => "equipment_import",
            Self::EquipmentLedger => "equipment_ledger",
            Self::EquipmentQuotes => "equipment_quotes",
            Self::RentalObservation => "rental_observation",
            Self::RentalRegistration => "rental_registration",
            Self::RentalQuoting => "rental_quoting",
            Self::RentalApproval => "rental_approval",
            Self::RentalDelivery => "rental_delivery",
            Self::RentalInspection => "rental_inspection",
            Self::RentalAssessment => "rental_assessment",
            Self::RentalDisposition => "rental_disposition",
        }
    }

    /// # Errors
    /// `DomainUnknown` for any other string.
    pub fn parse(raw: &str) -> Result<Self, CatalogError> {
        Self::ALL
            .into_iter()
            .find(|d| d.as_str() == raw)
            .ok_or(CatalogError::DomainUnknown)
    }

    /// The levels a role line may carry for this domain, in display order.
    /// Empty = listed but not grantable (discipline until its module mounts).
    #[must_use]
    pub const fn offered(self) -> &'static [Level] {
        match self {
            Self::Org
            | Self::HrBasic
            | Self::Appointment
            | Self::Exit
            | Self::Attendance
            | Self::Pay
            | Self::Evaluation
            | Self::Documents
            | Self::Access => ALL4,
            Self::Bank | Self::Sensitive => VIEW_EDIT_EXPORT,
            Self::Notice => &[Level::View, Level::Edit],
            Self::Audit => &[Level::View, Level::Approve, Level::Export],
            Self::Integrity => &[Level::View, Level::Approve],
            Self::Settings | Self::Exceptions | Self::Retention => VIEW_EDIT_APPROVE,
            Self::Tenant | Self::SupportAccess | Self::Leave => &[Level::Approve],
            Self::TodoRequest
            | Self::ConsultingActions
            | Self::InspectionScheduling
            | Self::InspectionRounds => &[Level::Edit],
            Self::OrderRead => &[Level::View],
            Self::OrderIntake => &[Level::Edit],
            Self::OrderAssignment => &[Level::Edit],
            Self::OrderWork => &[Level::Edit],
            Self::OrderTarget => &[Level::Edit],
            Self::OrderReview => &[Level::Approve],
            Self::PlanRequest => &[Level::Edit],
            Self::PlanReview => &[Level::Approve],
            Self::EquipmentRegister => &[Level::View, Level::Edit],
            Self::EquipmentImport => &[Level::Edit],
            Self::EquipmentLedger => &[Level::View, Level::Edit],
            Self::EquipmentQuotes => &[Level::Edit],
            Self::RentalObservation => &[Level::View],
            Self::RentalRegistration => &[Level::Edit],
            Self::RentalQuoting => &[Level::Edit],
            Self::RentalApproval => &[Level::Approve],
            Self::RentalDelivery => &[Level::Edit],
            Self::RentalInspection => &[Level::Edit],
            Self::RentalAssessment => &[Level::Edit],
            Self::RentalDisposition => &[Level::Edit],
            Self::Consulting => &[Level::View],
            Self::Discipline => &[],
        }
    }

    #[must_use]
    pub const fn grantable(self) -> bool {
        !self.offered().is_empty()
    }

    /// Whether a line in this domain reaches records at its grant's node. A
    /// to-do request line only lets the holder ask colleagues there, so it
    /// widens no read: no branch, legal entity, workplace or setup checklist.
    #[must_use]
    pub const fn reads(self) -> bool {
        !matches!(
            self,
            Self::TodoRequest | Self::Consulting | Self::ConsultingActions
        )
    }

    /// Live record clearance groups, independent of legacy operation keys.
    #[must_use]
    pub const fn record_levels(self) -> &'static [Level] {
        match self {
            Self::Sensitive => self.offered(),
            _ => &[],
        }
    }
}

impl Level {
    pub const ALL: [Self; 4] = [Self::View, Self::Edit, Self::Approve, Self::Export];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Edit => "edit",
            Self::Approve => "approve",
            Self::Export => "export",
        }
    }

    /// # Errors
    /// `LevelUnknown` for any other string.
    pub fn parse(raw: &str) -> Result<Self, CatalogError> {
        Self::ALL
            .into_iter()
            .find(|l| l.as_str() == raw)
            .ok_or(CatalogError::LevelUnknown)
    }
}

/// The Cedar action group of one (domain, level), e.g. `hr_basic::edit`.
#[must_use]
pub fn action_group(domain: Domain, level: Level) -> String {
    format!("{}::{}", domain.as_str(), level.as_str())
}

/// The (domain, level) a `domain::level` action group names, when the catalog offers
/// that level; `None` for anything else.
#[must_use]
pub fn parse_action_group(raw: &str) -> Option<(Domain, Level)> {
    let (domain, level) = raw.split_once("::")?;
    let (domain, level) = (Domain::parse(domain).ok()?, Level::parse(level).ok()?);
    domain.offered().contains(&level).then_some((domain, level))
}

/// Normalize one line: every level offered by the domain, `view` added when an
/// edit/approve/export level implies it and the domain offers it, sorted and
/// de-duplicated.
///
/// # Errors
/// `DomainNotGrantable`, `LevelsEmpty` or `LevelNotOffered`.
pub fn normalize_levels(domain: Domain, levels: &[Level]) -> Result<Vec<Level>, CatalogError> {
    if !domain.grantable() {
        return Err(CatalogError::DomainNotGrantable);
    }
    if levels.is_empty() {
        return Err(CatalogError::LevelsEmpty);
    }
    let offered = domain.offered();
    if levels.iter().any(|l| !offered.contains(l)) {
        return Err(CatalogError::LevelNotOffered);
    }
    let mut out: Vec<Level> = levels.to_vec();
    if offered.contains(&Level::View) {
        out.push(Level::View);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}
