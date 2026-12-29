// SPDX-License-Identifier: LicenseRef-Proprietary
//! Shared read of the migration-owned statutory register on the caller's connection.
use console_compliance_domain::statutory::filing::FilingRule;
use console_compliance_domain::statutory::{
    Citation, InsuranceLossCode, Insurer, LossReasonGroup, ReleaseDisposition, StatutoryRegister,
    StatutoryRule,
};
pub use console_compliance_domain::statutory::{StatutoryUnit, codes};
use console_kernel_core::KernelError;
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};
use time::Date;

pub async fn load_statutory_register(
    conn: &mut PgConnection,
) -> Result<StatutoryRegister, KernelError> {
    load_register(conn, None, &[]).await
}

/// Retain numeric rules and first filing dates while excluding unrelated archived versions.
pub async fn load_statutory_register_for_dates(
    conn: &mut PgConnection,
    dates: &[Date],
) -> Result<StatutoryRegister, KernelError> {
    load_register(conn, None, dates).await
}

/// Load case dates and their loss-date offsets, preserving first filing dates and numeric rules.
pub async fn load_statutory_register_for_codes(
    conn: &mut PgConnection,
    filing_codes: &[String],
    dates: &[Date],
) -> Result<StatutoryRegister, KernelError> {
    load_register(conn, Some(filing_codes), dates).await
}

async fn load_register(
    conn: &mut PgConnection,
    filing_codes: Option<&[String]>,
    dates: &[Date],
) -> Result<StatutoryRegister, KernelError> {
    let from = dates.iter().min().copied();
    let through = dates.iter().max().copied();
    let rows = sqlx::query(
        // The register holds some two thousand versions with their whole text, and a day needs about a hundred:
        // only keys and offsets are read of them all.
        "WITH firsts AS MATERIALIZED (SELECT code,min(effective_from) AS first_from FROM lifecycle_statutory_rules \
           WHERE filing_rule IS NOT NULL GROUP BY code), \
         offsets AS MATERIALIZED (SELECT min(LEAST(COALESCE((filing_rule->>'loss_offset_days')::int,0),0)) AS lowest, \
           max(GREATEST(COALESCE((filing_rule->>'loss_offset_days')::int,0),0)) AS highest FROM lifecycle_statutory_rules \
           WHERE $1::text[] IS NULL OR filing_rule IS NULL OR code=ANY($1)) \
         SELECT code, effective_from, effective_to_exclusive, unit, value_num, value_den, \
           instrument_ko, article_ko, source_url, release_disposition, review_receipt_ref, filing_rule, trigger_event_kinds \
         FROM lifecycle_statutory_rules r WHERE ($1::text[] IS NULL OR filing_rule IS NULL OR code=ANY($1)) \
           AND ($2::date IS NULL OR filing_rule IS NULL OR (code,effective_from) IN (SELECT code,first_from FROM firsts) \
           OR (effective_from<=$3::date+(SELECT highest FROM offsets) \
             AND (effective_to_exclusive IS NULL OR effective_to_exclusive>$2::date+(SELECT lowest FROM offsets)))) \
         ORDER BY code,effective_from",
    )
    .bind(filing_codes)
    .bind(from)
    .bind(through)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;
    let rules = rows
        .iter()
        .map(rule_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let loss_codes = sqlx::query(
        "SELECT insurer, code, label_ko, reason_group, requires_detail, effective_from, \
                effective_to_exclusive, instrument_ko, article_ko, source_url, \
                release_disposition, review_receipt_ref \
         FROM insurance_loss_codes ORDER BY insurer, code, effective_from",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?
    .iter()
    .map(loss_code_from_row)
    .collect::<Result<Vec<_>, _>>()?;
    let mut filing_rules = Vec::new();
    for row in &rows {
        let Some(Json(mut rule)) = row
            .try_get::<Option<Json<FilingRule>>, _>("filing_rule")
            .map_err(|e| KernelError::validation(e.to_string()))?
        else {
            continue;
        };
        rule.trigger_event_kinds = row.try_get("trigger_event_kinds").map_err(db_error)?;
        filing_rules.push(rule);
    }
    StatutoryRegister::new(rules, loss_codes)?.with_filing_rules(filing_rules)
}

fn citation(row: &PgRow) -> Result<Citation, KernelError> {
    Ok(Citation {
        instrument_ko: row.try_get("instrument_ko").map_err(db_error)?,
        article_ko: row.try_get("article_ko").map_err(db_error)?,
        source_url: row.try_get("source_url").map_err(db_error)?,
    })
}

fn disposition(row: &PgRow) -> Result<ReleaseDisposition, KernelError> {
    let disposition: String = row.try_get("release_disposition").map_err(db_error)?;
    ReleaseDisposition::from_db(
        &disposition,
        row.try_get("review_receipt_ref").map_err(db_error)?,
    )
}

fn rule_from_row(row: &PgRow) -> Result<StatutoryRule, KernelError> {
    let unit: String = row.try_get("unit").map_err(db_error)?;
    Ok(StatutoryRule {
        code: row.try_get("code").map_err(db_error)?,
        effective_from: row.try_get("effective_from").map_err(db_error)?,
        effective_to_exclusive: row.try_get("effective_to_exclusive").map_err(db_error)?,
        unit: StatutoryUnit::from_db_str(&unit)?,
        value_num: row.try_get("value_num").map_err(db_error)?,
        value_den: row.try_get("value_den").map_err(db_error)?,
        citation: citation(row)?,
        disposition: disposition(row)?,
    })
}

fn loss_code_from_row(row: &PgRow) -> Result<InsuranceLossCode, KernelError> {
    let insurer: String = row.try_get("insurer").map_err(db_error)?;
    let group: String = row.try_get("reason_group").map_err(db_error)?;
    Ok(InsuranceLossCode {
        insurer: Insurer::from_db_str(&insurer)?,
        code: row.try_get("code").map_err(db_error)?,
        label_ko: row.try_get("label_ko").map_err(db_error)?,
        group: LossReasonGroup::from_db_str(&group)?,
        requires_detail: row.try_get("requires_detail").map_err(db_error)?,
        effective_from: row.try_get("effective_from").map_err(db_error)?,
        effective_to_exclusive: row.try_get("effective_to_exclusive").map_err(db_error)?,
        citation: citation(row)?,
        disposition: disposition(row)?,
    })
}

fn db_error(error: sqlx::Error) -> KernelError {
    let error = crate::DbError::from(error);
    KernelError::new(error.kind(), error.to_string())
}
