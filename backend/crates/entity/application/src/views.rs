//! Read views (wire shapes). Identifiers are sent canonical with a display
//! form beside them, so the client never re-implements a mask it can get wrong.

use console_entity_domain::KrAddress;
use console_entity_domain::codes::{
    BizKind, BrnPendingReason, CloseReason, DirectorRole, InsuranceStatus, InsuranceUnitMode,
    Insurer, NtsTaxType, OperatingStatus, RepresentationMode, UnverifiedReason, VatUnitBasis,
    VatUnitMode, WithholdingMode,
};
use console_entity_domain::legal_entity::CodeRef;
use console_entity_domain::refusal::Warning;
use console_entity_domain::workplace::WithholdingTarget;
use serde::Serialize;
use uuid::Uuid;

/// Canonical digits plus the masked form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Formatted {
    pub value: String,
    pub display: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LegalEntityView {
    #[serde(flatten)]
    pub read: crate::ReadStamp,
    pub id: Uuid,
    pub biz_kind: Option<BizKind>,
    pub crn: Option<Formatted>,
    pub needs_confirmation: bool,
    pub identity_locked: bool,
    /// Being incorporated: recorded before its incorporation registration (no
    /// corporate registration number yet).
    pub founding: bool,
    /// Whether the reader may manage this legal entity itself (Cedar
    /// `legal_entity_manage` within their scope): edit verbs are offered only
    /// then. Set by the REST face; `false` from the store.
    pub can_manage: bool,
    #[serde(with = "crate::iso_date::option")]
    pub closed_on: Option<time::Date>,
    /// Why it closed (dissolution / business closure); set with `closed_on`.
    pub close_reason_code: Option<CloseReason>,
    pub primary_workplace_id: Option<Uuid>,
    pub head_office_workplace_id: Option<Uuid>,
    pub head_office_has_no_workplace: bool,
    pub identity_problems: Vec<Warning>,
    /// Open one-time reviews: a registration trade name that differed from the name
    /// when the name became single-source. Personal readers only.
    pub name_reviews: Vec<NameReview>,
    pub current: Option<LegalEntityState>,
    /// Revisions dated after today (KST), oldest first.
    pub scheduled: Vec<LegalEntityState>,
    /// The newest revision, whatever its date (0: none): the next one names it.
    pub newest_version: i32,
    pub registrations: Vec<RegistrationView>,
    pub workplaces: Vec<WorkplaceView>,
    /// Regular employee count of the legal entity (the Labor Standards Act
    /// unit by default, Supreme Court 2023Du57876).
    pub regular_workers: crate::RegularWorkers,
}

#[derive(Debug, Clone, Serialize)]
pub struct NameReview {
    pub id: Uuid,
    pub registration_id: Uuid,
    pub entity_name: String,
    pub registration_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LegalEntityState {
    pub version: i32,
    #[serde(with = "crate::iso_date")]
    pub effective_from: time::Date,
    /// The as-of date is before the first record: this is that first record
    /// (INTEG-3), shown so the screen is never blank before the business start date.
    pub before_first_record: bool,
    pub name: String,
    pub display_name: Option<String>,
    pub english_name: Option<String>,
    pub representation_mode: Option<RepresentationMode>,
    /// Omitted (`null`) for callers without the restricted-read permission.
    pub representatives: Option<Vec<String>>,
    pub additional_representatives: i32,
    pub head_office_address: Option<KrAddress>,
    #[serde(with = "crate::iso_date::option")]
    pub incorporated_on: Option<time::Date>,
    pub fiscal_year_end_month: Option<i16>,
    pub capital_won: Option<i64>,
    /// Executives (Commercial Act §317②8), printed order. Omitted (`null`) for callers
    /// without the restricted-read permission, like the representatives.
    pub directors: Option<Vec<DirectorView>>,
    pub vat_unit_mode: Option<VatUnitMode>,
    pub vat_unit_mode_basis: Option<VatUnitBasis>,
    pub main_ksic: Option<CodeRef>,
    pub main_phone: Option<Formatted>,
    pub priority_support: Option<String>,
    pub priority_support_basis: Option<String>,
    pub large_group_member: Option<bool>,
    pub change_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectorView {
    pub role: DirectorRole,
    pub name: String,
    #[serde(with = "crate::iso_date::option")]
    pub appointed_on: Option<time::Date>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistrationView {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    pub brn: Option<Formatted>,
    pub brn_pending_reason: Option<BrnPendingReason>,
    pub holder_workplace_id: Option<Uuid>,
    pub verification_tier: String,
    pub voided: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nts_check: Option<crate::registration_check::CheckEvidence>,
    pub unverified_reason: Option<UnverifiedReason>,
    pub needs_confirmation: bool,
    pub identity_locked: bool,
    #[serde(with = "crate::iso_date::option")]
    pub closed_on: Option<time::Date>,
    pub current: Option<RegistrationState>,
    /// Revisions dated after today (KST), oldest first.
    pub scheduled: Vec<RegistrationState>,
    /// The newest revision, whatever its date (0: none): the next one names it.
    pub newest_version: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistrationState {
    pub version: i32,
    #[serde(with = "crate::iso_date")]
    pub effective_from: time::Date,
    /// The as-of date is before the first record: this is that first record
    /// (INTEG-3), shown so the screen is never blank before the business start date.
    pub before_first_record: bool,
    /// INDIVIDUAL: the certificate's own trade name (legacy NULL falls back to
    /// the entity name). Other kinds: the entity's legal entity name, derived.
    pub trade_name: String,
    pub classification_reason: Option<String>,
    #[serde(with = "crate::iso_date::option")]
    pub opened_on: Option<time::Date>,
    pub business_address: Option<KrAddress>,
    pub business_types: Vec<BusinessTypeView>,
    pub unit_taxation: Option<bool>,
    pub tax_type: Option<NtsTaxType>,
    pub tax_office_code: Option<String>,
    pub tax_office_label: Option<String>,
    pub issue_reason_kind: Option<String>,
    pub issue_reason_sub: Option<String>,
    pub issue_reason_as_printed: Option<String>,
    #[serde(with = "crate::iso_date::option")]
    pub cert_issued_on: Option<time::Date>,
    pub e_invoice_email: Option<String>,
    pub liquor_license_no: Option<String>,
    pub production_factor: Option<String>,
    pub co_owners: Option<Vec<String>>,
    pub status: OperatingStatus,
    #[serde(with = "crate::iso_date::option")]
    pub status_since: Option<time::Date>,
    /// The business suspension's expected end, as reported (SUSPENDED only).
    #[serde(with = "crate::iso_date::option")]
    pub status_until: Option<time::Date>,
    pub change_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BusinessTypeView {
    pub is_main: bool,
    pub sector_as_printed: String,
    pub item_as_printed: String,
    pub nts_code: Option<String>,
    pub ksic: Option<CodeRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkplaceView {
    /// First date both the workplace and its employer exist.
    #[serde(with = "crate::iso_date::option")]
    pub placement_opens_on: Option<time::Date>,
    /// First date a placement may start, as every placement is checked: `None` during setup while
    /// nobody entered an opening date.
    #[serde(with = "crate::iso_date::option")]
    pub placement_admits_from: Option<time::Date>,
    /// What the opening date rests on: `ENTERED`, or `EARLIEST_PLACEMENT` or `NOT_ENTERED` while
    /// nobody has entered one (before and after go-live).
    pub opened_on_basis: String,
    #[serde(flatten)]
    pub read: crate::ReadStamp,
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    pub registration_id: Option<Uuid>,
    pub sub_serial: Option<String>,
    pub not_registered_reason: Option<CodeRef>,
    pub is_abstract: bool,
    /// The only registration warning state: no registration, no completed
    /// not-required answer, and not an abstract workplace.
    pub registration_todo: bool,
    pub filing_registration_id: Option<Uuid>,
    pub default_branch_id: Option<Uuid>,
    /// Workplace kind code (decisions #18); `None` = unassigned.
    pub kind_code: Option<String>,
    /// Workplace code (review R16): unique among open workplaces; `None` = none.
    pub code: Option<String>,
    /// Appointed workplace head (BG-3); `None` = vacant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<crate::OrgUnitHeadRef>,
    /// Active leadership appointments (primary, co-head, acting) as of the read date.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub heads: Vec<crate::OrgUnitHeadAppointmentRef>,
    pub is_primary: bool,
    pub is_head_office: bool,
    pub needs_confirmation: bool,
    /// Whether the reader may manage this workplace (set by the REST face).
    pub can_manage: bool,
    #[serde(with = "crate::iso_date::option")]
    pub closed_on: Option<time::Date>,
    pub current: Option<WorkplaceState>,
    /// Revisions dated after today (KST), oldest first.
    pub scheduled: Vec<WorkplaceState>,
    /// The newest revision, whatever its date (0: none): the next one names it.
    pub newest_version: i32,
    pub insurance: Vec<InsuranceView>,
    /// Insurance changes dated after the row of their insurer in `insurance`, by date.
    pub insurance_scheduled: Vec<InsuranceView>,
    /// The newest insurance change, whatever its date (0: none): the next one names it.
    pub insurance_version: i32,
    pub withholding: WithholdingTarget,
    /// Active people assigned here today (KST).
    pub headcount: i64,
    /// The workplace's own SITE org unit (decisions #14.1): register people
    /// with this `org_unit_id` to place them here with no department.
    pub org_unit_id: Option<Uuid>,
    /// Regular employee count of this workplace (HOLD; BW-35).
    pub regular_workers: crate::RegularWorkers,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkplaceState {
    pub version: i32,
    #[serde(with = "crate::iso_date")]
    pub effective_from: time::Date,
    /// The as-of date is before the first record: this is that first record
    /// (INTEG-3), shown so the screen is never blank before the business start date.
    pub before_first_record: bool,
    pub name: String,
    pub address: Option<KrAddress>,
    pub same_address_as_registration: bool,
    pub mail_address: Option<KrAddress>,
    /// When the place opened, as last recorded: one date for every state, never a dated change.
    #[serde(with = "crate::iso_date::option")]
    pub opened_on: Option<time::Date>,
    pub representative_name: Option<String>,
    pub main_product: Option<String>,
    pub phone: Option<Formatted>,
    pub fax: Option<Formatted>,
    pub mobile: Option<Formatted>,
    pub email: Option<String>,
    pub is_construction_site: bool,
    pub is_abstract: bool,
    pub not_registered_reason: Option<CodeRef>,
    pub status: OperatingStatus,
    #[serde(with = "crate::iso_date::option")]
    pub status_since: Option<time::Date>,
    /// The business suspension's expected end, as reported (SUSPENDED only).
    #[serde(with = "crate::iso_date::option")]
    pub status_until: Option<time::Date>,
    pub withholding_mode: Option<WithholdingMode>,
    #[serde(with = "crate::iso_date::option")]
    pub bulk_filed_on: Option<time::Date>,
    pub independent_lsa_unit: Option<bool>,
    /// Why this workplace is its own Labor Standards Act unit (required while flagged); sent
    /// back so a revise can resend it (MR-6).
    pub independent_lsa_evidence: Option<String>,
    pub change_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InsuranceView {
    pub insurer: Insurer,
    pub version: i32,
    #[serde(with = "crate::iso_date")]
    pub effective_from: time::Date,
    /// The as-of date is before the first record: this is that first record
    /// (INTEG-3), shown so the screen is never blank before the business start date.
    pub before_first_record: bool,
    pub status: InsuranceStatus,
    pub mgmt_no: Option<Formatted>,
    #[serde(with = "crate::iso_date::option")]
    pub established_on: Option<time::Date>,
    pub unit_mode: InsuranceUnitMode,
    pub main_workplace_id: Option<Uuid>,
}

/// A write's result: the record and its soft warnings (checksum, trade name differs…).
#[derive(Debug, Clone, Serialize)]
pub struct Saved<T> {
    pub record: T,
    pub warnings: Vec<Warning>,
    pub change_mode: String,
}

/// One distinct legacy company text with no mapped legal entity ("Tidy company names").
#[derive(Debug, Clone, Serialize)]
pub struct UnmappedCompany {
    pub company_text: String,
    pub employees: i64,
}

/// A legal entity's names, as its own record serves them.
#[derive(Debug, Clone, Serialize)]
pub struct EntityNames {
    pub name: String,
    pub display_name: Option<String>,
    pub english_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssignmentView {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    #[serde(with = "crate::iso_date")]
    pub valid_from: time::Date,
    #[serde(with = "crate::iso_date::option")]
    pub valid_to: Option<time::Date>,
    pub cause: String,
    /// On reads: today's names, where the reader's own list of legal entities shows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_entity_names: Option<EntityNames>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workplace_name: Option<String>,
}
