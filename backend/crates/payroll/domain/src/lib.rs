//! Korean payroll domain kernel.
//!
//! This crate intentionally contains pure, source-versioned data and guardrail
//! math only. It must not call external services, read environment variables, or
//! silently estimate tax-table values. Production payroll release remains gated
//! by licensed labor attorney / tax accountant validation artifacts.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
pub mod earned_withholding;
pub mod employer_insurance;
mod golden_case;
mod line_calculation;
pub mod minimum_wage;
pub mod pay_groups;
mod premium_bands;
pub mod provisional_settlement;
pub mod retro;
mod statutory_component;
pub const KR_RATE_TABLE_VERSION: &str = "statutory-rates-2026-12-11";

mod statutory_rates;
mod withholding_annex;
pub use line_calculation::{
    LineCalculation, LineCalculationInput, build_line_calculation,
    build_line_calculation_for_assessment,
};
pub use premium_bands::{health_premium_band_on, health_premium_bands, national_pension_limit_on};
pub use statutory_rates::{reference_value, statutory_contribution_rates};
pub use withholding_annex::{
    simplified_withholding_table_instruments, withholding_table_instrument_on,
};
mod severance;
pub use golden_case::GoldenPayrollCase;
pub use severance::{SeverancePayInput, WonRatio};
pub mod severance_window;

pub use minimum_wage::*;

use console_kernel_core::KernelError;
use time::{Date, macros::date};

pub use console_kernel_core::{EffectivePeriod, OfficialSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributionCode {
    NationalPension,
    HealthInsurance,
    LongTermCare,
    EmploymentUnemployment,
    IndustrialAccident,
}

/// A named legal instrument — the document that actually sets a number.
///
/// Deliberately NOT an agency explainer page. The version anchor is
/// (statute ID, MST, enforcement date) for a statute and (administrative-rule
/// serial number, issuance number) for a public notice; `promulgation_ko` +
/// `enforced_on` carry the citable half of that here. A `flSeq` file handle is
/// never an anchor: three different `flSeq` values serve byte-identical Annex 2 content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instrument {
    /// Statute name or administrative-rule name.
    pub name_ko: &'static str,
    /// The article carrying the number, quoted tightly enough to diff.
    pub article_ko: &'static str,
    /// Promulgation number (statute) or issuance number (public notice).
    pub promulgation_ko: &'static str,
    /// Enforcement date of the text quoted in `article_ko`.
    pub enforced_on: Date,
    pub url: &'static str,
    pub retrieved_on: Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributionBasis {
    /// Standard monthly income (National Pension Act Article 3(1) item 5),
    /// clamped by the public-notice band.
    MonthlyStandardIncome,
    /// Monthly remuneration (National Health Insurance Act Article 70).
    MonthlyRemuneration,
    /// Health insurance premium amount — long-term care's statutory basis under
    /// Long-Term Care Insurance Act Article 9(1). NOT monthly remuneration:
    /// modelling it as a direct rate on monthly remuneration is only
    /// arithmetically close, and is wrong by a multiple for anyone with a reduction/exemption.
    HealthInsurancePremium,
    /// Per-industry rate — employer-side, per-entity, never an employee line.
    IndustryTariff,
}

/// Truncate below 10 won. National Treasury Management Act Article 47(1)
/// verbatim, quoted here in translation (statute ID 009409, MST 218677, efYd
/// 20200609 — the slice in force at every citing row's `effective_from`; MST
/// 276079 / in force 2026-01-02 is the LATER slice an earlier round read, and
/// its Article 47(1) is word-for-word the same): "Where the receipt or
/// payment of national treasury funds has an odd remainder of less than 10
/// won, the odd remainder shall not be counted, and where the whole amount is
/// less than 10 won, the whole amount shall not be counted either". The
/// statute says 'kkeutsu' (odd remainder), not 'dansu' (fraction) — the two
/// bridges that reach it use the other word, and quoting either loosely is how
/// a citation stops being checkable.
///
/// Three bridges reach it: National Health Insurance Act Article 107,
/// Long-Term Care Insurance Act Article 64 (applied mutatis mutandis), and
/// National Pension Act Article 117. Non-negative input only.
const fn trunc10(won: i128) -> i128 {
    won - won % 10
}

/// The competing candidate when truncation vs rounding is not settled by any text read.
const fn round10(won: i128) -> i128 {
    (won + 5) / 10 * 10
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundingUnit {
    /// Floored to the whole won by integer division: the disclosed assumption for a
    /// deduction no statute gives a unit (employment and industrial accident insurance).
    ExactWon,
    Trunc10,
    Round10,
}

impl RoundingUnit {
    const fn apply(self, won: i128) -> i128 {
        match self {
            Self::ExactWon => won,
            Self::Trunc10 => trunc10(won),
            Self::Round10 => round10(won),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExactWon => "EXACT_WON",
            Self::Trunc10 => "TRUNC_10_WON",
            Self::Round10 => "ROUND_10_WON",
        }
    }
}

/// How one component's won figure is rounded.
///
/// Three states, and the difference between them is the whole proposition:
///
/// - `Resolved` — an instrument prescribes the unit, and it is cited.
/// - `Assumed` — **nothing** prescribes it. The unit is a disclosed assumption
///   and no instrument is named, because naming one that does not settle the
///   question produces a citation that is auditable and false.
/// - `Unresolved` — two instruments compete. Both candidates are computed and
///   the amount is emitted **only when they produce the identical won**;
///   otherwise the component is blocked and names its `question_id`. Picking a
///   default "because it is usually right" is the failure this exists to
///   prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Resolved {
        unit: RoundingUnit,
        instrument: Instrument,
    },
    Assumed {
        unit: RoundingUnit,
        note_ko: &'static str,
    },
    Unresolved {
        candidates: [RoundingUnit; 2],
        question_id: &'static str,
    },
}

impl Rounding {
    /// `Err(question_id)` when the unresolved candidates disagree.
    fn apply(self, raw: i128) -> Result<i128, &'static str> {
        match self {
            Self::Resolved { unit, .. } | Self::Assumed { unit, .. } => Ok(unit.apply(raw)),
            Self::Unresolved {
                candidates,
                question_id,
            } => {
                let first = candidates[0].apply(raw);
                if candidates.iter().all(|unit| unit.apply(raw) == first) {
                    Ok(first)
                } else {
                    Err(question_id)
                }
            }
        }
    }
}

/// Who bears the premium, and how the bearer's share is derived from the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareRule {
    /// "50/100 of the premium amount each" (National Health Insurance Act
    /// Article 76(1); applied mutatis mutandis to long-term care via
    /// Long-Term Care Insurance Act Article 11).
    Half { rounding: Rounding },
    /// The rate already IS the employee share — there is no halving step.
    WholeOfRate,
    /// Borne in full by the employer (Insurance Premium Collection Act Article
    /// 13(5)). No employee line exists at all.
    EmployerOnly,
}

/// "Public Notice on the Upper and Lower Limits of Monthly Health Insurance
/// Premiums" — the fifth public notice the source register never listed.
/// Applied to the TOTAL premium, after fraction truncation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyPremiumClamp {
    pub floor_won: i64,
    pub cap_won: i64,
    pub instrument: Instrument,
    /// Carried forward while the notice for its period is not yet issued.
    pub provisional: bool,
}

/// One effective-dated statutory contribution rate, instrument-level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatutoryRate {
    pub code: ContributionCode,
    pub period: EffectivePeriod,
    pub basis: ContributionBasis,
    /// Integer rate/ratio on the basis — NEVER a decimal literal. Long-term care
    /// is exactly 9,448/71,900 of the health insurance premium amount through the October 2026 assessment.
    pub rate_num: i64,
    pub rate_den: i64,
    pub total_rounding: Rounding,
    pub employee_share: ShareRule,
    pub clamp_required: bool,
    pub instrument: Instrument,
    /// The instrument that sets the bearer split, when it is a different one.
    pub share_instrument: Option<Instrument>,
    /// What is actually established about the version quoted, stated so a
    /// reviewer is never told more than was verified.
    pub provenance: &'static str,
    /// The instrument in force is used while an announced change awaits promulgation.
    pub provisional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyBaseLimit {
    pub period: EffectivePeriod,
    pub minimum_won: i64,
    pub maximum_won: i64,
    pub instrument: Instrument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtsWithholdingTaxRow {
    pub table_version: &'static str,
    pub monthly_income_tax_won: i64,
    pub local_income_tax_won: i64,
    pub source: OfficialSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollDraftInput {
    pub pay_date: Date,
    pub monthly_remuneration_won: i64,
    pub pension_standard_monthly_income_won: Option<i64>,
    pub nts_tax_row: Option<NtsWithholdingTaxRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeductionLine {
    pub code: DeductionCode,
    pub label_ko: &'static str,
    pub amount_won: i64,
    pub source_url: &'static str,
    /// Computed from a provisional rate or band, so the amount may be settled later.
    pub provisional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeductionCode {
    NationalPension,
    HealthInsurance,
    LongTermCare,
    EmploymentInsurance,
    IncomeTax,
    LocalIncomeTax,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollDraft {
    pub pay_date: Date,
    pub gross_wage_won: i64,
    pub taxable_income_tax_table_version: &'static str,
    pub lines: Vec<DeductionLine>,
    pub total_employee_deductions_won: i64,
    pub net_pay_won: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeverancePayDraft {
    pub hire_date: Date,
    pub exit_date: Date,
    pub service_days: i64,
    pub average_wage_period_start: Date,
    pub average_wage_period_end: Date,
    pub average_wage_calendar_days: i64,
    pub average_wage_total_won: i64,
    pub average_daily_wage_milliwon: i64,
    pub ordinary_daily_wage_won: i64,
    /// The daily wage that actually governed severance: max(average, ordinary).
    /// Auditable proof of which statutory basis won.
    pub statutory_daily_wage_milliwon: i64,
    pub statutory_30_day_wage_won: i64,
    pub severance_pay_won: i64,
    pub source: OfficialSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfessionalReviewerKind {
    LaborAttorney,
    TaxAccountant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfessionalValidation {
    pub reviewer_kind: ProfessionalReviewerKind,
    pub reviewed_on: Date,
    pub artifact_sha256: String,
    pub reviewer_reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollReleaseGateInput {
    pub rate_table_version: String,
    pub official_source_urls: Vec<String>,
    pub golden_cases: Vec<GoldenPayrollCase>,
    pub professional_validation: Option<ProfessionalValidation>,
}

/// The persisted lifecycle states already admitted by
/// `payroll_draft_runs.status` (migration 0074).
///
/// This is deliberately separate from tax calculation: a lifecycle decision
/// records whether a run may advance toward review, approval, and issuance;
/// it never manufactures a payable amount or an external bank transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayrollRunStatus {
    Staged,
    BlockedLegalGate,
    ReadyForReview,
    Approved,
    Issued,
    Void,
}

impl PayrollRunStatus {
    /// Parse only the storage values defined by migration 0074.
    pub fn parse(value: &str) -> Result<Self, KernelError> {
        match value {
            "STAGED" => Ok(Self::Staged),
            "BLOCKED_LEGAL_GATE" => Ok(Self::BlockedLegalGate),
            "READY_FOR_REVIEW" => Ok(Self::ReadyForReview),
            "APPROVED" => Ok(Self::Approved),
            "ISSUED" => Ok(Self::Issued),
            "VOID" => Ok(Self::Void),
            _ => Err(KernelError::validation("unknown payroll run status")),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Staged => "STAGED",
            Self::BlockedLegalGate => "BLOCKED_LEGAL_GATE",
            Self::ReadyForReview => "READY_FOR_REVIEW",
            Self::Approved => "APPROVED",
            Self::Issued => "ISSUED",
            Self::Void => "VOID",
        }
    }
}

/// A close-to-payslip command.
///
/// Approval is a pure transition after close prerequisites have been proven.
/// Calculation and issuance remain fail-closed until their regulated evidence
/// contracts are available to the persistence and transport layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayrollRunCommand {
    Calculate,
    Approve { approver_is_creator: bool },
    MarkIssued,
}

/// Facts which must all hold before a payroll run can advance.
///
/// `attendance_month_closes` is intentionally an org-level close. A branch
/// close cannot attest a whole payroll population, and a payroll lock must be
/// active for the *same* organization and exact calendar month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayrollClosePrerequisites {
    pub period_start: Date,
    pub period_end: Date,
    pub org_month_close_present: bool,
    pub active_exact_payroll_lock_present: bool,
    pub unresolved_attendance_exception_count: u64,
}

/// The deterministic outcome of one lifecycle command. `idempotent` means a
/// retry observed the terminal state that the command itself requests and made
/// no new transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayrollRunTransition {
    pub status: PayrollRunStatus,
    pub idempotent: bool,
}

/// Fail closed unless an existing run has an exact org/month attendance close,
/// its active payroll period lock, and no unresolved attendance exceptions.
///
/// It permits only the approval transition: `Calculate` and `MarkIssued` return
/// `Conflict` unconditionally.
///
/// # NOTHING IN PRODUCTION CALLS THIS
///
/// Read the previous sentence as a statement about this function only, never
/// about the system. This guard has **no non-test caller**: every call site is
/// inside this file's `#[cfg(test)] mod tests`. The doc comment here previously
/// said it was "intentionally reusable by every persistence/transport adapter"
/// and that calculation and issuance "remain blocked" — and both readings were
/// false at the system level:
///
/// - **Calculation is not blocked.** It ships and works, through
///   `console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx`, a
///   parallel path added later that never consults this function. That path
///   gates on a raw string compare, `run.status != "ATTENDANCE_CLOSED"`, as do
///   the submit, decide, schedule-disbursement and attest steps.
/// - **Issuance is not gated on step-up.** No step-up mechanism exists anywhere
///   in the payroll crates; the only occurrence of the phrase in the whole
///   payroll tree is a test name below. The mechanism does exist elsewhere
///   (`verify_step_up` in the inbox, financial and identity REST crates) and is
///   simply not wired here.
///
/// So this is a pure FSM kept for its shape, not an enforced boundary. Wiring
/// production through it — or deleting it — is a decision this comment does not
/// make. What it must not do is let a reader mistake it for the guard that
/// blocks payment, because the release gate is consulted in exactly one place
/// (`load_payslip_issuance_in_tx`, after `status == "PAID"`), which withholds
/// the wage statement and not the money.
pub fn transition_payroll_run(
    current: PayrollRunStatus,
    command: PayrollRunCommand,
    prerequisites: PayrollClosePrerequisites,
) -> Result<PayrollRunTransition, KernelError> {
    // A confirmed prior transition is a retry-safe no-op. In particular, a
    // later attendance correction or lock amendment must not turn a network
    // retry into a second mutation or a contradictory failure.
    if let (PayrollRunStatus::Approved, PayrollRunCommand::Approve { .. }) = (current, command) {
        return Ok(PayrollRunTransition {
            status: current,
            idempotent: true,
        });
    }
    validate_close_prerequisites(prerequisites)?;

    let (status, idempotent) = match command {
        PayrollRunCommand::Calculate => {
            return Err(KernelError::conflict(
                "payroll calculation is blocked until immutable validated release-gate evidence is persisted",
            ));
        }
        PayrollRunCommand::Approve {
            approver_is_creator,
        } => match current {
            PayrollRunStatus::ReadyForReview => {
                if approver_is_creator {
                    return Err(KernelError::forbidden(
                        "payroll run creator cannot approve the same run",
                    ));
                }
                (PayrollRunStatus::Approved, false)
            }
            PayrollRunStatus::Approved => unreachable!("handled as retry above"),
            PayrollRunStatus::Staged
            | PayrollRunStatus::BlockedLegalGate
            | PayrollRunStatus::Issued
            | PayrollRunStatus::Void => {
                return Err(KernelError::invalid_transition(
                    "payroll approval requires a run ready for review",
                ));
            }
        },
        PayrollRunCommand::MarkIssued => {
            return Err(KernelError::conflict(
                "payroll issuance is blocked until step-up authorization, audit evidence, and an immutable issuance artifact are persisted",
            ));
        }
    };
    Ok(PayrollRunTransition { status, idempotent })
}

fn validate_close_prerequisites(
    prerequisites: PayrollClosePrerequisites,
) -> Result<(), KernelError> {
    if !is_exact_calendar_month(prerequisites.period_start, prerequisites.period_end) {
        return Err(KernelError::validation(
            "payroll run period must be one exact calendar month",
        ));
    }
    if !prerequisites.org_month_close_present {
        return Err(KernelError::conflict(
            "payroll run requires an org-level attendance close for its exact month",
        ));
    }
    if !prerequisites.active_exact_payroll_lock_present {
        return Err(KernelError::conflict(
            "payroll run requires an active payroll period lock for its exact month",
        ));
    }
    if prerequisites.unresolved_attendance_exception_count != 0 {
        return Err(KernelError::conflict(
            "payroll run is blocked by unresolved attendance exceptions",
        ));
    }
    Ok(())
}

fn is_exact_calendar_month(period_start: Date, period_end: Date) -> bool {
    if period_start.day() != 1 {
        return false;
    }
    let Some(day_after_end) = period_end.next_day() else {
        return false;
    };
    if day_after_end.day() != 1 {
        return false;
    }
    match period_start.month() {
        time::Month::January => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::February
        }
        time::Month::February => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::March
        }
        time::Month::March => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::April
        }
        time::Month::April => {
            day_after_end.year() == period_start.year() && day_after_end.month() == time::Month::May
        }
        time::Month::May => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::June
        }
        time::Month::June => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::July
        }
        time::Month::July => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::August
        }
        time::Month::August => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::September
        }
        time::Month::September => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::October
        }
        time::Month::October => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::November
        }
        time::Month::November => {
            day_after_end.year() == period_start.year()
                && day_after_end.month() == time::Month::December
        }
        time::Month::December => {
            day_after_end.year() == period_start.year() + 1
                && day_after_end.month() == time::Month::January
        }
    }
}

#[must_use]
pub const fn payroll_sources_verified_on() -> Date {
    date!(2026 - 06 - 27)
}

#[must_use]
pub const fn moel_retirement_pay_source() -> OfficialSource {
    OfficialSource {
        authority: "Ministry of Employment and Labor",
        title: "Retirement pay average wage formula",
        url: "https://www.moel.go.kr/faq/faqView.do?seqRepeat=89",
        retrieved_on: date!(2026 - 07 - 03),
    }
}

#[must_use]
pub const fn nhis_qualification_loss_form_source() -> OfficialSource {
    OfficialSource {
        authority: "National Health Insurance Service",
        title: "4-insurance workplace subscriber qualification loss report",
        url: "https://www.nhis.or.kr/static/html/wbdb/f/wbdbf0201.html",
        retrieved_on: date!(2026 - 07 - 03),
    }
}

#[must_use]
pub const fn nps_source() -> OfficialSource {
    OfficialSource {
        authority: "국민연금공단",
        title: "사업장가입자 보험료율 및 기준소득월액 상·하한액",
        url: "https://www.nps.or.kr/pnsinfo/ntpsklg/getOHAF0038M0.do",
        retrieved_on: payroll_sources_verified_on(),
    }
}

#[must_use]
pub const fn nhis_source() -> OfficialSource {
    OfficialSource {
        authority: "국민건강보험공단",
        title: "2026년도 보험료율 인상 안내",
        url: "https://edi.nhis.or.kr/portal/images/popup/20251204_pop01longdesc.html",
        retrieved_on: payroll_sources_verified_on(),
    }
}

#[must_use]
pub const fn nts_source() -> OfficialSource {
    OfficialSource {
        authority: "국세청",
        title: "근로소득 원천징수방법(간이세액표)",
        url: "https://www.nts.go.kr/nts/cm/cntnts/cntntsView.do?cntntsId=7862&mi=6583",
        retrieved_on: payroll_sources_verified_on(),
    }
}

#[must_use]
pub const fn minimum_wage_source() -> OfficialSource {
    OfficialSource {
        authority: "최저임금위원회",
        title: "연도별 최저임금 결정현황",
        url: "https://www.minimumwage.go.kr/minWage/policy/decisionMain.do",
        retrieved_on: payroll_sources_verified_on(),
    }
}

/// The date this crate's statutory instruments were last retrieved from
/// law.go.kr. Every `Instrument` below carries it.
///
/// # The per-article enforcement date is not a second witness
///
/// The citations below used to quote a per-article enforcement date (the
/// response's 'jomun sihaeng ilja' field) beside the law-level
/// `efYd`/enforcement date, as if the two corroborated each other. They are
/// **one** observation, not two: a `target=eflaw` response for a pinned `efYd`
/// reports that same date back on every article unit it contains, so both
/// numbers come from one fetch of one document. The pairing is gone from every
/// citation in this crate. Measured directly — Local Tax Act MST 282559
/// Article 103-13 is byte-identical across efYd 20260101, 20260424, 20260701
/// and 20270101, while the per-article enforcement date dutifully reports each
/// of those four dates in turn. It records which slice
/// was asked for; it corroborates nothing about the slice. The load-bearing
/// evidence is the pinned `efYd` plus the article text.
///
/// The digest backing that byte-identity claim, and the normalization needed to
/// reproduce it, are recorded once — on `local_income_tax_instrument`. It is
/// deliberately not repeated here: two hand-maintained copies of a number is the
/// defect this round is closing, not one to introduce.
#[must_use]
pub const fn statutory_instruments_retrieved_on() -> Date {
    date!(2026 - 08 - 01)
}

/// The employee's half of a 50/50 premium (National Health Insurance Act Article
/// 76(1)) drops its sub-ten-won remainder under Article 107 and National Treasury
/// Management Act Article 47(1); the employer bears the rest of the total, so the
/// two shares always add up to the premium.
const HEALTH_HALF_SHARE_ROUNDING: Rounding = Rounding::Resolved {
    unit: RoundingUnit::Trunc10,
    instrument: national_treasury_fraction_instrument(),
};

/// The same rule reaches long-term care through Long-Term Care Insurance Act
/// Articles 11 and 64.
const LONG_TERM_CARE_HALF_SHARE_ROUNDING: Rounding = Rounding::Resolved {
    unit: RoundingUnit::Trunc10,
    instrument: long_term_care_fraction_instrument(),
};

/// The negative search result the Employment Insurance / industrial accident
/// insurance rounding rests on, re-run 2026-08-01 against both in-force texts:
/// 'dansu' (fraction) / 'kkeutsu' (odd remainder) / 'gukgogeum' (national
/// treasury funds) occur **zero** times in the Insurance Premium Collection Act
/// (statute ID 009589, MST 247481, efYd 20240101, 101 article units), and its
/// Enforcement Decree (statute ID 009842, MST 280527, efYd 20251223, 118
/// article units) has exactly one 'gukgogeum' hit — **Article 41-5**, not
/// Article 41, and its paragraph 2 item 1, verbatim (in translation):
///
/// > 1. A contract under Article 2 of the "Act on Contracts to Which the State
/// >    Is a Party". However, a contract whose consideration is paid out of
/// >    government office operating expenses under Article 31 of the
/// >    "Enforcement Decree of the National Treasury Management Act" is excluded.
///
/// That is Article 41-5 (cases requiring proof of full payment of premiums,
/// etc.) carving government-office-operating-expense contracts out of the
/// proof-of-full-payment duty. It cites Article 31 of the "Enforcement Decree
/// of the National Treasury Management Act", not National Treasury Management
/// Act Article 47, and prescribes nothing about fractions. (The neighbouring
/// item 2 is the "Enforcement Decree of the Local Accounting Act" one — a
/// different item that contains no 'gukgogeum' at all, which an earlier
/// revision of this comment conflated with the hit.)
///
/// This is what `Rounding::Assumed` records. National Health Insurance Act
/// Article 107 truncates "premiums, etc." under the **National Health Insurance
/// Act**; the Insurance Premium Collection Act provides no mutatis mutandis
/// bridge to it, so citing it for an Insurance Premium Collection Act premium
/// would be a false citation, not a conservative one.
const NO_FRACTION_RULE_IN_COLLECTION_ACT: &str = "단수 규정 미발견 — 징수법 본문(MST 247481, efYd 20240101)과 같은 법 시행령(MST 280527, efYd 20251223) 어디에도 단수·끝수 조문이 없고 국고금관리법을 준용하는 조항도 없다. 시행령의 유일한 국고금 언급은 제41조의5제2항제1호가 「국고금 관리법 시행령」 제31조의 관서운영경비 계약을 완납증명 대상에서 제외한 것으로, 단수와 무관하다. 국민건강보험법 제107조는 같은 법 「보험료등」에만 미치므로 징수법 보험료에 준용할 근거가 없다. 절사 없는 정확분은 확인된 규칙이 아니라 공개된 가정이다(오차 <10원).";

/// National Health Insurance Act Article 107 → National Treasury Management Act Article 47(1).
///
/// Anchored to the slice in force at the rows it governs (effective
/// 2026-01-01): statute ID 001971, MST 265877, **efYd 20250423** — one pinned
/// fetch, one anchor (see `statutory_instruments_retrieved_on` on why the
/// response's own per-article enforcement date is not a second one). The
/// earlier anchor — Act No. 21065 / 2026-01-02 — was the NEXT slice, enforced a day
/// AFTER every row citing it began; it escaped
/// `no_rate_row_is_in_force_before_the_instrument_that_sets_it` only because
/// that test read `rate.instrument` and never the rounding instrument.
#[must_use]
pub const fn national_treasury_fraction_instrument() -> Instrument {
    Instrument {
        name_ko: "국민건강보험법",
        article_ko: "제107조 (「국고금관리법」 제47조에 따른 끝수는 계산하지 아니한다) → 국고금관리법 제47조제1항 (10원 미만의 단수는 계산하지 아니한다)",
        promulgation_ko: "법률 제20505호",
        enforced_on: date!(2025 - 04 - 23),
        url: "https://www.law.go.kr/법령/국민건강보험법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

/// National Pension Act Article 117 → National Treasury Management Act Article
/// 47(1) — the bridge an earlier round recorded as **absent**, and which the
/// 10-won truncation for pension premiums rests on.
///
/// Read via `target=eflaw` at the date the rows citing it begin: statute ID
/// 001781, MST 280269, **efYd 20260101** (promulgation number Act No. 21203,
/// promulgated 2025-12-16). The evidence is that the pinned 20260101 fetch
/// returns Article 117's text; the per-article enforcement date it prints
/// alongside is the same response echoing the same date, not a second witness.
/// "No rule was located" was a statement about the search, not about the
/// statute book; it is now a located rule and the truncation is no longer a disclosed assumption.
///
/// The earlier anchor 2026-06-17 was the trap: **MST 280269 carries two
/// enforcement-date slices, 20260101 and 20260617**, and any fetch that does
/// not pin `efYd` returns the later one. Article 117 is present verbatim in the
/// 20260101 slice, so
/// the rule is in force on the row's own `effective_from`.
#[must_use]
pub const fn national_pension_fraction_instrument() -> Instrument {
    Instrument {
        name_ko: "국민연금법",
        article_ko: "제117조(단수의 처리) 「이 법에 따른 급여ㆍ연금보험료ㆍ반환금 등을 계산할 때 그 금액에 10원 미만의 단수(端數)가 있으면 「국고금관리법」을 준용하여 계산한다」 → 국고금 관리법 제47조제1항 「… 10원 미만의 끝수가 있을 때에는 그 끝수는 계산하지 아니하고 …」",
        promulgation_ko: "법률 제21203호",
        enforced_on: date!(2026 - 01 - 01),
        url: "https://www.law.go.kr/법령/국민연금법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

#[must_use]
pub const fn national_pension_rate_instrument() -> Instrument {
    Instrument {
        name_ko: "국민연금법 부칙 <법률 제20903호, 2025. 4. 2.>",
        article_ko: "제4조제1항제1호 (기준소득월액의 1만분의 475) — 본칙 제88조제3항의 1천분의 65를 2026년에 대해 대체",
        promulgation_ko: "법률 제20903호",
        enforced_on: date!(2026 - 01 - 01),
        url: "https://www.law.go.kr/법령/국민연금법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

#[must_use]
pub const fn employment_insurance_rate_instrument() -> Instrument {
    Instrument {
        name_ko: "고용보험 및 산업재해보상보험의 보험료징수 등에 관한 법률 시행령",
        article_ko: "제12조제1항제2호 (실업급여 1천분의 18) — 법 제13조제2항에 따라 근로자가 2분의 1 부담",
        promulgation_ko: "대통령령 제35935호",
        enforced_on: date!(2025 - 12 - 23),
        url: "https://www.law.go.kr/법령/고용보험및산업재해보상보험의보험료징수등에관한법률시행령",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

/// Same slice, same correction as `national_treasury_fraction_instrument`:
/// statute ID 001971, MST 265877, efYd 20250423 (one pinned fetch, one anchor).
#[must_use]
pub const fn fifty_fifty_share_instrument() -> Instrument {
    Instrument {
        name_ko: "국민건강보험법",
        article_ko: "제76조제1항 (직장가입자와 사업주가 각각 보험료액의 100분의 50씩 부담한다)",
        promulgation_ko: "법률 제20505호",
        enforced_on: date!(2025 - 04 - 23),
        url: "https://www.law.go.kr/법령/국민건강보험법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

/// Long-term care does not reach the National Health Insurance Act directly —
/// it gets there by mutatis mutandis application, and **the bridge is part of the citation**.
///
/// The two functions below exist because naming only the destination
/// (National Health Insurance Act Article 107 / Article 76(1)) makes the
/// citation checkable only by a reader who already knows the chain — the
/// National Health Insurance Act says nothing about long-term care insurance
/// premiums on its own face. The Long-Term Care Insurance Act supplies the
/// chain in two different articles, both read at the slice in force when the
/// LTC rows begin: statute ID 010436, MST 281921, **efYd 20251230**, Act No. 21257.
///
/// Both are anchored at that earliest in-force slice, which is the F1 rule, and
/// each was checked against the later slice the 2026-11-27 row runs under
/// (MST 286217, efYd 20261127, Act No. 21690):
///
/// * Article 11 — rendered text **byte-identical** in both. (The per-article
///   enforcement date moves 20251230 → 20261127 while the article does not;
///   see `statutory_instruments_retrieved_on`.)
/// * Article 64 — **amended** by Act No. 21690, in force 2026-11-27: Article
///   91-2 and "limitation period for imposing premiums, etc." are inserted
///   into the list. Article 107 and "fraction handling … applies mutatis
///   mutandis" survive verbatim, which is the only part cited here, so the
///   fragment quoted below is present in both slices.
#[must_use]
pub const fn long_term_care_fraction_instrument() -> Instrument {
    Instrument {
        name_ko: "노인장기요양보험법",
        article_ko: "제64조(시효 등에 관한 준용) 「「국민건강보험법」 … 제107조, 제111조 및 제112조는 … 단수처리 등에 관하여 준용한다. 이 경우 \"보험료\"를 \"장기요양보험료\"로 … 본다」 → 국민건강보험법 제107조 → 국고금관리법 제47조제1항 (10원 미만의 단수는 계산하지 아니한다)",
        promulgation_ko: "법률 제21257호",
        enforced_on: date!(2025 - 12 - 30),
        url: "https://www.law.go.kr/법령/노인장기요양보험법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

/// The 50/50 half of the same bridge — Article 11, a different mutatis mutandis
/// article from the fraction one above, and the reason "Article 107 applied
/// mutatis mutandis" cannot be made to carry both.
#[must_use]
pub const fn long_term_care_half_share_instrument() -> Instrument {
    Instrument {
        name_ko: "노인장기요양보험법",
        article_ko: "제11조(장기요양보험가입 자격 등에 관한 준용) 「「국민건강보험법」 제5조, 제6조, 제8조부터 제11조까지, 제69조제1항부터 제3항까지, 제76조부터 제86조까지, 제109조제1항부터 제9항까지 및 제110조는 장기요양보험가입자ㆍ피부양자의 자격취득ㆍ상실, 장기요양보험료 및 그 밖의 이 법에 따른 징수금(이하 \"장기요양보험료등\"이라 한다)의 납부ㆍ징수 및 결손처분 등에 관하여 이를 준용한다」 → 국민건강보험법 제76조제1항 (직장가입자와 사업주가 각각 보험료액의 100분의 50씩 부담한다)",
        promulgation_ko: "법률 제21257호",
        enforced_on: date!(2025 - 12 - 30),
        url: "https://www.law.go.kr/법령/노인장기요양보험법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

#[must_use]
pub fn national_pension_base_limits() -> Vec<MonthlyBaseLimit> {
    vec![
        MonthlyBaseLimit {
            period: EffectivePeriod::new(date!(2025 - 07 - 01), Some(date!(2026 - 07 - 01))),
            minimum_won: 400_000,
            maximum_won: 6_370_000,
            instrument: Instrument {
                name_ko: "국민연금 기준소득월액 하한액과 상한액",
                article_ko: "가. 하한액 400천원 / 나. 상한액 6,370천원 · 적용기간 2025년도 7월분부터 2026년도 6월분까지",
                promulgation_ko: "보건복지부고시 제2025-24호",
                enforced_on: date!(2025 - 07 - 01),
                url: "https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000254486",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        },
        MonthlyBaseLimit {
            period: EffectivePeriod::new(date!(2026 - 07 - 01), Some(date!(2027 - 07 - 01))),
            minimum_won: 410_000,
            maximum_won: 6_590_000,
            instrument: Instrument {
                name_ko: "국민연금 기준소득월액 하한액과 상한액",
                article_ko: "가. 하한액 410천원 / 나. 상한액 6,590천원 · 적용기간 2026년도 7월분부터 2027년도 6월분까지",
                promulgation_ko: "보건복지부고시 제2026-31호 (발령 2026. 2. 2.)",
                enforced_on: date!(2026 - 07 - 01),
                url: "https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000274228",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        },
    ]
}

/// Special collection (withholding) of local income tax — served on **every**
/// draft, so anchored at the earliest slice in force on the dates it is served.
///
/// The previous round moved this to the 2026-07-01 enforcement slice and
/// recorded the move as a correction. It was the same wrong-slice defect the
/// round was closing: MST 282559 (statute ID 001649, promulgation number 21308)
/// serves four enforcement-date slices — 20260101, 20260424, 20260701,
/// 20270101 — and Article 103-13 is **byte-identical** across all four.
/// `local_income_tax_instrument` is returned unconditionally by
/// `build_statutory_insurance_draft`, so a 2026-07-01 anchor post-dated every
/// pay date from January to June. Reverted to 20260101.
///
/// # Reproducing the byte-identity digest
///
/// An earlier revision recorded the digest with no normalization beside it,
/// which made it unfalsifiable: a reviewer who tried four other readings of
/// "sha256 of the article unit" reproduced none of them and could not tell a
/// wrong number from a wrong method. The method is the evidence, so it is
/// written out here, and this is the only copy of it in the tree. The XML
/// element names are the source's own (Korean) tag names, quoted exactly.
///
/// 1. `lawService.do?target=eflaw&MST=282559&efYd=<slice>&type=XML`.
/// 2. Select the article-unit element `<조문단위>` whose article number
///    `조문번호` is 103, branch number `조문가지번호` is 13 and article flag
///    `조문여부` is `조문`, and take its **inner** content — the
///    `<조문단위>`/`</조문단위>` tags themselves excluded.
/// 3. Delete every per-article enforcement date element
///    `<조문시행일자>…</조문시행일자>`, tags and content. Change nothing else: no
///    trimming, no whitespace or newline normalization.
/// 4. sha256 over the UTF-8 bytes.
///
/// Yields `c1cb99797adb21bbb4eddb3b42808c8c291611226ca15173c1f5e6731f8fc8a1` at
/// all four slices. Two near misses, recorded so the next mismatch is diagnosed
/// instead of re-measured: keeping the `<조문단위>` tags gives `cece5eff…`
/// (also stable across the four), and trimming the inner content gives
/// `f7f21af8…`.
///
/// Neither round-2 guard could see it: the Local Tax Act has no
/// `payroll_statutory_rates` row, so `CHECK (effective_from >= enforced_on)`
/// has nothing to check, and
/// `no_rate_row_is_in_force_before_the_instrument_that_sets_it` walks the rate
/// table. `no_instrument_the_draft_emits_post_dates_the_pay_date_it_is_emitted_on`
/// is the one that can — it reads what the engine actually returns.
#[must_use]
pub const fn local_income_tax_instrument() -> Instrument {
    Instrument {
        name_ko: "지방세법",
        article_ko: "제103조의13제1항 「… 원천징수하는 소득세 … 의 100분의 10에 해당하는 금액을 소득세 원천징수와 동시에 개인지방소득세로 특별징수하여야 한다」",
        promulgation_ko: "법률 제21308호",
        enforced_on: date!(2026 - 01 - 01),
        url: "https://www.law.go.kr/법령/지방세법",
        retrieved_on: statutory_instruments_retrieved_on(),
    }
}

pub fn contribution_rate_on(
    code: ContributionCode,
    day: Date,
) -> Result<StatutoryRate, KernelError> {
    statutory_contribution_rates()
        .into_iter()
        .find(|rate| rate.code == code && rate.period.contains(day))
        .ok_or_else(|| KernelError::validation(format!("missing payroll rate {code:?} for {day}")))
}

/// Standard monthly income from the declared monthly income — National Pension
/// Act Enforcement Decree Article 5.
///
/// Read in force on 2026-08-01 from **`target=eflaw`** — (statute ID 002833,
/// MST 272577, efYd 2026-01-01), Presidential Decree No. 35602. The pinned
/// `efYd` is the anchor; the response's per-article enforcement date restates
/// it and is not a second observation. The earlier record said `target=law`
/// and in force 2025-07-01; that endpoint returns the latest **promulgated**
/// text, which is how a not-yet-effective rounding clause reached a record in
/// this crate once already. Re-read under eflaw the text is identical but the
/// anchor is not: the article moved to a 2026-01-01 slice.
///
/// The two paragraphs this function implements, verbatim (in translation):
///
/// * Paragraph 1 "The standard monthly income under Article 3(1) item 5 of the
///   Act shall be, within the range of the lower limit and upper limit in the
///   following items, … the amount obtained by **discarding any amount below
///   1,000 won** from the declared monthly income"
/// * Paragraph 5 "Where the monthly income declared by the employer or the
///   subscriber is … less than the publicly notified lower limit, that lower
///   limit, and where it is … more than the upper limit, that upper limit,
///   shall be the standard monthly income"
///
/// # The article that decides the order
///
/// **Paragraph 5.** The band comparison is made on the declared **monthly
/// income** — the figure as declared, before any truncation — and when it falls
/// outside the band the answer is the public-notice bound *itself*, not a
/// truncated bound. Truncation (paragraph 1) therefore governs only inside the
/// band. That is written here as the statute's own two steps rather than as a
/// composed clamp/truncate pair, because either composition order merely
/// *happens* to agree today: paragraph 1 items 1 and 2 both end "in this case,
/// amounts below 10,000 won are rounded", so every bound is a 10,000-won —
/// hence a 1,000-won — multiple, and on such bounds truncate-then-clamp and
/// clamp-then-truncate are identical.
/// `the_truncate_clamp_order_is_unobservable_only_because_every_band_bound_is_a_10_000_multiple`
/// pins that and fails the day a public notice breaks it.
fn national_pension_standard_income(declared_won: i64, limit: MonthlyBaseLimit) -> i64 {
    if declared_won < limit.minimum_won {
        limit.minimum_won
    } else if declared_won > limit.maximum_won {
        limit.maximum_won
    } else {
        declared_won - declared_won % 1_000
    }
}

pub fn build_employee_payroll_draft(input: PayrollDraftInput) -> Result<PayrollDraft, KernelError> {
    if input.monthly_remuneration_won < 0 {
        return Err(KernelError::validation(
            "monthly remuneration must be non-negative",
        ));
    }
    let tax_row = input.nts_tax_row.ok_or_else(|| {
        KernelError::validation(
            "NTS withholding tax table row is required; payroll must not estimate income tax",
        )
    })?;
    if tax_row.monthly_income_tax_won < 0 || tax_row.local_income_tax_won < 0 {
        return Err(KernelError::validation(
            "NTS tax row amounts must be non-negative",
        ));
    }

    let lines = employee_deduction_lines(
        input.pay_date,
        input.pay_date,
        input.monthly_remuneration_won,
        input.pension_standard_monthly_income_won,
        tax_row.monthly_income_tax_won,
        tax_row.local_income_tax_won,
        tax_row.source.url,
    )?;
    let (total_employee_deductions_won, net_pay_won) =
        deduction_totals(&lines, input.monthly_remuneration_won)?;

    Ok(PayrollDraft {
        pay_date: input.pay_date,
        gross_wage_won: input.monthly_remuneration_won,
        taxable_income_tax_table_version: tax_row.table_version,
        lines,
        total_employee_deductions_won,
        net_pay_won,
    })
}

/// An NTS simplified withholding tax table row whose figures were materialized from a verified
/// imported source ledger row (`data_import_rows.canonical_row`), so its table
/// version is a runtime string — unlike [`NtsWithholdingTaxRow`], whose
/// `&'static` fields exist for in-crate verified constants. The amounts are
/// still verbatim source figures: this type never carries an estimate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedNtsTaxRow {
    pub table_version: String,
    pub monthly_income_tax_won: i64,
    pub local_income_tax_won: i64,
}

// ─────────────────────────────────────────────────────────────────────────────
// The four social insurances pipeline.
//
// ORDERED, not merely sequential: long-term care's basis is the computed health
// insurance premium amount (Long-Term Care Insurance Act Article 9(1)), so
// National Health Insurance must be resolved first. That dependency is an
// accumulator the pipeline reads, and an unresolved one is a loud computation
// error — never a silent zero.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatutoryInsuranceInput {
    pub pay_date: Date,
    /// Monthly remuneration.
    pub monthly_remuneration_won: i64,
    /// Standard monthly income when it differs from monthly remuneration;
    /// clamped by the public-notice band either way.
    pub pension_standard_monthly_income_won: Option<i64>,
    /// Monthly prescribed working hours, exact — the minimum-wage comparator's
    /// denominator. `None` means the comparison cannot be made and is reported
    /// as such, never as a pass.
    pub monthly_standard_hours: Option<StandardHours>,
}

/// One computed deduction component, carrying its own basis, rate and
/// instrument so the payslip is self-describing under Labor Standards Act
/// Article 42's 3-year recomputability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatutoryComponent {
    pub code: ContributionCode,
    pub label_ko: &'static str,
    pub basis: ContributionBasis,
    /// `None` for industrial accident insurance alone: its per-industry rate and
    /// the basis that rate applies to are set per employer by an un-ingested
    /// annexed form, so this engine computes neither. A `0` here would be a
    /// claim about a figure nobody read.
    pub basis_won: Option<i64>,
    /// `None` with `basis_won`, and for the same reason — see above.
    pub rate_num: Option<i64>,
    pub rate_den: Option<i64>,
    pub total_won: Option<i64>,
    pub employee_won: Option<i64>,
    /// The employer's half: the total less the employee's truncated half.
    /// `None` unless the premium is split 50/50.
    pub employer_won: Option<i64>,
    /// `true` for industrial accident insurance: the absence of an employee
    /// line is STATED, not silent.
    pub employer_only: bool,
    /// The unresolved question id that withheld this amount, if any.
    pub blocked_by: Option<&'static str>,
    pub total_rounding_unit: &'static str,
    pub employee_rounding_unit: &'static str,
    pub instrument: Instrument,
    pub share_instrument: Option<Instrument>,
    pub provenance: &'static str,
    /// A provisional rate or band went into this amount, including long-term
    /// care's health-premium basis.
    pub provisional: bool,
}

/// A deduction the engine refuses to compute, naming the instrument that would
/// supply it. Never a zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotComputed {
    pub code: DeductionCode,
    pub label_ko: &'static str,
    pub reason_ko: &'static str,
    pub instrument: Instrument,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatutoryInsuranceDraft {
    pub pay_date: Date,
    pub gross_won: i64,
    pub components: Vec<StatutoryComponent>,
    pub not_computed: Vec<NotComputed>,
    pub minimum_wage: MinimumWageCheck,
    /// `None` when any employee component is blocked.
    pub total_employee_insurance_won: Option<i64>,
    pub remainder_after_insurance_won: Option<i64>,
    /// Always false while withholding is not computed. A draft that cannot
    /// state the net pay amount is not a payslip.
    pub issuable: bool,
    pub blockers: Vec<String>,
}

const PIPELINE_ORDER: [(ContributionCode, &str); 5] = [
    (ContributionCode::NationalPension, "국민연금"),
    (ContributionCode::HealthInsurance, "건강보험"),
    (ContributionCode::LongTermCare, "장기요양보험"),
    (ContributionCode::EmploymentUnemployment, "고용보험"),
    (ContributionCode::IndustrialAccident, "산업재해보상보험"),
];

/// The four social insurances half of a payslip, to the won, every figure
/// carrying its instrument. Withholding is refused, not approximated.
pub fn build_statutory_insurance_draft(
    input: &StatutoryInsuranceInput,
) -> Result<StatutoryInsuranceDraft, KernelError> {
    build_statutory_insurance_draft_for_assessment(input, input.pay_date)
}

pub fn build_statutory_insurance_draft_for_assessment(
    input: &StatutoryInsuranceInput,
    assessment_date: Date,
) -> Result<StatutoryInsuranceDraft, KernelError> {
    if input.monthly_remuneration_won < 0 {
        return Err(KernelError::validation(
            "monthly remuneration must be non-negative",
        ));
    }
    if let Some(hours) = input.monthly_standard_hours
        && (hours.numerator <= 0 || hours.denominator <= 0)
    {
        return Err(KernelError::validation(
            "monthly standard hours must be positive when supplied",
        ));
    }

    let mut components: Vec<StatutoryComponent> = Vec::with_capacity(PIPELINE_ORDER.len());
    let mut blockers: Vec<String> = Vec::new();
    // The accumulator the ordering exists for.
    let mut health_total_won: Option<i64> = None;
    let mut health_provisional = false;

    for (code, label_ko) in PIPELINE_ORDER {
        let rate_date = match code {
            ContributionCode::EmploymentUnemployment | ContributionCode::IndustrialAccident => {
                input.pay_date
            }
            ContributionCode::NationalPension
            | ContributionCode::HealthInsurance
            | ContributionCode::LongTermCare => assessment_date,
        };
        let rate = contribution_rate_on(code, rate_date)?;
        // Industrial accident insurance's per-industry rate lives in the
        // annexed form of Ministry of Employment and Labor Public Notice No.
        // 2025-91, which is NOT ingested. The employee rate is a true 0
        // (Insurance Premium Collection Act Article 13(5) sets the industrial
        // accident insurance premium as an employer charge and no paragraph
        // charges the worker), but the EMPLOYER figures — the rate, the basis
        // it applies to, and the premium — are unknown, not zero. Emitting 0
        // for any of them would publish "industrial accident insurance costs
        // nothing", the silently-zero failure this engine refuses.
        // `employee_won` stays None via `ShareRule::EmployerOnly`.
        let basis_won = match rate.basis {
            ContributionBasis::MonthlyStandardIncome => Some(national_pension_standard_income(
                input
                    .pension_standard_monthly_income_won
                    .unwrap_or(input.monthly_remuneration_won),
                national_pension_limit_on(assessment_date)?,
            )),
            ContributionBasis::MonthlyRemuneration => Some(input.monthly_remuneration_won),
            // FAIL LOUD. If National Health Insurance has not been resolved by
            // the time long-term care is reached, the pipeline order is broken;
            // producing 0 here would under-deduct every payslip silently.
            ContributionBasis::HealthInsurancePremium => Some(health_total_won.ok_or_else(|| {
                KernelError::internal(
                    "장기요양보험료의 산정기초는 건강보험료액(노인장기요양보험법 제9조제1항)이다: \
                     건강보험 구성요소가 먼저 산정되어야 한다",
                )
            })?),
            ContributionBasis::IndustryTariff => None,
        };

        let mut component =
            statutory_component::statutory_component(rate_date, rate, label_ko, basis_won)?;
        if code == ContributionCode::HealthInsurance {
            health_total_won = component.total_won;
            health_provisional = component.provisional;
        }
        if rate.basis == ContributionBasis::HealthInsurancePremium {
            component.provisional |= health_provisional;
        }
        if let Some(question_id) = component.blocked_by {
            blockers.push(format!("{label_ko}: 산정 보류 {question_id}"));
        }
        components.push(component);
    }

    let total_employee_insurance_won = components
        .iter()
        .filter(|component| !component.employer_only)
        .try_fold(0_i64, |total, component| {
            component
                .employee_won
                .and_then(|amount| total.checked_add(amount))
        });
    let remainder_after_insurance_won = total_employee_insurance_won
        .and_then(|total| input.monthly_remuneration_won.checked_sub(total));

    let minimum_wage = check_minimum_wage(
        input.monthly_remuneration_won,
        input.monthly_standard_hours,
        assessment_date,
    )?;
    if let Some(code) = minimum_wage.blocker_code() {
        blockers.push(code.to_owned());
    }

    let not_computed = vec![
        NotComputed {
            code: DeductionCode::IncomeTax,
            label_ko: "근로소득세",
            reason_ko: "계약 기본급만으로 원천징수 세액을 산출할 수 없다. 급여 실행에 해당 월급여와 근로자의 간이세액표 신고 자료 또는 검증된 세액을 입력한다.",
            instrument: withholding_table_instrument_on(input.pay_date)?,
        },
        NotComputed {
            code: DeductionCode::LocalIncomeTax,
            label_ko: "지방소득세",
            reason_ko: "원천징수 소득세의 100분의 10이므로, 소득세가 없으면 산출할 수 없다",
            instrument: local_income_tax_instrument(),
        },
    ];
    blockers.push("WITHHOLDING_NOT_COMPUTED".to_owned());

    Ok(StatutoryInsuranceDraft {
        pay_date: input.pay_date,
        gross_won: input.monthly_remuneration_won,
        components,
        not_computed,
        minimum_wage,
        total_employee_insurance_won,
        remainder_after_insurance_won,
        // Withholding is always absent in this slice, so this is always false.
        // It is computed rather than hard-coded so that adding the Annex flips
        // it without a second edit here.
        issuable: blockers.is_empty(),
        blockers,
    })
}

/// The six employee-side deduction lines: the four social insurances pipeline
/// above + the two income-tax lines verbatim from a verified NTS row (never estimated).
///
/// This is the ONLY arithmetic path. `calculate_run_in_tx` reaches it through
/// [`build_line_calculation`], so the run path and the payslip-draft route
/// cannot disagree about a won.
fn employee_deduction_lines(
    pay_date: Date,
    assessment_date: Date,
    monthly_remuneration_won: i64,
    pension_standard_monthly_income_won: Option<i64>,
    monthly_income_tax_won: i64,
    local_income_tax_won: i64,
    tax_source_url: &'static str,
) -> Result<Vec<DeductionLine>, KernelError> {
    let draft = build_statutory_insurance_draft_for_assessment(
        &StatutoryInsuranceInput {
            pay_date,
            monthly_remuneration_won,
            pension_standard_monthly_income_won,
            monthly_standard_hours: None,
        },
        assessment_date,
    )?;

    let mut lines = Vec::with_capacity(6);
    for component in &draft.components {
        if component.employer_only {
            continue;
        }
        let amount_won = component.employee_won.ok_or_else(|| {
            KernelError::validation(format!(
                "{}: 미해결 반올림 쟁점 {}으로 금액을 산출할 수 없다",
                component.label_ko,
                component.blocked_by.unwrap_or("UNKNOWN"),
            ))
        })?;
        lines.push(DeductionLine {
            code: deduction_code_for(component.code)?,
            label_ko: component.label_ko,
            amount_won,
            source_url: component.instrument.url,
            provisional: component.provisional,
        });
    }

    lines.push(deduction(
        DeductionCode::IncomeTax,
        "근로소득세",
        monthly_income_tax_won,
        tax_source_url,
    ));
    lines.push(deduction(
        DeductionCode::LocalIncomeTax,
        "지방소득세",
        local_income_tax_won,
        tax_source_url,
    ));
    Ok(lines)
}

fn deduction_code_for(code: ContributionCode) -> Result<DeductionCode, KernelError> {
    match code {
        ContributionCode::NationalPension => Ok(DeductionCode::NationalPension),
        ContributionCode::HealthInsurance => Ok(DeductionCode::HealthInsurance),
        ContributionCode::LongTermCare => Ok(DeductionCode::LongTermCare),
        ContributionCode::EmploymentUnemployment => Ok(DeductionCode::EmploymentInsurance),
        ContributionCode::IndustrialAccident => Err(KernelError::conflict(
            "산재보험은 근로자 공제 항목이 아니다",
        )),
    }
}

fn deduction_totals(lines: &[DeductionLine], gross_won: i64) -> Result<(i64, i64), KernelError> {
    let total = lines
        .iter()
        .map(|line| line.amount_won)
        .try_fold(0_i64, |total, amount| {
            total
                .checked_add(amount)
                .ok_or_else(|| KernelError::validation("deduction total overflow"))
        })?;
    if total > gross_won {
        return Err(KernelError::validation("deductions exceed gross wage"));
    }
    Ok((total, gross_won - total))
}

/// `None` is a statutory service exclusion, decided before requesting wage sources.
pub fn build_severance_pay_draft(
    input: SeverancePayInput,
    minimum_service_years: i32,
) -> Result<Option<SeverancePayDraft>, KernelError> {
    if input.exit_date < input.hire_date {
        return Err(KernelError::validation(
            "exit date must be on or after hire date",
        ));
    }
    if !severance_window::completes_service_years(
        input.service_start_date,
        input.exit_date,
        minimum_service_years,
    )? {
        return Ok(None);
    }
    if input.average_wage_period_end < input.average_wage_period_start {
        return Err(KernelError::validation(
            "average wage period end must be on or after start",
        ));
    }
    if input.average_wage_period_end > input.exit_date {
        return Err(KernelError::validation(
            "average wage period must not end after the exit date",
        ));
    }
    if input.average_wage_calendar_days <= 0 {
        return Err(KernelError::validation(
            "average wage calendar days must be positive",
        ));
    }
    if input.average_wage_total_won <= 0 {
        return Err(KernelError::validation(
            "average wage total must be positive",
        ));
    }
    // FAIL LOUD: the ordinary-wage floor cannot be applied without the ordinary
    // wage. Reject rather than silently compute severance from the average wage
    // alone, which under-pays the absence→exit population this feature targets.
    let ordinary = input.ordinary_daily_wage;
    if ordinary.num <= 0 || ordinary.den <= 0 {
        return Err(KernelError::validation(
            "ordinary daily wage (통상임금) is required and must be positive; severance must never fall back to the average-wage-only figure",
        ));
    }

    let service_days = i64::from(
        input
            .exit_date
            .to_julian_day()
            .saturating_sub(input.hire_date.to_julian_day())
            + 1,
    );
    let overflow = || KernelError::validation("severance calculation overflow");
    let average = WonRatio {
        num: i128::from(input.average_wage_total_won),
        den: i128::from(input.average_wage_calendar_days),
    };
    // Ordinary-wage floor (Labor Standards Act Enforcement Decree Article 2(2)):
    // the HIGHER daily wage governs, decided by cross-multiplying both exact
    // ratios so neither is rounded first.
    let ordinary_governs = ordinary.num.checked_mul(average.den).ok_or_else(overflow)?
        > average.num.checked_mul(ordinary.den).ok_or_else(overflow)?;
    let governing = if ordinary_governs { ordinary } else { average };
    // The daily figures are proof and display only, floored; the amounts below
    // multiply the exact ratio and round up once to the whole won.
    let average_daily_wage_milliwon = average.times_floor(1_000).ok_or_else(overflow)?;
    let statutory_daily_wage_milliwon = governing.times_floor(1_000).ok_or_else(overflow)?;
    let statutory_30_day_wage_won = governing.times_ceil(30).ok_or_else(overflow)?;
    let severance_pay_won = WonRatio {
        num: governing.num,
        den: governing.den.checked_mul(365).ok_or_else(overflow)?,
    }
    .times_ceil(i128::from(service_days) * 30)
    .ok_or_else(overflow)?;

    Ok(Some(SeverancePayDraft {
        hire_date: input.hire_date,
        exit_date: input.exit_date,
        service_days,
        average_wage_period_start: input.average_wage_period_start,
        average_wage_period_end: input.average_wage_period_end,
        average_wage_calendar_days: input.average_wage_calendar_days,
        average_wage_total_won: input.average_wage_total_won,
        average_daily_wage_milliwon,
        ordinary_daily_wage_won: ordinary.times_floor(1).ok_or_else(overflow)?,
        statutory_daily_wage_milliwon,
        statutory_30_day_wage_won,
        severance_pay_won,
        source: moel_retirement_pay_source(),
    }))
}

pub fn validate_release_gate(input: &PayrollReleaseGateInput) -> Result<(), KernelError> {
    if input.rate_table_version.trim().is_empty() {
        return Err(KernelError::validation(
            "payroll rate table version is required",
        ));
    }
    if input.official_source_urls.is_empty() {
        return Err(KernelError::validation(
            "at least one official source URL is required",
        ));
    }
    if input.golden_cases.is_empty() {
        return Err(KernelError::validation(
            "at least one payroll golden case is required",
        ));
    }
    if let Some(case) = input
        .golden_cases
        .iter()
        .find(|case| case.rate_table_version != input.rate_table_version)
    {
        return Err(KernelError::validation(format!(
            "golden case {} uses mismatched rate table version",
            case.case_id
        )));
    }
    if let Some(case) = input
        .golden_cases
        .iter()
        .find(|case| !case.professionally_validated)
    {
        return Err(KernelError::validation(format!(
            "golden case {} lacks professional validation",
            case.case_id
        )));
    }
    let validation = input.professional_validation.as_ref().ok_or_else(|| {
        KernelError::validation("노무사/세무사 professional validation is required")
    })?;
    if validation.artifact_sha256.len() != 64
        || !validation
            .artifact_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(KernelError::validation(
            "professional validation artifact_sha256 must be a 64-character hex digest",
        ));
    }
    if validation.reviewer_reference.trim().is_empty() {
        return Err(KernelError::validation(
            "professional validation reviewer reference is required",
        ));
    }
    // The golden case is RE-EXECUTED, not merely stored: until this loop
    // existed the professionals' signed figure was compared to nothing, so a
    // golden case could not fail. LAST on purpose — every check above returns
    // on its first failure, so running the arithmetic earlier would surface a
    // mismatch message in place of the specific pre-existing condition that
    // actually regressed.
    //
    // Strictly stricter, and it admits a THIRD failure class to the gate:
    // `build_line_calculation`'s own refusals (blank tax table_version,
    // negative amounts, a pay_date outside the in-crate rate windows) now fail
    // the GATE, not just line calculation. That is deliberate — a case whose
    // declared inputs the kernel cannot execute is not a case that passed.
    for case in &input.golden_cases {
        // .clone() is mandatory: build_line_calculation takes its input by
        // value and moves tax_row.table_version, while this function only
        // borrows &PayrollReleaseGateInput.
        let assessment = case.assessment_date.unwrap_or(case.inputs.pay_date);
        let computed = build_line_calculation_for_assessment(case.inputs.clone(), assessment)
            .map_err(|err| {
                KernelError::validation(format!(
                    "golden case {} could not be recomputed: {}",
                    case.case_id, err.message
                ))
            })?;
        if computed.total_employee_deductions_won != case.expected_total_employee_deductions_won {
            return Err(KernelError::validation(format!(
                "golden case {} expects total employee deductions {} but the payroll kernel computed {}",
                case.case_id,
                case.expected_total_employee_deductions_won,
                computed.total_employee_deductions_won
            )));
        }
    }
    Ok(())
}

fn checked_mul_i128(left: i64, right: i64) -> Result<i128, KernelError> {
    i128::from(left)
        .checked_mul(i128::from(right))
        .ok_or_else(|| KernelError::validation("payroll amount multiplication overflow"))
}

fn checked_i128_to_i64(amount: i128) -> Result<i64, KernelError> {
    i64::try_from(amount).map_err(|_| KernelError::validation("payroll amount overflow"))
}

fn deduction(
    code: DeductionCode,
    label_ko: &'static str,
    amount_won: i64,
    source_url: &'static str,
) -> DeductionLine {
    DeductionLine {
        code,
        label_ko,
        amount_won,
        source_url,
        // Income tax lines come from the Annex in force, never from a provisional row.
        provisional: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed_june_prerequisites() -> PayrollClosePrerequisites {
        PayrollClosePrerequisites {
            period_start: date!(2026 - 06 - 01),
            period_end: date!(2026 - 06 - 30),
            org_month_close_present: true,
            active_exact_payroll_lock_present: true,
            unresolved_attendance_exception_count: 0,
        }
    }

    // These two tests pin the FSM's own refusals. They are named for the
    // function, not for the system, because `transition_payroll_run` has no
    // production caller — see its doc comment. A name like
    // `calculation_is_blocked_without_...` asserted a system property this
    // repository does not have, and would have become a CI-endorsed falsehood
    // the moment this target was wired into a workflow.
    #[test]
    fn fsm_refuses_calculate_command_unconditionally() {
        let error = transition_payroll_run(
            PayrollRunStatus::Staged,
            PayrollRunCommand::Calculate,
            closed_june_prerequisites(),
        )
        .unwrap_err();

        assert_eq!(error.kind, console_kernel_core::ErrorKind::Conflict);
        assert!(
            error
                .message
                .contains("immutable validated release-gate evidence")
        );
    }

    // The refusal message names step-up, audit evidence and an immutable
    // artifact. None of those three is implemented on the production issuance
    // path — this asserts the STRING, which is why the name says so.
    #[test]
    fn fsm_refuses_mark_issued_command_citing_unimplemented_controls() {
        let error = transition_payroll_run(
            PayrollRunStatus::Approved,
            PayrollRunCommand::MarkIssued,
            closed_june_prerequisites(),
        )
        .unwrap_err();

        assert_eq!(error.kind, console_kernel_core::ErrorKind::Conflict);
        assert!(error.message.contains("step-up authorization"));
        assert!(error.message.contains("audit evidence"));
        assert!(error.message.contains("immutable issuance artifact"));
    }

    #[test]
    fn approval_requires_exact_closed_month_and_is_idempotent_after_persistence() {
        let prerequisites = closed_june_prerequisites();
        let approved = transition_payroll_run(
            PayrollRunStatus::ReadyForReview,
            PayrollRunCommand::Approve {
                approver_is_creator: false,
            },
            prerequisites,
        )
        .unwrap();
        assert_eq!(approved.status, PayrollRunStatus::Approved);
        assert!(!approved.idempotent);

        let retry = transition_payroll_run(
            PayrollRunStatus::Approved,
            PayrollRunCommand::Approve {
                approver_is_creator: false,
            },
            PayrollClosePrerequisites {
                org_month_close_present: false,
                ..prerequisites
            },
        )
        .unwrap();
        assert!(retry.idempotent);
    }

    #[test]
    fn approval_fails_closed_on_missing_close_lock_or_exception() {
        let prerequisites = closed_june_prerequisites();
        for missing in [
            PayrollClosePrerequisites {
                org_month_close_present: false,
                ..prerequisites
            },
            PayrollClosePrerequisites {
                active_exact_payroll_lock_present: false,
                ..prerequisites
            },
            PayrollClosePrerequisites {
                unresolved_attendance_exception_count: 1,
                ..prerequisites
            },
            PayrollClosePrerequisites {
                period_start: date!(2026 - 06 - 02),
                ..prerequisites
            },
        ] {
            assert!(
                transition_payroll_run(
                    PayrollRunStatus::ReadyForReview,
                    PayrollRunCommand::Approve {
                        approver_is_creator: false,
                    },
                    missing,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn approval_rejects_creator_self_approval() {
        let error = transition_payroll_run(
            PayrollRunStatus::ReadyForReview,
            PayrollRunCommand::Approve {
                approver_is_creator: true,
            },
            closed_june_prerequisites(),
        )
        .unwrap_err();
        assert_eq!(error.kind, console_kernel_core::ErrorKind::Forbidden);
    }

    /// The declared kernel inputs behind the 373,302 figure every golden-case
    /// fixture in this crate already stores. Pinned green independently by
    /// `builds_employee_deduction_draft_from_effective_rates_and_supplied_nts_row`.
    fn golden_case_inputs() -> LineCalculationInput {
        LineCalculationInput {
            pay_date: date!(2026 - 06 - 27),
            gross_won: 3_000_000,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-간이세액표-fixture-row-v1".to_owned(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        }
    }

    fn fixture_tax_row() -> NtsWithholdingTaxRow {
        NtsWithholdingTaxRow {
            table_version: "NTS-간이세액표-fixture-row-v1",
            monthly_income_tax_won: 74_350,
            local_income_tax_won: 7_430,
            source: nts_source(),
        }
    }

    #[test]
    fn selects_2026_rates_and_effective_dated_pension_limits() {
        let june_limit = national_pension_limit_on(date!(2026 - 06 - 27)).unwrap();
        assert_eq!(june_limit.minimum_won, 400_000);
        assert_eq!(june_limit.maximum_won, 6_370_000);

        let july_limit = national_pension_limit_on(date!(2026 - 07 - 01)).unwrap();
        assert_eq!(july_limit.minimum_won, 410_000);
        assert_eq!(july_limit.maximum_won, 6_590_000);

        let pension =
            contribution_rate_on(ContributionCode::NationalPension, date!(2026 - 06 - 27)).unwrap();
        assert_eq!((pension.rate_num, pension.rate_den), (475, 10_000));
        assert_eq!(pension.employee_share, ShareRule::WholeOfRate);
        assert_eq!(pension.instrument.promulgation_ko, "법률 제20903호");

        let minimum_wage = minimum_wage_on(date!(2026 - 06 - 27)).unwrap();
        assert_eq!(minimum_wage.hourly_won, 10_320);
        assert_eq!(minimum_wage.monthly_209h_won, 2_156_880);
    }

    #[test]
    fn refuses_to_estimate_income_tax_without_an_nts_table_row() {
        let result = build_employee_payroll_draft(PayrollDraftInput {
            pay_date: date!(2026 - 06 - 27),
            monthly_remuneration_won: 3_000_000,
            pension_standard_monthly_income_won: None,
            nts_tax_row: None,
        });

        assert!(result.is_err());
        assert!(format!("{:?}", result.err().unwrap()).contains("NTS withholding tax table row"));
    }

    #[test]
    fn builds_employee_deduction_draft_from_effective_rates_and_supplied_nts_row() {
        let draft = build_employee_payroll_draft(PayrollDraftInput {
            pay_date: date!(2026 - 06 - 27),
            monthly_remuneration_won: 3_000_000,
            pension_standard_monthly_income_won: None,
            nts_tax_row: Some(fixture_tax_row()),
        })
        .unwrap();

        assert_eq!(line_amount(&draft, DeductionCode::NationalPension), 142_500);
        assert_eq!(line_amount(&draft, DeductionCode::HealthInsurance), 107_850);
        assert_eq!(line_amount(&draft, DeductionCode::LongTermCare), 14_170);
        assert_eq!(
            line_amount(&draft, DeductionCode::EmploymentInsurance),
            27_000
        );
        assert_eq!(line_amount(&draft, DeductionCode::IncomeTax), 74_350);
        assert_eq!(line_amount(&draft, DeductionCode::LocalIncomeTax), 7_430);
        assert_eq!(draft.total_employee_deductions_won, 373_300);
        assert_eq!(draft.net_pay_won, 2_626_700);
        assert_eq!(
            draft.taxable_income_tax_table_version,
            "NTS-간이세액표-fixture-row-v1"
        );
    }

    #[test]
    fn line_calculation_matches_draft_builder_amounts_exactly() {
        let draft = build_employee_payroll_draft(PayrollDraftInput {
            pay_date: date!(2026 - 06 - 27),
            monthly_remuneration_won: 3_000_000,
            pension_standard_monthly_income_won: None,
            nts_tax_row: Some(fixture_tax_row()),
        })
        .unwrap();
        let calc = build_line_calculation(LineCalculationInput {
            pay_date: date!(2026 - 06 - 27),
            gross_won: 3_000_000,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-간이세액표-fixture-row-v1".to_owned(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        })
        .unwrap();

        assert_eq!(calc.lines, draft.lines);
        assert_eq!(
            calc.total_employee_deductions_won,
            draft.total_employee_deductions_won
        );
        assert_eq!(calc.net_won, draft.net_pay_won);
        assert_eq!(calc.tax_table_version, "NTS-간이세액표-fixture-row-v1");
    }

    /// No statute sets a unit for the employment insurance employee share (the collection act
    /// and its decree have no fraction article), so the default policy applies: floor to the whole won.
    /// 3,333,333 × 9 / 1,000 = 29,999.997 is withheld as 29,999, never rounded to 30,000.
    #[test]
    fn the_employment_insurance_share_floors_below_one_won_by_default_policy() {
        let calc = build_line_calculation(LineCalculationInput {
            pay_date: date!(2026 - 06 - 27),
            gross_won: 3_333_333,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-simplified-tax-fixture-row-v1".to_owned(),
                monthly_income_tax_won: 0,
                local_income_tax_won: 0,
            },
        })
        .unwrap();
        let share = calc
            .lines
            .iter()
            .find(|l| l.code == DeductionCode::EmploymentInsurance)
            .map(|l| l.amount_won);
        assert_eq!(share, Some(29_999));
    }

    #[test]
    fn line_calculation_excludes_non_taxable_meal_allowance_from_insurance_basis_and_keeps_it_in_net()
     {
        let calc = build_line_calculation(LineCalculationInput {
            pay_date: date!(2026 - 06 - 27),
            gross_won: 3_000_000,
            taxable_won: Some(2_800_000),
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-simplified-tax-fixture-row-v1".to_owned(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        })
        .unwrap();

        let amount = |code: DeductionCode| {
            calc.lines
                .iter()
                .find(|l| l.code == code)
                .map(|l| l.amount_won)
                .unwrap()
        };
        assert_eq!(calc.gross_won, 3_000_000);
        assert_eq!(amount(DeductionCode::NationalPension), 133_000);
        assert_eq!(amount(DeductionCode::HealthInsurance), 100_660);
        assert_eq!(amount(DeductionCode::LongTermCare), 13_220);
        assert_eq!(amount(DeductionCode::EmploymentInsurance), 25_200);
        assert_eq!(amount(DeductionCode::IncomeTax), 74_350);
        assert_eq!(amount(DeductionCode::LocalIncomeTax), 7_430);
        assert_eq!(calc.total_employee_deductions_won, 353_860);
        assert_eq!(calc.net_won, 2_646_140);
    }

    #[test]
    fn line_calculation_refuses_blank_table_version_and_negative_tax() {
        let base = LineCalculationInput {
            pay_date: date!(2026 - 06 - 27),
            gross_won: 3_000_000,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "  ".to_owned(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        };
        assert!(build_line_calculation(base.clone()).is_err());

        let mut negative = base.clone();
        negative.tax_row.table_version = "v1".to_owned();
        negative.tax_row.monthly_income_tax_won = -1;
        assert!(build_line_calculation(negative).is_err());

        let mut bad_taxable = base.clone();
        bad_taxable.tax_row.table_version = "v1".to_owned();
        bad_taxable.taxable_won = Some(-1);
        assert!(build_line_calculation(bad_taxable).is_err());

        let mut oversized_taxable = base;
        oversized_taxable.tax_row.table_version = "v1".to_owned();
        oversized_taxable.taxable_won = Some(3_000_001);
        assert!(build_line_calculation(oversized_taxable).is_err());
    }

    #[test]
    fn caps_national_pension_basis_by_effective_limit() {
        let draft = build_employee_payroll_draft(PayrollDraftInput {
            pay_date: date!(2026 - 07 - 01),
            monthly_remuneration_won: 10_000_000,
            pension_standard_monthly_income_won: None,
            nts_tax_row: Some(fixture_tax_row()),
        })
        .unwrap();

        // Standard monthly income upper limit 6,590,000 × 475/10,000 = 313,025
        // → Article 117 truncation → 313,020. The run path reaches the same
        // truncation as the payslip route because both go through
        // `build_statutory_insurance_draft`.
        assert_eq!(line_amount(&draft, DeductionCode::NationalPension), 313_020);
    }

    /// National Pension Act Enforcement Decree Article 5(1) — "the amount
    /// obtained by discarding any amount below 1,000 won from the declared
    /// monthly income". Without it every wage that is not already a 1,000-won
    /// multiple is over-deducted, which for an engine that claims to match a hand
    /// calculation to the won is simply a wrong figure.
    #[test]
    fn truncates_the_pension_basis_below_1_000_won_before_applying_the_rate() {
        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            monthly_remuneration_won: 3_000_999,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        })
        .unwrap();

        let pension = component(&draft, ContributionCode::NationalPension);
        // 3,000,999 → standard monthly income 3,000,000 (NOT 3,000,999).
        assert_eq!(pension.basis_won, Some(3_000_000));
        // 3,000,000 × 475/10,000 = 142,500. The untruncated basis would give
        // 142,547 — 47 won too much, every month, for this employee.
        assert_eq!(pension.employee_won, Some(142_500));
        assert_ne!(pension.employee_won, Some(3_000_999 * 475 / 10_000));

        // Monthly remuneration itself is untouched: truncation is a standard monthly
        // income rule, not a National Health Insurance one (National Health
        // Insurance keeps National Health Insurance Act Article 70's monthly
        // remuneration).
        assert_eq!(draft.gross_won, 3_000_999);
        assert_eq!(
            component(&draft, ContributionCode::HealthInsurance).basis_won,
            Some(3_000_999)
        );
    }

    /// National Pension Act Article 117 (handling of fractions) — the bridge an
    /// earlier round recorded as absent.
    ///
    /// The golden case cannot catch this: 3,000,000 × 475/10,000 = 142,500 is
    /// already a 10-won multiple, so truncation and no truncation agree there
    /// and the missing rule stayed invisible through a full review. This test is at a wage where
    /// it bites.
    #[test]
    fn national_pension_truncates_the_10_won_remainder_under_article_117() {
        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            // Already a 1,000-won multiple, so Enforcement Decree Article 5(1)
            // moves nothing and the only rule left to observe is Article 117.
            monthly_remuneration_won: 3_001_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        })
        .unwrap();

        let pension = component(&draft, ContributionCode::NationalPension);
        assert_eq!(pension.basis_won, Some(3_001_000));
        // 3,001,000 × 475/10,000 = 142,547.5 → exact amount 142,547 → truncated 142,540.
        assert_eq!(pension.employee_won, Some(142_540));
        // The figure this crate emitted while the bridge was recorded as absent.
        assert_ne!(pension.employee_won, Some(142_547));
        assert_eq!(pension.total_rounding_unit, "TRUNC_10_WON");
        assert!(
            pension.instrument.article_ko.contains("1만분의 475"),
            "the RATE instrument stays the 부칙: {}",
            pension.instrument.article_ko
        );

        // Every National Pension amount is now a 10-won multiple, at every wage
        // — the property the single wage above only samples.
        for (step, gross) in (0..12_000_000).step_by(9_973).enumerate() {
            let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date: date!(2026 - 08 - 10),
                monthly_remuneration_won: gross,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            })
            .unwrap();
            let won = component(&draft, ContributionCode::NationalPension)
                .employee_won
                .unwrap();
            // The message names the step, not the amounts: wage figures stay out of test output.
            assert_eq!(won % 10, 0, "off the 10-won grid at step {step}");
        }
    }

    /// Industrial accident insurance serves no figure this engine can ground,
    /// so it serves none at all.
    #[test]
    fn industrial_accident_emits_null_basis_and_null_rate_never_a_zero() {
        let draft = build_statutory_insurance_draft(&golden_case_input()).unwrap();
        let industrial = component(&draft, ContributionCode::IndustrialAccident);

        // The per-industry rate is in the un-ingested annexed form of Ministry
        // of Employment and Labor Public Notice No. 2025-91 and is
        // per-employer. A 0 would read as "industrial accident insurance costs nothing".
        assert_eq!(industrial.basis_won, None);
        assert_eq!(industrial.rate_num, None);
        assert_eq!(industrial.rate_den, None);
        assert_eq!(industrial.total_won, None);
        // The employee side is a REAL absence, not an unknown: Insurance
        // Premium Collection Act Article 13(5) charges the employer and no
        // paragraph charges the worker. That distinction is what `employer_only` carries.
        assert_eq!(industrial.employee_won, None);
        assert!(industrial.employer_only);
        // And no other component was quietly nulled along with it.
        for code in [
            ContributionCode::NationalPension,
            ContributionCode::HealthInsurance,
            ContributionCode::LongTermCare,
            ContributionCode::EmploymentUnemployment,
        ] {
            let other = component(&draft, code);
            assert!(other.basis_won.is_some(), "{code:?} basis");
            assert!(other.rate_num.is_some(), "{code:?} rate_num");
            assert!(other.rate_den.is_some(), "{code:?} rate_den");
        }
    }

    /// The order question Article 5 poses — truncation then clamp, or clamp then
    /// truncation — and the article that makes it unobservable.
    #[test]
    fn the_truncate_clamp_order_is_unobservable_only_because_every_band_bound_is_a_10_000_multiple()
    {
        // Article 5(1) items 1 and 2: "in this case, amounts below 10,000 won
        // are rounded". Every lower/upper limit the public notice may publish
        // is therefore a 10,000-won multiple.
        for limit in national_pension_base_limits() {
            assert_eq!(
                limit.minimum_won % 10_000,
                0,
                "하한액 {} is not a 만원 multiple — 제5조제1항제1호 says it must be, \
                 and the 절사/clamp order stops being academic the moment it is not",
                limit.minimum_won
            );
            assert_eq!(
                limit.maximum_won % 10_000,
                0,
                "상한액 {}",
                limit.maximum_won
            );
        }

        // On such bounds the two candidate orders agree at every won, including
        // across both band edges. `national_pension_standard_income` implements
        // paragraph 5 then paragraph 1 and matches both.
        let limit = national_pension_limit_on(date!(2026 - 08 - 10)).unwrap();
        let edges = [limit.minimum_won, limit.maximum_won];
        for anchor in edges {
            for delta in -1_500_i64..=1_500 {
                let declared = anchor + delta;
                let truncate_then_clamp = (declared - declared.rem_euclid(1_000))
                    .clamp(limit.minimum_won, limit.maximum_won);
                let clamped = declared.clamp(limit.minimum_won, limit.maximum_won);
                let clamp_then_truncate = clamped - clamped.rem_euclid(1_000);
                assert_eq!(truncate_then_clamp, clamp_then_truncate, "at {declared}");
                assert_eq!(
                    national_pension_standard_income(declared, limit),
                    truncate_then_clamp,
                    "at {declared}"
                );
            }
        }

        // And the divergence is real, not theoretical: give the band a lower
        // limit that is NOT a 1,000-won multiple and the two orders disagree by
        // 500 won at 410,400. No lawful public notice can produce that band —
        // which is exactly why the assertion above is the load-bearing one.
        let unlawful = MonthlyBaseLimit {
            minimum_won: 410_500,
            ..limit
        };
        let declared = 410_400_i64;
        let truncate_then_clamp =
            (declared - declared % 1_000).clamp(unlawful.minimum_won, unlawful.maximum_won);
        let clamped = declared.clamp(unlawful.minimum_won, unlawful.maximum_won);
        let clamp_then_truncate = clamped - clamped % 1_000;
        assert_eq!(truncate_then_clamp, 410_500);
        assert_eq!(clamp_then_truncate, 410_000);
        assert_ne!(truncate_then_clamp, clamp_then_truncate);
        // Paragraph 5 governs: 410,400 < lower limit → standard monthly income
        // IS the lower limit.
        assert_eq!(
            national_pension_standard_income(declared, unlawful),
            410_500
        );
    }

    /// Trunc10 on the employee half settles every sampled wage. The employer's
    /// residual is 10 won exactly where the half ends in 5: the 6,762 wages
    /// (4,500 from health alone) that the two-candidate gate used to withhold.
    #[test]
    fn half_share_trunc10_resolves_all_9_001_sampled_wages_with_exact_employer_residual() {
        let mut residual_ten = 0_usize;
        let mut health_residual_ten = 0_usize;
        let mut total = 0_usize;
        for remuneration in (1_000_000..=10_000_000).step_by(1_000) {
            total += 1;
            let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date: date!(2026 - 08 - 10),
                monthly_remuneration_won: remuneration,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            })
            .unwrap();
            assert!(
                draft.total_employee_insurance_won.is_some(),
                "{remuneration}"
            );
            let mut any_ten = false;
            for code in [
                ContributionCode::HealthInsurance,
                ContributionCode::LongTermCare,
            ] {
                let c = component(&draft, code);
                let premium = c.total_won.unwrap();
                let employee = c.employee_won.unwrap();
                let employer = c.employer_won.unwrap();
                assert_eq!(c.blocked_by, None, "{remuneration} {code:?}");
                assert_eq!(premium % 10, 0, "{remuneration} {code:?}");
                assert_eq!(employee, premium / 2 / 10 * 10, "{remuneration} {code:?}");
                assert_eq!(employee + employer, premium, "{remuneration} {code:?}");
                let residual = employer - employee;
                assert!(residual == 0 || residual == 10, "{remuneration} {code:?}");
                if residual == 10 {
                    any_ten = true;
                    if code == ContributionCode::HealthInsurance {
                        health_residual_ten += 1;
                    }
                }
            }
            if any_ten {
                residual_ten += 1;
            }
        }
        assert_eq!(total, 9_001);
        assert_eq!(residual_ten, 6_762, "보수월액 1M–10M in 1,000원 steps");
        assert_eq!(health_residual_ten, 4_500);
    }

    #[test]
    fn release_gate_requires_validated_golden_case_and_professional_artifact() {
        let unvalidated = PayrollReleaseGateInput {
            rate_table_version: "KR-2026-official-rates-v1".to_string(),
            official_source_urls: vec![nps_source().url.to_string(), nhis_source().url.to_string()],
            golden_cases: vec![GoldenPayrollCase {
                case_id: "golden-fixture-unvalidated".to_string(),
                rate_table_version: "KR-2026-official-rates-v1".to_string(),
                professionally_validated: false,
                inputs: golden_case_inputs(),
                expected_total_employee_deductions_won: 373_300,
                assessment_date: None,
            }],
            professional_validation: None,
        };
        assert!(validate_release_gate(&unvalidated).is_err());

        let validated = PayrollReleaseGateInput {
            rate_table_version: "KR-2026-official-rates-v1".to_string(),
            official_source_urls: vec![
                nps_source().url.to_string(),
                nhis_source().url.to_string(),
                nts_source().url.to_string(),
                minimum_wage_source().url.to_string(),
            ],
            golden_cases: vec![GoldenPayrollCase {
                case_id: "golden-fixture-professionally-reviewed".to_string(),
                rate_table_version: "KR-2026-official-rates-v1".to_string(),
                professionally_validated: true,
                inputs: golden_case_inputs(),
                expected_total_employee_deductions_won: 373_300,
                assessment_date: None,
            }],
            professional_validation: Some(ProfessionalValidation {
                reviewer_kind: ProfessionalReviewerKind::LaborAttorney,
                reviewed_on: date!(2026 - 06 - 27),
                artifact_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                reviewer_reference: "licensed-reviewer-record".to_string(),
            }),
        };
        validate_release_gate(&validated).unwrap();
    }

    /// A gate input that satisfies every condition. Each test below mutates
    /// EXACTLY ONE field of it, so a failure names one defect.
    fn satisfied_release_gate() -> PayrollReleaseGateInput {
        PayrollReleaseGateInput {
            rate_table_version: "KR-2026-official-rates-v1".to_string(),
            official_source_urls: vec![nps_source().url.to_string(), nhis_source().url.to_string()],
            golden_cases: vec![GoldenPayrollCase {
                case_id: "GC-FIXTURE-A".to_string(),
                rate_table_version: "KR-2026-official-rates-v1".to_string(),
                professionally_validated: true,
                inputs: golden_case_inputs(),
                expected_total_employee_deductions_won: 373_300,
                assessment_date: None,
            }],
            professional_validation: Some(ProfessionalValidation {
                reviewer_kind: ProfessionalReviewerKind::LaborAttorney,
                reviewed_on: date!(2026 - 06 - 27),
                // Placeholder digest, and it STAYS a placeholder.
                artifact_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                reviewer_reference: "licensed-reviewer-record".to_string(),
            }),
        }
    }

    #[test]
    fn a_december_run_paid_in_january_is_checked_on_the_december_rates() {
        let inputs = LineCalculationInput {
            pay_date: date!(2027 - 01 - 10),
            ..golden_case_inputs()
        };
        let december = build_line_calculation_for_assessment(inputs.clone(), date!(2026 - 12 - 31))
            .unwrap()
            .total_employee_deductions_won;
        let january = build_line_calculation(inputs.clone())
            .unwrap()
            .total_employee_deductions_won;
        assert_ne!(december, january, "the 2027 rates differ from December's");

        let mut gate = satisfied_release_gate();
        gate.golden_cases[0].inputs = inputs;
        gate.golden_cases[0].expected_total_employee_deductions_won = december;
        gate.golden_cases[0].assessment_date = Some(date!(2026 - 12 - 31));
        validate_release_gate(&gate).unwrap();
        assert!(gate.golden_cases[0].holds_for_assessment(date!(2026 - 12 - 31)));
        assert!(!gate.golden_cases[0].holds_for_assessment(date!(2027 - 01 - 31)));

        // A case signed on the pay date's rates cannot stand for the December run.
        let mut pay_date_case = gate.golden_cases[0].clone();
        pay_date_case.assessment_date = None;
        pay_date_case.expected_total_employee_deductions_won = january;
        assert!(!pay_date_case.holds_for_assessment(date!(2026 - 12 - 31)));
    }

    #[test]
    fn release_gate_rejects_a_golden_case_total_the_kernel_does_not_recompute() {
        // THE LOAD-BEARING TEST. Until this passes, a golden case is a stored
        // assertion that cannot fail: the professionals' signed figure is never
        // compared to anything the kernel produces. Only the EXPECTATION moves;
        // the declared inputs are the ones that really compute 373,302.
        let mut disagrees = satisfied_release_gate();
        disagrees.golden_cases[0].expected_total_employee_deductions_won = 373_301;

        let error = validate_release_gate(&disagrees).unwrap_err();

        assert_eq!(
            error.message,
            "golden case GC-FIXTURE-A expects total employee deductions 373301 \
             but the payroll kernel computed 373300"
        );
    }

    #[test]
    fn release_gate_accepts_a_golden_case_whose_declared_inputs_recompute_to_its_expected_total() {
        validate_release_gate(&satisfied_release_gate()).unwrap();
    }

    #[test]
    fn release_gate_rejects_a_blank_rate_table_version() {
        // ONE field, like every other test here. Blanking the golden case's
        // copy too was unreachable setup — the blank check returns before the
        // mismatch check is reached — and it cost the test its grip on that
        // precedence: with both blank they matched, so a reordering that put
        // the mismatch check first went unnoticed. Leaving the case's version
        // intact makes this record mismatched as well as blank, so the pinned
        // message now asserts WHICH refusal wins.
        let mut blank = satisfied_release_gate();
        blank.rate_table_version = "  ".to_string();

        assert_eq!(
            validate_release_gate(&blank).unwrap_err().message,
            "payroll rate table version is required"
        );
    }

    #[test]
    fn release_gate_rejects_an_empty_official_source_url_list() {
        let mut no_urls = satisfied_release_gate();
        no_urls.official_source_urls = vec![];

        assert_eq!(
            validate_release_gate(&no_urls).unwrap_err().message,
            "at least one official source URL is required"
        );
    }

    #[test]
    fn release_gate_rejects_a_case_marked_not_professionally_validated() {
        let mut unvalidated = satisfied_release_gate();
        unvalidated.golden_cases[0].professionally_validated = false;

        assert_eq!(
            validate_release_gate(&unvalidated).unwrap_err().message,
            "golden case GC-FIXTURE-A lacks professional validation"
        );
    }

    #[test]
    fn release_gate_rejects_an_absent_professional_validation() {
        let mut unsigned = satisfied_release_gate();
        unsigned.professional_validation = None;

        assert_eq!(
            validate_release_gate(&unsigned).unwrap_err().message,
            "노무사/세무사 professional validation is required"
        );
    }

    #[test]
    fn release_gate_rejects_an_artifact_digest_that_is_not_64_hex() {
        let mut not_hex = satisfied_release_gate();
        not_hex
            .professional_validation
            .as_mut()
            .unwrap()
            .artifact_sha256 = "z".repeat(64);

        assert_eq!(
            validate_release_gate(&not_hex).unwrap_err().message,
            "professional validation artifact_sha256 must be a 64-character hex digest"
        );
    }

    #[test]
    fn release_gate_names_the_case_whose_declared_inputs_cannot_be_recomputed() {
        // 2028-03-01 is outside every contribution-rate window (the last ends
        // 2028-01-01), so the kernel refuses rather than mismatching. The gate must attribute that
        // refusal to a case_id; only the gate-owned prefix is pinned here, not
        // the inner kernel text.
        let mut unrecomputable = satisfied_release_gate();
        unrecomputable.golden_cases[0].inputs.pay_date = date!(2028 - 03 - 01);

        let message = validate_release_gate(&unrecomputable).unwrap_err().message;

        assert!(
            message.starts_with("golden case GC-FIXTURE-A could not be recomputed: "),
            "expected a case-attributed recomputation failure, got: {message}"
        );
    }

    #[test]
    fn release_gate_recomputes_every_golden_case_and_not_only_the_first() {
        // Line coverage cannot see this: the loop body's lines are already
        // executed by every single-case test. `for case in &input.golden_cases`
        // narrowed to `.first()` or `[0]` would keep them green while every
        // case after the first went unchecked — a signed batch where only the
        // first figure is ever re-derived.
        let mut two_cases = satisfied_release_gate();
        let mut second = two_cases.golden_cases[0].clone();
        second.case_id = "GC-FIXTURE-B".to_string();
        second.expected_total_employee_deductions_won = 373_301;
        two_cases.golden_cases.push(second);

        assert_eq!(
            validate_release_gate(&two_cases).unwrap_err().message,
            "golden case GC-FIXTURE-B expects total employee deductions 373301 \
             but the payroll kernel computed 373300"
        );
    }

    #[test]
    fn release_gate_rejects_a_gate_carrying_no_golden_case_at_all() {
        // The recomputation loop is VACUOUS over an empty list — it iterates
        // nothing and returns Ok. This check is therefore the only thing
        // between "the gate re-executes the signed figures" and "the gate
        // passed having compared nothing", and it had no test of its own.
        let mut caseless = satisfied_release_gate();
        caseless.golden_cases.clear();

        assert_eq!(
            validate_release_gate(&caseless).unwrap_err().message,
            "at least one payroll golden case is required"
        );
    }

    #[test]
    fn release_gate_rejects_a_case_signed_against_a_different_rate_table_version() {
        // Recomputation cannot catch this. `rate_table_version` is a label: it
        // reaches no kernel input, so a case signed against last year's table
        // still recomputes to its own expected total and passes the arithmetic.
        // Only this string compare notices.
        let mut mismatched = satisfied_release_gate();
        mismatched.golden_cases[0].rate_table_version = "KR-2025-official-rates-v1".to_string();

        assert_eq!(
            validate_release_gate(&mismatched).unwrap_err().message,
            "golden case GC-FIXTURE-A uses mismatched rate table version"
        );
    }

    #[test]
    fn release_gate_rejects_a_blank_reviewer_reference() {
        // The remaining unexercised pre-existing condition. A labor attorney /
        // tax accountant sign-off whose reviewer cannot be identified is an anonymous one.
        let mut anonymous = satisfied_release_gate();
        anonymous
            .professional_validation
            .as_mut()
            .unwrap()
            .reviewer_reference = "   ".to_string();

        assert_eq!(
            validate_release_gate(&anonymous).unwrap_err().message,
            "professional validation reviewer reference is required"
        );
    }

    #[test]
    fn release_gate_recomputes_a_case_on_its_declared_pension_standard_monthly_income() {
        // `pension_standard_monthly_income_won` is the one optional kernel
        // input, and it is the only one that changes a figure without changing
        // the gross. 2,000,000 sits inside the 2026-06 base window
        // (400,000..6,370,000), so the clamp does not erase it: the National
        // Pension line drops by 47,500 and the total with it. A gate that ignored the
        // declared basis would compute 373,302 here.
        let mut capped = satisfied_release_gate();
        capped.golden_cases[0]
            .inputs
            .pension_standard_monthly_income_won = Some(2_000_000);
        capped.golden_cases[0].expected_total_employee_deductions_won = 325_800;

        validate_release_gate(&capped).unwrap();

        // ...and the gross-based figure is now the WRONG answer for this case.
        capped.golden_cases[0].expected_total_employee_deductions_won = 373_300;
        assert_eq!(
            validate_release_gate(&capped).unwrap_err().message,
            "golden case GC-FIXTURE-A expects total employee deductions 373300 \
             but the payroll kernel computed 325800"
        );
    }

    #[test]
    fn builds_severance_pay_from_moel_average_wage_formula() {
        // Ordinary daily wage (90,000) is BELOW the average daily wage (100,000),
        // so the average-wage path governs and the historical figures must be
        // byte-for-byte unchanged.
        let draft = build_severance_pay_draft(
            SeverancePayInput {
                hire_date: date!(2024 - 01 - 01),
                service_start_date: date!(2024 - 01 - 01),
                exit_date: date!(2026 - 06 - 30),
                average_wage_period_start: date!(2026 - 04 - 01),
                average_wage_period_end: date!(2026 - 06 - 30),
                average_wage_calendar_days: 91,
                average_wage_total_won: 9_100_000,
                ordinary_daily_wage: WonRatio::whole(90_000),
            },
            1,
        )
        .unwrap()
        .unwrap();

        assert_eq!(draft.service_days, 912);
        assert_eq!(draft.average_daily_wage_milliwon, 100_000_000);
        // max(average 100,000, ordinary 90,000) => average governs.
        assert_eq!(draft.statutory_daily_wage_milliwon, 100_000_000);
        assert_eq!(draft.statutory_30_day_wage_won, 3_000_000);
        // 9,100,000 × 30 × 912 / (91 × 365) = 7,495,890.41…, rounded up once.
        assert_eq!(draft.severance_pay_won, 7_495_891);
        assert_eq!(draft.source, moel_retirement_pay_source());
    }

    #[test]
    fn ordinary_wage_floor_governs_when_three_month_window_is_depressed() {
        // Absence→exit population: unpaid leave halved the 3-month wage total, so
        // the average daily wage collapses to 50,000/day. The employee's ordinary
        // daily wage is still 100,000. The ordinary-wage floor must govern and
        // roughly double the severance versus the average-wage-only figure.
        let draft = build_severance_pay_draft(
            SeverancePayInput {
                hire_date: date!(2024 - 01 - 01),
                service_start_date: date!(2024 - 01 - 01),
                exit_date: date!(2026 - 06 - 30),
                average_wage_period_start: date!(2026 - 04 - 01),
                average_wage_period_end: date!(2026 - 06 - 30),
                average_wage_calendar_days: 91,
                average_wage_total_won: 4_550_000, // depressed window: 50,000/day
                ordinary_daily_wage: WonRatio::whole(100_000),
            },
            1,
        )
        .unwrap()
        .unwrap();

        // Average path would have produced only the depressed figure.
        assert_eq!(draft.average_daily_wage_milliwon, 50_000_000);
        let average_only_severance = (4_550_000_i128 * 30 * 912 + 91 * 365 - 1) / (91 * 365);
        assert_eq!(average_only_severance, 3_747_946);

        // Ordinary wage floor governs: max(50,000, 100,000) = 100,000.
        assert_eq!(draft.statutory_daily_wage_milliwon, 100_000_000);
        assert_eq!(draft.statutory_30_day_wage_won, 3_000_000);
        // 9,100,000 × 30 × 912 / (91 × 365) = 7,495,890.41…, rounded up once.
        assert_eq!(draft.severance_pay_won, 7_495_891);
        assert!(
            draft.severance_pay_won > i64::try_from(average_only_severance).unwrap(),
            "ordinary-wage floor must exceed the depressed average-wage figure"
        );
    }

    #[test]
    fn severance_pay_excludes_short_service_and_refuses_missing_wage_basis() {
        let short_service = build_severance_pay_draft(
            SeverancePayInput {
                hire_date: date!(2026 - 01 - 01),
                service_start_date: date!(2026 - 01 - 01),
                exit_date: date!(2026 - 06 - 30),
                average_wage_period_start: date!(2026 - 04 - 01),
                average_wage_period_end: date!(2026 - 06 - 30),
                average_wage_calendar_days: 91,
                average_wage_total_won: 9_100_000,
                ordinary_daily_wage: WonRatio::whole(100_000),
            },
            1,
        );
        assert!(short_service.unwrap().is_none());

        let missing_wage = build_severance_pay_draft(
            SeverancePayInput {
                hire_date: date!(2024 - 01 - 01),
                service_start_date: date!(2024 - 01 - 01),
                exit_date: date!(2026 - 06 - 30),
                average_wage_period_start: date!(2026 - 04 - 01),
                average_wage_period_end: date!(2026 - 06 - 30),
                average_wage_calendar_days: 91,
                average_wage_total_won: 0,
                ordinary_daily_wage: WonRatio::whole(100_000),
            },
            1,
        );
        assert!(missing_wage.is_err());
    }

    #[test]
    fn severance_service_decision_precedes_wage_collection_at_calendar_boundaries() {
        for (hire_date, exit_date, eligible) in [
            (date!(2025 - 01 - 01), date!(2025 - 12 - 30), false), // 364 inclusive days
            (date!(2025 - 01 - 01), date!(2025 - 12 - 31), true),  // 365 inclusive days
            (date!(2023 - 03 - 01), date!(2024 - 02 - 28), false), // leap year: 365 is short
            (date!(2023 - 03 - 01), date!(2024 - 02 - 29), true),
            (date!(2024 - 02 - 29), date!(2025 - 02 - 28), true),
            (date!(2026 - 10 - 13), date!(2026 - 10 - 13), false),
        ] {
            let result = build_severance_pay_draft(
                SeverancePayInput {
                    hire_date,
                    service_start_date: hire_date,
                    exit_date,
                    average_wage_period_start: exit_date,
                    average_wage_period_end: exit_date,
                    average_wage_calendar_days: 1,
                    average_wage_total_won: 100_000,
                    ordinary_daily_wage: WonRatio::whole(100_000),
                },
                1,
            )
            .unwrap();
            assert_eq!(result.is_some(), eligible, "{hire_date}..={exit_date}");
            if let Some(draft) = result {
                assert!(draft.severance_pay_won > 0);
            }
        }
        let day = date!(2026 - 10 - 13);
        assert!(
            build_severance_pay_draft(
                SeverancePayInput {
                    hire_date: day,
                    service_start_date: day,
                    exit_date: day,
                    average_wage_period_start: day,
                    average_wage_period_end: day,
                    average_wage_calendar_days: 0,
                    average_wage_total_won: 0,
                    ordinary_daily_wage: WonRatio::whole(0),
                },
                1
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn severance_pay_refuses_missing_ordinary_wage_floor() {
        // FAIL LOUD: absent/non-positive ordinary wage must be rejected, never
        // silently degraded to average-wage-only.
        let missing_ordinary = build_severance_pay_draft(
            SeverancePayInput {
                hire_date: date!(2024 - 01 - 01),
                service_start_date: date!(2024 - 01 - 01),
                exit_date: date!(2026 - 06 - 30),
                average_wage_period_start: date!(2026 - 04 - 01),
                average_wage_period_end: date!(2026 - 06 - 30),
                average_wage_calendar_days: 91,
                average_wage_total_won: 9_100_000,
                ordinary_daily_wage: WonRatio::whole(0),
            },
            1,
        );
        assert!(missing_ordinary.is_err());
        assert!(format!("{:?}", missing_ordinary.err().unwrap()).contains("ordinary daily wage"));
    }

    fn line_amount(draft: &PayrollDraft, code: DeductionCode) -> i64 {
        draft
            .lines
            .iter()
            .find(|line| line.code == code)
            .unwrap()
            .amount_won
    }

    // ─────────────────────────────────────────────────────────────────────
    // GC-2026-07-KR-MONTHLY-A — the golden case.
    //
    // Monthly-salaried regular employee, full attendance, no deduction events.
    // Monthly remuneration 3,000,000 is chosen so every component lands on a
    // 10-won boundary, which makes the case independent of
    // the two UNRESOLVED rounding questions: a golden case whose answer depends
    // on an unanswered question is not a golden case.
    //
    // If the engine disagrees with these numbers, the ENGINE is wrong.
    // ─────────────────────────────────────────────────────────────────────

    fn golden_case_input() -> StatutoryInsuranceInput {
        StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            monthly_remuneration_won: 3_000_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        }
    }

    fn component(draft: &StatutoryInsuranceDraft, code: ContributionCode) -> &StatutoryComponent {
        draft
            .components
            .iter()
            .find(|component| component.code == code)
            .unwrap()
    }

    #[test]
    fn golden_case_gc_2026_07_kr_monthly_a_matches_the_hand_calculation_to_the_won() {
        let draft = build_statutory_insurance_draft(&golden_case_input()).unwrap();

        // 1. Standard monthly income = clamp(3,000,000, 410,000, 6,590,000) — unbound.
        let pension = component(&draft, ContributionCode::NationalPension);
        assert_eq!(pension.basis_won, Some(3_000_000));
        // 2. 3,000,000 × 475/10,000 = 142,500.0 — no fraction.
        assert_eq!(pension.employee_won, Some(142_500));

        // 3. 3,000,000 × 719/10,000 = 215,700 → trunc10 215,700 → clamp not binding.
        let health = component(&draft, ContributionCode::HealthInsurance);
        assert_eq!(health.total_won, Some(215_700));
        // 4. 215,700 × 50/100 = 107,850 — a 10-won multiple, so trunc10 ≡ round10.
        assert_eq!(health.employee_won, Some(107_850));

        // 5. 215,700 × 9,448/71,900 = 28,344 EXACTLY → trunc10 → 28,340.
        //    This is the one place fraction truncation actually bites.
        let ltc = component(&draft, ContributionCode::LongTermCare);
        assert_eq!(ltc.basis, ContributionBasis::HealthInsurancePremium);
        assert_eq!(ltc.basis_won, Some(215_700));
        assert_eq!(ltc.total_won, Some(28_340));
        // 6. 28,340 × 50/100 = 14,170.
        assert_eq!(ltc.employee_won, Some(14_170));

        // 7. 3,000,000 × 9/1,000 = 27,000.0 — no fraction.
        let employment = component(&draft, ContributionCode::EmploymentUnemployment);
        assert_eq!(employment.employee_won, Some(27_000));
        // The exact won is an ASSUMPTION, not a rule, and the type says so.
        // `Resolved` here would name Enforcement Decree Article 12(1) item 2 —
        // which sets a rate and prescribes no fraction rule — as the instrument
        // settling the rounding.
        assert_eq!(employment.total_rounding_unit, "EXACT_WON");

        // 8. Industrial accident insurance — borne in full by the employer.
        //    STATED absent, never a zero deduction.
        let iacc = component(&draft, ContributionCode::IndustrialAccident);
        assert!(iacc.employer_only);
        assert_eq!(iacc.employee_won, None);
        assert!(iacc.instrument.article_ko.contains("제13조제5항"));

        // Neither Insurance Premium Collection Act row cites an instrument for
        // its fraction: none exists. National Health Insurance Act Article 107,
        // which industrial accident insurance used to cite, does not reach
        // Insurance Premium Collection Act premiums by any mutatis mutandis application.
        for code in [
            ContributionCode::EmploymentUnemployment,
            ContributionCode::IndustrialAccident,
        ] {
            let rounding = contribution_rate_on(code, golden_case_input().pay_date)
                .unwrap()
                .total_rounding;
            assert!(
                matches!(
                    rounding,
                    Rounding::Assumed {
                        unit: RoundingUnit::ExactWon,
                        ..
                    }
                ),
                "{code:?}: 단수 근거가 없는데 인용하는 형태로 되돌아갔다 ({rounding:?})"
            );
        }
        // And the EMPLOYER total is absent, not 0. The per-industry rate lives
        // in the unparsed annexed form of Public Notice No. 2025-91, so
        // "industrial accident insurance premium = 0 won" would be a false
        // statement — the exact silently-zero failure this engine refuses.
        assert_eq!(iacc.total_won, None);

        // Four social insurances deduction total / remainder.
        assert_eq!(draft.total_employee_insurance_won, Some(291_520));
        assert_eq!(draft.remainder_after_insurance_won, Some(2_708_480));

        // Minimum wage: 3,000,000 ÷ 209 = 14,354 ≥ 10,320.
        assert_eq!(draft.minimum_wage.effective_hourly_won, Some(14_354));
        assert_eq!(draft.minimum_wage.passes, Some(true));
        assert_eq!(draft.minimum_wage.hourly_floor_won, 10_320);
        assert_eq!(draft.minimum_wage.monthly_209h_floor_won, 2_156_880);
    }

    #[test]
    fn golden_case_refuses_withholding_and_is_not_issuable() {
        // The deferral is EXPLICIT, in the draft, naming the instrument — never
        // a silent zero. The net pay amount is therefore unavailable, which is
        // exactly why the draft cannot be issued.
        let draft = build_statutory_insurance_draft(&golden_case_input()).unwrap();

        assert!(!draft.issuable);
        assert!(
            draft
                .blockers
                .contains(&"WITHHOLDING_NOT_COMPUTED".to_owned())
        );

        let income_tax = draft
            .not_computed
            .iter()
            .find(|row| row.code == DeductionCode::IncomeTax)
            .unwrap();
        assert!(
            income_tax
                .instrument
                .name_ko
                .contains("소득세법 시행령 별표 2")
        );
        // The version anchor is the semantic Annex HWP file name, not the unstable flSeq.
        assert!(
            income_tax
                .instrument
                .article_ko
                .contains("law0039562026052236343KC_000200E_20260701.hwp")
        );
        assert!(!income_tax.instrument.article_ko.contains("flSeq"));

        let local = draft
            .not_computed
            .iter()
            .find(|row| row.code == DeductionCode::LocalIncomeTax)
            .unwrap();
        assert!(local.instrument.article_ko.contains("제103조의13제1항"));

        // And no zero-amount tax line is smuggled into the components.
        assert!(
            !draft
                .components
                .iter()
                .any(|c| c.label_ko.contains("소득세"))
        );
    }

    #[test]
    fn the_naive_direct_rate_on_remuneration_is_two_won_wrong_for_long_term_care() {
        // The defect this increment exists to fix. The pre-existing model was
        // `employee_ppm: 4_724, basis: MonthlyRemuneration`:
        //   3,000,000 × 4,724/1,000,000 = 14,172.
        // The statutory chain (Article 9(1): basis is the health insurance
        // premium amount) gives 14,170.
        // Two won, on the simplest possible employee — which is why it survived.
        let naive = 3_000_000_i64 * 4_724 / 1_000_000;
        assert_eq!(naive, 14_172);

        let draft = build_statutory_insurance_draft(&golden_case_input()).unwrap();
        assert_eq!(
            component(&draft, ContributionCode::LongTermCare).employee_won,
            Some(14_170)
        );
        assert_ne!(
            component(&draft, ContributionCode::LongTermCare).employee_won,
            Some(naive)
        );
    }

    #[test]
    fn november_ltc_uses_the_assessment_month_even_when_the_company_pays_later() {
        let mut input = golden_case_input();
        input.pay_date = date!(2026 - 12 - 10);
        input.monthly_remuneration_won = 2_009_000;
        for (assessment, expected_total) in [
            (date!(2026 - 10 - 31), 18_980),
            (date!(2026 - 11 - 01), 18_970),
            (date!(2026 - 11 - 26), 18_970),
            (date!(2026 - 11 - 27), 18_970),
        ] {
            let draft = build_statutory_insurance_draft_for_assessment(&input, assessment).unwrap();
            let ltc = component(&draft, ContributionCode::LongTermCare);
            assert_eq!(ltc.total_won, Some(expected_total), "{assessment}");
        }
    }

    #[test]
    fn golden_case_survives_the_2026_11_27_ratio_amendment() {
        // From 2026-11-27 Article 9(1)'s rounding clause enters force and the
        // ratio becomes 1,314/10,000: 215,700 × 1,314 / 10,000 = 28,342 →
        // trunc10 28,340. Identical. This also proves the engine reads the effective-date
        // slice rather than the latest promulgated text — `target=law` would have
        // handed it the 2026-11-27 wording four months early.
        let mut december = golden_case_input();
        december.pay_date = date!(2026 - 12 - 10);
        let draft = build_statutory_insurance_draft(&december).unwrap();

        let ltc = component(&draft, ContributionCode::LongTermCare);
        assert_eq!((ltc.rate_num, ltc.rate_den), (Some(1_314), Some(10_000)));
        assert_eq!(ltc.total_won, Some(28_340));
        assert_eq!(ltc.employee_won, Some(14_170));

        let august = build_statutory_insurance_draft(&golden_case_input()).unwrap();
        assert_eq!(
            component(&august, ContributionCode::LongTermCare).rate_num,
            Some(9_448)
        );
        assert_eq!(
            draft.total_employee_insurance_won,
            august.total_employee_insurance_won
        );
    }

    #[test]
    fn minimum_wage_is_judged_by_the_period_end_not_the_pay_date() {
        // December worked, paid 2027-01-05: 2,200,000 / 209 = 10,526 won an hour clears
        // 2026's 10,320 floor though it is below 2027's 10,700.
        let input = StatutoryInsuranceInput {
            pay_date: date!(2027 - 01 - 05),
            monthly_remuneration_won: 2_200_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        };
        let draft =
            build_statutory_insurance_draft_for_assessment(&input, date!(2026 - 12 - 31)).unwrap();
        assert_eq!(
            (
                draft.minimum_wage.hourly_floor_won,
                draft.minimum_wage.passes
            ),
            (10_320, Some(true))
        );
        assert!(
            !draft
                .blockers
                .iter()
                .any(|b| b == "MINIMUM_WAGE_BELOW_FLOOR")
        );
    }

    #[test]
    fn an_unresolved_rounding_emits_only_when_its_candidates_agree() {
        let unresolved = Rounding::Unresolved {
            candidates: [RoundingUnit::Trunc10, RoundingUnit::Round10],
            question_id: "TEST-UNRESOLVED",
        };
        assert_eq!(unresolved.apply(15), Err("TEST-UNRESOLVED"));
        assert_eq!(unresolved.apply(20), Ok(20));
    }

    #[test]
    fn half_share_truncates_to_10_won_and_employer_bears_residual() {
        // 1,000,140 × 7.19% = 71,910.07, truncated to 71,910; its half, 35,955, ends in 5
        // won, so Trunc10 (35,950) and Round10 (35,960) differ, and Trunc10 governs.
        let odd_half = 1_000_140;

        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            monthly_remuneration_won: odd_half,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        })
        .unwrap();

        let health = component(&draft, ContributionCode::HealthInsurance);
        assert_eq!(
            (health.total_won, health.employee_won, health.employer_won),
            (Some(71_910), Some(35_950), Some(35_960))
        );
        let premium = health.total_won.unwrap();
        assert_eq!(premium / 2 % 10, 5);
        assert_eq!(health.employee_won, Some(premium / 2 - 5));
        assert_eq!(health.employer_won, Some(premium / 2 + 5));
        assert_eq!(health.blocked_by, None);
        assert_eq!(health.employee_rounding_unit, "TRUNC_10_WON");
        assert!(draft.total_employee_insurance_won.is_some());

        let line = build_line_calculation(LineCalculationInput {
            pay_date: date!(2026 - 08 - 10),
            gross_won: odd_half,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "v1".to_owned(),
                monthly_income_tax_won: 0,
                local_income_tax_won: 0,
            },
        })
        .unwrap();
        let health_line = line
            .lines
            .iter()
            .find(|d| d.code == DeductionCode::HealthInsurance)
            .unwrap();
        assert_eq!(health_line.amount_won, premium / 2 - 5);
        assert!(line.lines.iter().all(|d| !d.provisional));
    }

    #[test]
    fn health_premium_floor_binds_for_a_low_paid_part_timer() {
        // "Public Notice on the Upper and Lower Limits of Monthly Health
        // Insurance Premiums" No. 2025-222: the lower limit 20,160 won binds
        // below monthly remuneration 280,389 won.
        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            monthly_remuneration_won: 200_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(20.into()),
        })
        .unwrap();

        let health = component(&draft, ContributionCode::HealthInsurance);
        // Unclamped this would be 200,000 × 719/10,000 = 14,380.
        assert_eq!(health.total_won, Some(20_160));
        assert_eq!(health.employee_won, Some(10_080));
        // Long-term care's basis follows the CLAMPED health premium, not monthly remuneration.
        assert_eq!(
            component(&draft, ContributionCode::LongTermCare).basis_won,
            Some(20_160)
        );
        // The standard monthly income lower limit 410,000 also binds: 410,000
        // × 475/10,000 = 19,475 → National Pension Act Article 117 truncation → 19,470.
        assert_eq!(
            component(&draft, ContributionCode::NationalPension).employee_won,
            Some(19_470)
        );
    }

    #[test]
    fn minimum_wage_check_blocks_a_sub_floor_contract() {
        let below = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: date!(2026 - 08 - 10),
            monthly_remuneration_won: 2_000_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        })
        .unwrap();
        // 2,000,000 ÷ 209 = 9,569 < 10,320.
        assert_eq!(below.minimum_wage.passes, Some(false));
        assert!(
            below
                .blockers
                .iter()
                .any(|b| b == "MINIMUM_WAGE_BELOW_FLOOR")
        );
    }

    #[test]
    fn minimum_wage_check_refuses_to_pass_without_hours() {
        let unknown = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            monthly_standard_hours: None,
            ..golden_case_input()
        })
        .unwrap();
        assert_eq!(unknown.minimum_wage.passes, None);
        assert!(
            unknown
                .blockers
                .iter()
                .any(|b| b == "MINIMUM_WAGE_NOT_COMPARABLE")
        );
    }

    #[test]
    fn minimum_wage_blocker_uses_the_rate_and_notice_in_force_on_the_pay_date() {
        for (pay_date, hourly, monthly, notice) in [
            (date!(2026 - 01 - 15), 10_320, 2_156_880, "2025-47"),
            (date!(2027 - 01 - 15), 10_700, 2_236_300, "2026-60"),
        ] {
            let check = check_minimum_wage(2_000_000, Some(209.into()), pay_date).unwrap();
            assert_eq!(check.blocker_code(), Some("MINIMUM_WAGE_BELOW_FLOOR"));
            assert_eq!(check.hourly_floor_won, hourly);
            assert_eq!(check.monthly_209h_floor_won, monthly);
            assert!(check.instrument.promulgation_ko.contains(notice));
            assert_eq!(
                check.instrument,
                minimum_wage_on(pay_date).unwrap().instrument
            );

            let at_floor = check_minimum_wage(monthly, Some(209.into()), pay_date).unwrap();
            assert_eq!(at_floor.blocker_code(), None);
            let unknown = check_minimum_wage(monthly, None, pay_date).unwrap();
            assert_eq!(unknown.blocker_code(), Some("MINIMUM_WAGE_NOT_COMPARABLE"));
        }
    }

    #[test]
    fn minimum_wage_divides_by_the_exact_hours_and_shows_them_rounded() {
        let day = date!(2026 - 07 - 31);
        // Five 4-hour days and 4 paid hours a week: 1440 × 365 / 5040 = 104.29 hours.
        let exact = StandardHours {
            numerator: 1440 * 365,
            denominator: 5040,
        };
        assert_eq!(exact.whole(), Some(104));
        // 10,320 × 104 is on the floor over 104 whole hours, and under it over 104.29.
        let wage = 10_320 * 104;
        let rounded = check_minimum_wage(wage, Some(104.into()), day).unwrap();
        assert_eq!(rounded.passes, Some(true));
        let check = check_minimum_wage(wage, Some(exact), day).unwrap();
        assert_eq!(check.monthly_standard_hours, Some(104));
        assert_eq!(check.effective_hourly_won, Some(10_291));
        assert_eq!(check.blocker_code(), Some("MINIMUM_WAGE_BELOW_FLOOR"));
        // The same through the draft builder, which is where the blocker is raised.
        let draft = build_statutory_insurance_draft_for_assessment(
            &StatutoryInsuranceInput {
                pay_date: date!(2026 - 08 - 10),
                monthly_remuneration_won: wage,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(exact),
            },
            day,
        )
        .unwrap();
        assert!(
            draft
                .blockers
                .iter()
                .any(|b| b == "MINIMUM_WAGE_BELOW_FLOOR")
        );
        // Exact hours a little over the whole figure (173.8 shown as 174) divide exactly too.
        let over = StandardHours {
            numerator: 2400 * 365,
            denominator: 5040,
        };
        assert_eq!(over.whole(), Some(174));
        let check = check_minimum_wage(3_000_000, Some(over), day).unwrap();
        assert_eq!(check.effective_hourly_won, Some(17_260));
        // Hours that are not positive are not comparable, never a division by zero.
        for hours in [
            StandardHours {
                numerator: 1,
                denominator: 0,
            },
            0.into(),
        ] {
            let check = check_minimum_wage(wage, Some(hours), day).unwrap();
            assert_eq!(check.blocker_code(), Some("MINIMUM_WAGE_NOT_COMPARABLE"));
        }
    }

    #[test]
    fn long_term_care_reads_the_computed_health_premium_not_remuneration() {
        // The dependency is structural, not statement order: every LTC row's
        // basis must be HealthInsurancePremium, and its computed basis_won must
        // equal the health component's own total.
        for pay_date in [date!(2026 - 08 - 10), date!(2026 - 12 - 10)] {
            for gross in [1_000_000_i64, 3_000_000, 6_000_000] {
                let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                    pay_date,
                    monthly_remuneration_won: gross,
                    pension_standard_monthly_income_won: None,
                    monthly_standard_hours: Some(209.into()),
                })
                .unwrap();
                let health_total = component(&draft, ContributionCode::HealthInsurance).total_won;
                let ltc = component(&draft, ContributionCode::LongTermCare);
                assert_eq!(ltc.basis, ContributionBasis::HealthInsurancePremium);
                assert_eq!(ltc.basis_won, health_total);
                assert_ne!(ltc.basis_won, Some(gross));
            }
        }
    }

    // ── Property tests. Deterministic sweep, no proptest dependency. ──

    #[test]
    fn property_net_never_exceeds_gross_and_deductions_are_never_negative() {
        for gross in (0..12_000_000).step_by(9_973) {
            let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date: date!(2026 - 08 - 10),
                monthly_remuneration_won: gross,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            })
            .unwrap();

            for component in &draft.components {
                if let Some(total) = component.total_won {
                    assert!(total >= 0, "gross {gross}: negative total premium");
                }
                if let Some(employee) = component.employee_won {
                    assert!(employee >= 0, "gross {gross}: negative employee share");
                }
                if component.employer_only {
                    assert!(component.employee_won.is_none());
                }
            }

            if let Some(total) = draft.total_employee_insurance_won {
                assert!(total >= 0, "gross {gross}: negative deduction total");
                let remainder = draft.remainder_after_insurance_won.unwrap();
                assert!(remainder <= gross, "gross {gross}: remainder exceeds gross");
                assert_eq!(remainder, gross - total, "gross {gross}: remainder drift");
            }
        }
    }

    #[test]
    fn property_component_lines_sum_to_the_stated_total() {
        for gross in (0..12_000_000).step_by(7_919) {
            let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date: date!(2026 - 08 - 10),
                monthly_remuneration_won: gross,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            })
            .unwrap();

            let summed: Option<i64> = draft
                .components
                .iter()
                .filter(|component| !component.employer_only)
                .try_fold(0_i64, |total, component| {
                    component.employee_won.map(|amount| total + amount)
                });
            assert_eq!(
                summed, draft.total_employee_insurance_won,
                "gross {gross}: lines do not sum to the total"
            );
        }
    }

    #[test]
    fn property_full_payslip_lines_sum_to_totals_and_net_never_exceeds_gross() {
        // Same three properties over the wired `build_line_calculation` path,
        // which is what `calculate_run_in_tx` persists.
        for gross in (0..12_000_000).step_by(11_113) {
            let Ok(calc) = build_line_calculation(LineCalculationInput {
                pay_date: date!(2026 - 08 - 10),
                gross_won: gross,
                taxable_won: None,
                pension_standard_monthly_income_won: None,
                tax_row: VerifiedNtsTaxRow {
                    table_version: "property-sweep".to_owned(),
                    monthly_income_tax_won: 0,
                    local_income_tax_won: 0,
                },
            }) else {
                // The rounding gate refused; nothing to assert about amounts.
                continue;
            };

            assert!(calc.lines.iter().all(|line| line.amount_won >= 0));
            assert_eq!(
                calc.lines.iter().map(|line| line.amount_won).sum::<i64>(),
                calc.total_employee_deductions_won
            );
            assert_eq!(calc.net_won, gross - calc.total_employee_deductions_won);
            assert!(calc.net_won <= calc.gross_won);
        }
    }

    #[test]
    fn the_withholding_table_version_is_resolved_per_pay_date_across_all_of_2026() {
        // Pin earlier source identities so historical drafts keep their citations.
        for (pay_date, expected_hwp) in [
            (
                date!(2026 - 01 - 15),
                "law0039562025123035947KC_000200E_20260102.hwp",
            ),
            (
                date!(2026 - 03 - 01),
                "law0039562026022736129KC_000200E_20260227.hwp",
            ),
            (
                date!(2026 - 06 - 15),
                "law0039562026042336276KC_000200E_20260423.hwp",
            ),
            (
                date!(2026 - 08 - 10),
                "law0039562026052236343KC_000200E_20260701.hwp",
            ),
        ] {
            let instrument = withholding_table_instrument_on(pay_date).unwrap();
            assert!(
                instrument.article_ko.contains(expected_hwp),
                "{pay_date}: expected 별표 {expected_hwp}, got {}",
                instrument.article_ko
            );
            // And a whole-2026 draft never fails for want of an Annex version.
            build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date,
                ..golden_case_input()
            })
            .unwrap();
        }

        for (day, decree) in [
            (date!(2026 - 01 - 01), "36000"),
            (date!(2026 - 10 - 01), "36737"),
        ] {
            let annex = withholding_table_instrument_on(day).unwrap();
            assert!(annex.promulgation_ko.contains(decree), "{day}");
        }
        for day in [date!(2026 - 02 - 27), date!(2026 - 02 - 28)] {
            let annex = withholding_table_instrument_on(day).unwrap();
            assert!(annex.article_ko.contains("12,500원"), "{day}");
        }
        let revised = withholding_table_instrument_on(date!(2026 - 03 - 01)).unwrap();
        assert_eq!(revised.enforced_on, date!(2026 - 02 - 27));
        assert!(revised.article_ko.contains("20,830원"));
    }

    #[test]
    fn every_rate_row_carries_an_instrument_article_and_effective_date() {
        // Release-gate condition 1 in executable form: no agency explainer page
        // may stand in for the document that sets a number.
        for rate in statutory_contribution_rates() {
            assert!(!rate.instrument.name_ko.trim().is_empty());
            assert!(!rate.instrument.article_ko.trim().is_empty());
            assert!(!rate.instrument.promulgation_ko.trim().is_empty());
            assert!(rate.instrument.url.starts_with("https://www.law.go.kr/"));
            assert!(!rate.provenance.trim().is_empty());
            assert!(rate.rate_den > 0);
        }
        for limit in national_pension_base_limits() {
            assert!(limit.instrument.promulgation_ko.contains("보건복지부고시"));
        }
        assert!(
            minimum_wage_rates()[0]
                .instrument
                .promulgation_ko
                .contains("고용노동부고시 제2025-47호")
        );
        // The dead anchor is gone: total.comwel.or.kr answered HTTP 400.
        assert!(
            !statutory_contribution_rates()
                .iter()
                .any(|rate| rate.instrument.url.contains("comwel.or.kr"))
        );
    }

    fn citation_applies_on(instrument: Instrument, date: Date) -> bool {
        instrument.enforced_on <= date
            || (instrument.url
                == "https://www.law.go.kr/LSW/lsInfoR.do?chrClsCd=010202&efYd=20261127&lsiSeq=286217"
                && instrument.enforced_on == date!(2026 - 11 - 27)
                && date >= date!(2026 - 11 - 01))
    }

    /// The kernel half of `payroll_statutory_rates`'
    /// `..._not_backdated_before_instrument` CHECK.
    ///
    /// The DB constraint cannot see this table, and the register-agreement test
    /// compares every citation to the PAY DATE — which is why three rows passed
    /// while citing a document enforced after their own period began.
    #[test]
    fn no_rate_row_is_in_force_before_the_instrument_that_sets_it() {
        for rate in statutory_contribution_rates() {
            // EVERY instrument the row carries, not just the rate one. Reading
            // only `rate.instrument` is how Article 107 and Article 76(1) sat at
            // enforcement 2026-01-02 on rows in force from 2026-01-01 while both
            // this test and the DB CHECK stayed green: neither could see them.
            let rounding_instrument = match rate.total_rounding {
                Rounding::Resolved { instrument, .. } => Some(instrument),
                Rounding::Assumed { .. } | Rounding::Unresolved { .. } => None,
            };
            let share_rounding_instrument = match rate.employee_share {
                ShareRule::Half {
                    rounding: Rounding::Resolved { instrument, .. },
                } => Some(instrument),
                _ => None,
            };
            for instrument in [
                Some(rate.instrument),
                rounding_instrument,
                share_rounding_instrument,
                rate.share_instrument,
                rate.clamp_required
                    .then(|| health_premium_band_on(rate.period.from).ok())
                    .flatten()
                    .map(|band| band.instrument),
            ]
            .into_iter()
            .flatten()
            {
                assert!(
                    citation_applies_on(instrument, rate.period.from),
                    "{:?}: 시행 {}부터인 행이 {}에 시행된 문서({} {})를 인용한다",
                    rate.code,
                    rate.period.from,
                    instrument.enforced_on,
                    instrument.promulgation_ko,
                    instrument.article_ko,
                );
            }
        }
        for (period, instrument) in simplified_withholding_table_instruments() {
            assert!(
                instrument.enforced_on <= period.from,
                "별표 2 슬라이스 {}: {} 시행 문서({})를 인용한다",
                period.from,
                instrument.enforced_on,
                instrument.promulgation_ko,
            );
        }
        for limit in national_pension_base_limits() {
            assert!(limit.instrument.enforced_on <= limit.period.from);
        }
        for wage in minimum_wage_rates() {
            assert!(wage.instrument.enforced_on <= wage.period.from);
        }
    }

    /// The same rule, applied to what the engine actually HANDS OUT.
    ///
    /// The loop above walks the rate table, so it can only see instruments that
    /// hang off a rate row. `local_income_tax_instrument()` has no row — the
    /// Local Tax Act is not a rate — and is returned unconditionally on every
    /// draft, which is how it came to sit at enforcement 2026-07-01 while both
    /// that loop and the DB's
    /// `CHECK (effective_from >= enforced_on)` stayed green through a January
    /// pay date. This test needs no enumeration: it sweeps the year, builds the
    /// draft, and checks every instrument in the value returned. A new
    /// unconditional instrument is covered the day it is added.
    #[test]
    fn no_instrument_the_draft_emits_post_dates_the_pay_date_it_is_emitted_on() {
        let mut days_covered = 0;
        let mut pay_date = date!(2026 - 01 - 01);
        while pay_date < date!(2027 - 01 - 01) {
            // Dates the engine refuses outright emit nothing, so there is
            // nothing to check; `days_covered` keeps that from passing vacuously.
            if let Ok(draft) = build_statutory_insurance_draft(&StatutoryInsuranceInput {
                pay_date,
                monthly_remuneration_won: 3_000_000,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            }) {
                days_covered += 1;
                let emitted = draft
                    .components
                    .iter()
                    .flat_map(|component| [Some(component.instrument), component.share_instrument])
                    .chain(draft.not_computed.iter().map(|row| Some(row.instrument)))
                    .chain(std::iter::once(Some(draft.minimum_wage.instrument)))
                    .flatten();
                for instrument in emitted {
                    assert!(
                        citation_applies_on(instrument, pay_date),
                        "지급일 {pay_date}의 초안이 {}에 시행된 문서({} {} {})를 인용한다",
                        instrument.enforced_on,
                        instrument.name_ko,
                        instrument.promulgation_ko,
                        instrument.article_ko,
                    );
                }
            }
            pay_date = pay_date.next_day().expect("2026 has a next day");
        }
        assert_eq!(days_covered, 365, "every pay date must resolve its Annex");
    }

    #[test]
    fn minimum_wage_on_2027_01_01_returns_2027_gosi_figures_and_promulgation() {
        let rate = minimum_wage_on(date!(2027 - 01 - 01)).unwrap();
        assert_eq!(rate.hourly_won, 10_700);
        assert_eq!(rate.daily_8h_won, 85_600);
        assert_eq!(rate.monthly_209h_won, 2_236_300);
        assert!(
            rate.instrument
                .promulgation_ko
                .contains("고용노동부고시 제2026-60호")
        );
    }

    #[test]
    fn minimum_wage_on_2026_12_31_retains_2026_hourly_rate() {
        let rate = minimum_wage_on(date!(2026 - 12 - 31)).unwrap();
        assert_eq!(rate.hourly_won, 10_320);
    }

    #[test]
    fn minimum_wage_rates_are_contiguous_through_2027_12_31() {
        let rates = minimum_wage_rates();
        for pair in rates.windows(2) {
            assert_eq!(pair[0].period.to_exclusive, Some(pair[1].period.from));
        }
        assert!(minimum_wage_on(date!(2027 - 12 - 31)).is_ok());
    }

    #[test]
    fn minimum_wage_hint_source_resolves_mid_2027() {
        assert!(minimum_wage_on(date!(2027 - 06 - 30)).is_ok());
    }

    #[test]
    fn every_minimum_wage_row_satisfies_daily_8h_and_monthly_209h_identities() {
        for row in minimum_wage_rates() {
            assert_eq!(row.daily_8h_won, row.hourly_won * 8);
            assert_eq!(row.monthly_209h_won, row.hourly_won * 209);
        }
    }
}
