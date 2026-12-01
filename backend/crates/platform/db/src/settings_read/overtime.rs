// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{SettingKey, SettingValue, db_error, load_rows_in_tx, resolve_loaded};
use console_kernel_core::{KernelError, OrgId, Timestamp};
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

/// Evaluates the effective overtime recognition basis on `work_date` for `entity`:
/// if the resolved setting is `"recorded"`, returns `"recorded"`; if `"approval"`,
/// checks the nearest attestation in the scope chain (or tenant root): dates on or
/// before `confirmed_on` (or with no attestation yet) evaluate as `"recorded"`,
/// switching to `"approval"` starting the day after `confirmed_on`.
pub async fn resolve_overtime_recognition_on_date_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    entity: Option<Uuid>,
    work_date: Date,
    as_of: Timestamp,
) -> Result<&'static str, KernelError> {
    let confirmed = overtime_approval_after_in_tx(conn, org, entity, as_of).await?;
    Ok(if confirmed.is_some_and(|d| work_date > d) {
        "approval"
    } else {
        "recorded"
    })
}

/// The effective approval basis for a roster member begins the day after
/// this confirmation. A missing value keeps the recorded-work basis.
pub async fn overtime_approval_after_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    entity: Option<Uuid>,
    as_of: Timestamp,
) -> Result<Option<Date>, KernelError> {
    let key = SettingKey::AttendanceOvertimeRecognition;
    let (chain, rows_map) = load_rows_in_tx(&mut *conn, org, &[key], entity).await?;
    let rows = rows_map.get(&key).map_or(&[][..], Vec::as_slice);
    let resolved = resolve_loaded(key, rows, &chain, as_of)
        .map_err(|e| KernelError::internal(e.to_string()))?;
    if resolved.value == SettingValue::Code("recorded") {
        return Ok(None);
    }
    let chain_ids: Vec<Uuid> = chain.iter().map(|s| s.id).collect();
    let confirmed_on: Option<Date> = sqlx::query_scalar(
        "SELECT confirmed_on
           FROM overtime_rule_attestations
          WHERE org_id = $1 AND created_at < $3
            AND (scope_entity_id IS NULL OR scope_entity_id = ANY($2))
          ORDER BY array_position($2::uuid[], scope_entity_id) NULLS LAST,
                   confirmed_on DESC, created_at DESC
          LIMIT 1",
    )
    .bind(org.as_uuid())
    .bind(&chain_ids)
    .bind(as_of)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?;

    Ok(confirmed_on)
}
