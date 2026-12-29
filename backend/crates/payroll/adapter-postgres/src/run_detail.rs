// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

#[path = "run_detail_earnings.rs"]
mod earnings;
#[path = "run_detail_rows.rs"]
mod rows;
pub(crate) use rows::fetch_run_row;
use rows::{escape_like, fetch_filtered_lines_in_tx, filtered_totals_in_tx};

use crate::{
    DEFAULT_LIMIT, MAX_LIMIT, PayrollRunSummary, PgPayrollError, lifecycle, run_summary_from_row,
};

/// A scoped register has independently granted sites and (department, site)
/// pairs. Only the tenant-wide path may omit the scope entirely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegisterScope {
    pub workplaces: Vec<Uuid>,
    pub departments: std::collections::BTreeMap<Uuid, Uuid>,
}

/// Optional line-level filter predicates for `GET /api/v1/payroll/runs/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunDetailFilter<'a> {
    pub scope: Option<&'a RegisterScope>,
    pub missing_bank_only: bool,
    pub attention_only: bool,
    pub q: Option<&'a str>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PayrollRunDetail {
    pub scope_limited: bool,
    pub run: PayrollRunSummary,
    /// The run as these figures state it: a decision names it, and one that changed since is refused.
    pub decision_version: Option<String>,
    pub legal_basis: Value,
    pub source_summary: Value,
    pub lines: Vec<PayrollLineSummary>,
    pub lines_total: i64,
    pub lines_limit: i64,
    pub lines_offset: i64,
    pub missing_bank_account_count: i64,
    pub exceptions_open: i64,
    pub exceptions_total: i64,
    /// Overtime that was confirmed and that the run's last calculation pays nothing for.
    pub overtime_without_pay: Option<lifecycle::overtime_pay::OvertimeWithoutPay>,
    /// Every line the reader may see, whatever the filters keep: what a decision reads.
    pub calculation: Option<lifecycle::RunCalcSummary>,
    /// Exactly the lines of `lines_total`. Follows the filters, so never a decision's figure.
    pub lines_calculation: LinesCalcSummary,
    pub disbursement: Option<lifecycle::Disbursement>,
    /// What the bank transfer file pays and leaves unpaid, once the run is approved.
    pub bank_transfer: Option<crate::exports::BankTransferSummary>,
    pub payslip_delivery: Option<lifecycle::PayslipDeliverySummary>,
    /// The run's status admits recording or withdrawing adjustments.
    pub can_record_retro: bool,
    /// The run's status admits the wage ledger and bank transfer exports.
    pub can_export: bool,
    /// The run goes back to calculation (see `withdraw_refusal_in_tx`).
    pub can_withdraw: bool,
}

/// Totals are `None` unless every one of the lines calculated, as in `RunCalcSummary`.
#[derive(Debug, Clone, Serialize)]
pub struct LinesCalcSummary {
    pub calculated_lines: i64,
    pub blocked_lines: i64,
    pub total_gross_won: Option<i64>,
    pub total_deductions_won: Option<i64>,
    pub total_net_won: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayrollLineDeduction {
    pub code: String,
    pub label_ko: String,
    pub amount_won: i64,
    pub source_url: String,
    /// The reason the dates on file give for taking nothing, such as `NEXT_MONTH`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub none_because: Option<String>,
    /// The wish by which a pension nobody owes is taken: `FIRST_MONTH` or `AFTER_60`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_wish: Option<String>,
    /// The pension if somebody over 60 goes on, while nobody has said whether they do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues_won: Option<i64>,
}

/// One employee's readiness/staging row for a run, plus optional calculation
/// figures once a draft calculation row exists.
#[derive(Debug, Clone, Serialize)]
pub struct PayrollLineSummary {
    pub id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_number: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub employer_contributions: Option<serde_json::Value>,
    pub employee_display_name: String,
    pub employee_company: String,
    pub org_unit: Option<String>,
    pub position: Option<String>,
    pub work_days: Option<f64>,
    pub paid_holiday_days: Option<f64>,
    /// Rounded to two decimals; kept for older readers. Use the `*_minutes` fields.
    pub regular_hours: Option<f64>,
    pub overtime_hours: Option<f64>,
    pub night_hours: Option<f64>,
    pub holiday_hours: Option<f64>,
    pub regular_minutes: Option<i64>,
    pub overtime_minutes: Option<i64>,
    pub night_minutes: Option<i64>,
    pub holiday_minutes: Option<i64>,
    /// Where the line's time came from: `CLOSED_ATTENDANCE`, which wins, or `IMPORT`.
    pub time_source: String,
    pub leave_used: Option<f64>,
    pub leave_remaining: Option<f64>,
    pub gross_pay_source_present: bool,
    pub net_pay_source_present: bool,
    pub bank_account_registered: bool,
    pub nts_tax_row_status: String,
    pub calculation_status: String,
    pub blockers: Value,
    /// Source cells that could not be read: noted, never holding the line.
    pub notices: Value,
    pub calculation_version: Option<i32>,
    pub wage_source_revision: Option<i32>,
    pub wage_source_ref: Option<String>,
    pub overtime_reconciled: bool,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earning_items: Option<Vec<earnings::EarningReview>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retro_adjustment_won: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wage_source_kind: Option<String>,
    pub provisional: bool,
    pub provisional_rate_codes: Vec<String>,
    pub taxable_won: Option<i64>,
    pub gross_won: Option<i64>,
    pub deductions: Option<Vec<PayrollLineDeduction>>,
    pub total_deductions_won: Option<i64>,
    pub net_won: Option<i64>,
    pub tax_table_version: Option<String>,
}

/// Query logic behind [`crate::PgPayrollStore::get_run`]; see
/// [`crate::list_runs_in_tx`] on why this takes an already-armed `tx` rather
/// than owning its own transaction.
pub async fn get_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_limit: Option<i64>,
    lines_offset: Option<i64>,
) -> Result<Option<PayrollRunDetail>, PgPayrollError> {
    get_run_with_filter_in_tx(
        tx,
        run_id,
        lines_limit,
        lines_offset,
        &RunDetailFilter::default(),
    )
    .await
}

pub async fn get_run_filtered_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_limit: Option<i64>,
    lines_offset: Option<i64>,
    missing_bank_only: bool,
    q: Option<&str>,
) -> Result<Option<PayrollRunDetail>, PgPayrollError> {
    let filter = RunDetailFilter {
        missing_bank_only,
        q,
        ..RunDetailFilter::default()
    };
    get_run_with_filter_in_tx(tx, run_id, lines_limit, lines_offset, &filter).await
}

pub async fn get_run_with_filter_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_limit: Option<i64>,
    lines_offset: Option<i64>,
    filter: &RunDetailFilter<'_>,
) -> Result<Option<PayrollRunDetail>, PgPayrollError> {
    let lines_limit = lines_limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let lines_offset = lines_offset.unwrap_or(0).max(0);
    let search_pattern = filter
        .q
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(escape_like);

    let Some(run_row) = fetch_run_row(tx, run_id).await? else {
        return Ok(None);
    };
    let mut run = run_summary_from_row(&run_row)?;
    let scope = filter.scope.map(sqlx::types::Json);
    let scoped = scope.is_some();
    let legal_basis: Value = run_row.try_get("legal_basis")?;
    let mut source_summary: Value = run_row.try_get("source_summary")?;
    if !scoped
        && run.kind.as_deref() == Some("EXIT_SETTLEMENT")
        && let Some(statement) =
            crate::pay_groups::exit_statement::review_statement(tx, run_id).await?
    {
        source_summary["exit_payment_statement"] = statement;
    }

    let counts_row = sqlx::query(
        "SELECT COUNT(*)::bigint AS run_lines_total, \
                COUNT(*) FILTER (WHERE NOT EXISTS ( \
                  SELECT 1 FROM employee_bank_accounts b \
                   WHERE b.org_id = l.org_id AND b.employee_id = l.employee_id \
                     AND b.reported_at IS NULL))::bigint \
                  AS missing_bank_account_count \
         FROM payroll_draft_lines l WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
           AND ($2::jsonb IS NULL OR l.id IN (
             SELECT line_id FROM payroll_register_lines($1,$2)
           ))",
    )
    .bind(run_id)
    .bind(scope)
    .fetch_one(tx.as_mut())
    .await?;
    let run_lines_total: i64 = counts_row.try_get("run_lines_total")?;
    let missing_bank_account_count: i64 = counts_row.try_get("missing_bank_account_count")?;

    if scoped && run_lines_total == 0 {
        return Ok(None);
    }
    // Read before the figures: a change between the two reads makes the version old, never the figures.
    let decision_version = if scoped {
        None
    } else {
        let org = run_row.try_get("org_id")?;
        crate::approval_steps::load_payroll_decision_version_in_tx(tx, org, run_id).await?
    };
    let (lines_total, lines_calculation) =
        filtered_totals_in_tx(tx, run_id, filter, search_pattern.as_deref()).await?;
    let lines = fetch_filtered_lines_in_tx(
        tx,
        run_id,
        lines_limit,
        lines_offset,
        filter,
        search_pattern.as_deref(),
    )
    .await?;

    let calculation =
        lifecycle::register_calc_summary_in_tx(tx, run_id, run_lines_total, filter.scope).await?;
    let ((exceptions_open, exceptions_total), disbursement, payslip_delivery) = if let Some(scope) =
        scope
    {
        run.restrict_to_register();
        source_summary = serde_json::json!({});
        let counts = sqlx::query_as::<_, (i64, i64)>(concat!(
                "WITH mine AS MATERIALIZED (SELECT line_id, employee_id FROM payroll_register_lines($1,$2))
                 SELECT COUNT(*) FILTER (WHERE ex.status = 'OPEN'), COUNT(*)
                 FROM payroll_run_exceptions ex WHERE ex.run_id = $1
                   AND (ex.line_id IN (SELECT line_id FROM mine)
                        OR (ex.line_id IS NULL AND ex.employee_id IN (SELECT employee_id FROM mine))) AND ",
                lifecycle::of_a_line_on_the_run!(),
            )).bind(run_id).bind(scope).fetch_one(tx.as_mut()).await?;
        (counts, None, None)
    } else {
        (
            lifecycle::exception_counts_in_tx(tx, run_id).await?,
            lifecycle::get_disbursement_in_tx(tx, run_id).await?,
            lifecycle::payslip_delivery_in_tx(tx, run_id, None, None)
                .await?
                .filter(|summary| summary.issued > 0),
        )
    };

    let can_record_retro = crate::retro::RETRO_EDITABLE_STATUSES.contains(&run.status.as_str());
    let can_export = crate::exports::EXPORTABLE_STATUSES.contains(&run.status.as_str());
    let can_withdraw = matches!(run.status.as_str(), "REJECTED" | "SUBMITTED")
        && lifecycle::withdraw_refusal_in_tx(tx, run_id, &run.status)
            .await?
            .is_none();
    let bank_transfer = if can_export && !scoped {
        let batch = crate::exports::load_bank_transfer_batch_in_tx(tx, run_id).await?;
        // Once a file went to the bank, the card reads that file, not the accounts as they stand.
        let submitted: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT submitted_transfer FROM payroll_disbursements \
              WHERE run_id = $1 AND status IN ('SUBMITTED_TO_BANK', 'PAID')",
        )
        .bind(run_id)
        .fetch_optional(tx.as_mut())
        .await?
        .flatten();
        Some(match submitted {
            Some(file) => batch.summary_after(&file)?,
            None => batch.summary()?,
        })
    } else {
        None
    };
    Ok(Some(PayrollRunDetail {
        scope_limited: scoped,
        run,
        decision_version,
        legal_basis: if scoped {
            serde_json::json!({})
        } else {
            legal_basis
        },
        source_summary,
        lines,
        lines_total,
        lines_limit,
        lines_offset,
        missing_bank_account_count,
        exceptions_open,
        exceptions_total,
        overtime_without_pay: if scoped {
            None
        } else {
            lifecycle::overtime_pay::without_pay_in_tx(tx, run_id).await?
        },
        calculation,
        lines_calculation,
        disbursement,
        bank_transfer,
        payslip_delivery,
        can_record_retro: !scoped && can_record_retro,
        can_export: !scoped && can_export,
        can_withdraw: !scoped && can_withdraw,
    }))
}
