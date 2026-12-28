// SPDX-License-Identifier: LicenseRef-Proprietary
//! Persistence for retroactive pay and provisional-rate settlement adjustments
//! (`payroll_retro_adjustments`).

#[path = "retro_invalidation.rs"]
mod invalidation;
#[path = "retro_settlement.rs"]
mod settlement;
#[path = "retro_withdrawal.rs"]
mod withdrawal;

use console_payroll_domain::retro::{RetroDelta, RetroTotals, validate_source_period};
use console_payroll_domain::{DeductionCode, PremiumShare};
use invalidation::row_to_retro;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

pub const ADJUSTMENT_KIND_RETRO: &str = "RETRO";
/// Run statuses in which adjustments may be recorded or withdrawn.
pub const RETRO_EDITABLE_STATUSES: [&str; 5] = [
    "STAGED",
    "BLOCKED_LEGAL_GATE",
    "READY_FOR_REVIEW",
    "ATTENDANCE_CLOSED",
    "CALCULATED",
];
pub const ADJUSTMENT_KIND_PROVISIONAL_SETTLEMENT: &str = "PROVISIONAL_SETTLEMENT";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RetroAdjustmentKind {
    #[default]
    Retro,
    ProvisionalSettlement,
}

impl RetroAdjustmentKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Retro => ADJUSTMENT_KIND_RETRO,
            Self::ProvisionalSettlement => ADJUSTMENT_KIND_PROVISIONAL_SETTLEMENT,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRetroAdjustmentInput {
    pub employee_id: Uuid,
    #[serde(default)]
    pub adjustment_kind: RetroAdjustmentKind,
    pub source_period: String,
    /// The last month retro pay covers, from `source_period`; required for `RETRO`.
    #[serde(default)]
    pub source_period_end: Option<String>,
    pub reason: String,
    #[serde(default)]
    pub delta_base_won: i64,
    #[serde(default)]
    pub delta_overtime_won: i64,
    #[serde(default)]
    pub delta_other_taxable_won: i64,
    #[serde(default)]
    pub delta_nontaxable_won: i64,
    /// A settlement: the run whose provisional difference it settles. Optional
    /// when the person has exactly one calculated run for the source period.
    #[serde(default)]
    pub source_run_id: Option<Uuid>,
    /// Withdraws this earlier adjustment of the same run by its exact reversal.
    #[serde(default)]
    pub withdraws_adjustment_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetroAdjustmentRow {
    pub id: Uuid,
    pub run_id: Uuid,
    pub employee_id: Uuid,
    pub adjustment_kind: String,
    pub employee_display_name: String,
    pub employee_number: Option<String>,
    pub source_period: String,
    /// The last month covered; `None` is the one month `source_period`.
    pub source_period_end: Option<String>,
    pub reason: String,
    pub delta_base_won: i64,
    pub delta_overtime_won: i64,
    pub delta_other_taxable_won: i64,
    pub delta_nontaxable_won: i64,
    pub total_gross_delta_won: i64,
    pub source_run_id: Option<Uuid>,
    pub withdraws_adjustment_id: Option<Uuid>,
    /// A later row of this run withdrew this adjustment.
    pub withdrawn: bool,
    pub created_by: Uuid,
    #[serde(with = "console_kernel_core::timestamp")]
    pub created_at: OffsetDateTime,
}

/// Why a line owes none of its month's pension, or none of its health and long-term care premiums.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unowed {
    pub pension: Option<&'static str>,
    pub health: Option<&'static str>,
    /// The pension is taken all the same, because the person asked for it: [`FIRST_MONTH`] or [`AFTER_60`].
    pub by_wish: Option<&'static str>,
    /// Over 60, and nobody has said whether they go on: their pay states a pension base, or they did until 65.
    pub undecided: bool,
}

pub const FIRST_MONTH: &str = "FIRST_MONTH";
/// Whoever goes on after 60 pays the whole premium.
pub const AFTER_60: &str = "AFTER_60";

impl Unowed {
    pub(crate) const fn because(self, code: DeductionCode) -> Option<&'static str> {
        match code {
            DeductionCode::NationalPension => self.pension,
            DeductionCode::HealthInsurance | DeductionCode::LongTermCare => self.health,
            _ => None,
        }
    }

    pub(crate) fn share(self, code: DeductionCode) -> PremiumShare {
        if self.because(code).is_some() {
            PremiumShare::Nothing
        } else if self.by_wish == Some(AFTER_60) && code == DeductionCode::NationalPension {
            PremiumShare::Whole
        } else {
            PremiumShare::Own
        }
    }
}

/// Separate per-employee totals so `PROVISIONAL_SETTLEMENT` lines are never
/// folded into the four major social-insurance remuneration basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EmployeeRunAdjustments {
    pub retro: RetroTotals,
    pub provisional_settlement_won: i64,
    /// Source months whose net taxable retro is not zero.
    pub taxable_source_months: usize,
    /// The month's premiums that this pay does not owe.
    pub unowed: Unowed,
}

/// The run's adjustments, less a settlement drawn on a run outside `source_groups` (the pay groups the reader may
/// see), which reads as no adjustment at all.
pub async fn list_retro_adjustments_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    source_groups: &[Uuid],
) -> Result<Vec<RetroAdjustmentRow>, LifecycleError> {
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM payroll_draft_runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(tx.as_mut())
            .await?;
    if exists.is_none() {
        return Err(LifecycleError::NotFound);
    }
    let rows = sqlx::query(
        r#"
        SELECT r.id, r.run_id, r.employee_id, r.adjustment_kind,
               COALESCE(l.employee_display_name, console_employee_facts(r.org_id, r.employee_id)->>'legal_name', '') AS employee_display_name,
               e.employee_number,
               r.source_period, r.source_period_end, r.reason,
               r.delta_base_won, r.delta_overtime_won,
               r.delta_other_taxable_won, r.delta_nontaxable_won,
               r.source_run_id, r.withdraws_adjustment_id,
               EXISTS (SELECT 1 FROM payroll_retro_adjustments w
                       WHERE w.org_id = r.org_id AND w.withdraws_adjustment_id = r.id) AS withdrawn,
               r.created_by, r.created_at
        FROM payroll_retro_adjustments r
        LEFT JOIN employees e ON e.org_id = r.org_id AND e.id = r.employee_id
        LEFT JOIN payroll_draft_lines l
          ON l.org_id = r.org_id AND l.run_id = r.run_id AND l.employee_id = r.employee_id
         AND l.calculation_status <> 'VOID'
        WHERE r.run_id = $1
          AND (r.source_run_id IS NULL OR EXISTS (
            SELECT 1 FROM payroll_draft_runs src WHERE src.org_id = r.org_id AND src.id = r.source_run_id
              AND (src.pay_group_id IS NULL OR src.pay_group_id = ANY($2))))
        ORDER BY r.created_at DESC, r.id DESC
        "#,
    )
    .bind(run_id)
    .bind(source_groups)
    .fetch_all(tx.as_mut())
    .await?;

    rows.iter().map(row_to_retro).collect()
}

pub async fn create_retro_adjustment_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    actor_user_id: Uuid,
    input: CreateRetroAdjustmentInput,
) -> Result<RetroAdjustmentRow, LifecycleError> {
    let head: Option<(String, String)> = sqlx::query_as(
        "SELECT status, to_char(period_end, 'YYYY') \
         FROM payroll_draft_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some((status, run_year)) = head else {
        return Err(LifecycleError::NotFound);
    };
    // The run row lock above also serializes withdrawals and settlements of one run.
    if !RETRO_EDITABLE_STATUSES.contains(&status.as_str()) {
        return Err(LifecycleError::InvalidState(format!(
            "cannot record retroactive adjustments while run status is {status}"
        )));
    }
    let adjustment_kind = input.adjustment_kind.as_str().to_owned();
    let source_period = validate_source_period(&input.source_period)
        .map_err(|err| LifecycleError::Validation(err.message))?
        .to_owned();
    let reason = input.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(LifecycleError::Validation(
            "reason must be between 1 and 500 characters".into(),
        ));
    }
    let typed = RetroDelta {
        delta_base_won: input.delta_base_won,
        delta_overtime_won: input.delta_overtime_won,
        delta_other_taxable_won: input.delta_other_taxable_won,
        delta_nontaxable_won: input.delta_nontaxable_won,
    };
    // The target run's access does not reach a source run in another pay group: a settlement, and the withdrawal of
    // one, draw only on runs the operator may manage now.
    let source_groups = if input.adjustment_kind == RetroAdjustmentKind::ProvisionalSettlement
        || input.withdraws_adjustment_id.is_some()
    {
        let org = console_kernel_core::OrgId::from_uuid(org_id);
        let facts =
            console_platform_authz::cedar_pbac::visible::load_facts(tx, org, actor_user_id).await?;
        crate::pay_groups::manageable_pay_groups_in_tx(tx, &facts, org)
            .await?
            .ok_or(LifecycleError::NotFound)?
    } else {
        Vec::new()
    };
    if let Some(original) = input.withdraws_adjustment_id {
        let planned =
            withdrawal::plan_in_tx(tx, run_id, original, &input, typed, &source_groups).await?;
        return insert_in_tx(
            tx,
            (org_id, run_id, actor_user_id, status.as_str()),
            planned,
            reason,
        )
        .await;
    }
    let source_period_end = months::covered_end(&input, &source_period, &run_year)?;
    let (delta, settlement) = if input.adjustment_kind == RetroAdjustmentKind::ProvisionalSettlement
    {
        let derived = settlement::derive_in_tx(
            tx,
            run_id,
            input.employee_id,
            &source_period,
            input.source_run_id,
            &source_groups,
        )
        .await?;
        let typed_won = typed
            .total_gross_delta_won()
            .map_err(|err| LifecycleError::Validation(err.message))?;
        if typed_won != 0 && typed_won != derived.total_won {
            return Err(LifecycleError::Validation(format!(
                "the settlement is {} won, the recorded difference not yet settled; it is not typed",
                derived.total_won
            )));
        }
        (
            RetroDelta {
                delta_base_won: derived.total_won,
                ..RetroDelta::default()
            },
            Some(derived),
        )
    } else {
        (
            typed
                .validate()
                .map_err(|err| LifecycleError::Validation(err.message))?,
            None,
        )
    };
    insert_in_tx(
        tx,
        (org_id, run_id, actor_user_id, status.as_str()),
        Planned {
            employee_id: input.employee_id,
            adjustment_kind,
            source_period,
            source_period_end,
            delta,
            source_run_id: settlement.as_ref().map(|s| s.source_run_id),
            settled_codes: settlement.map(|s| s.codes_json()),
            withdraws_adjustment_id: None,
            needs_active_line: true,
        },
        reason,
    )
    .await
}

/// One adjustment row as it will be written.
struct Planned {
    employee_id: Uuid,
    adjustment_kind: String,
    source_period: String,
    source_period_end: Option<String>,
    delta: RetroDelta,
    source_run_id: Option<Uuid>,
    settled_codes: Option<serde_json::Value>,
    withdraws_adjustment_id: Option<Uuid>,
    /// Only a withdrawal may name someone with no active line in the run.
    needs_active_line: bool,
}

#[path = "retro_insert.rs"]
mod insert;
use insert::insert_in_tx;

#[path = "retro_months.rs"]
mod months;
#[path = "retro_totals.rs"]
mod totals;
pub use totals::retro_totals_by_employee_in_tx;
