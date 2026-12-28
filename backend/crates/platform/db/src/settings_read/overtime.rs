// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{SettingKey, SettingScope, SettingValue, db_error, load_rows_in_tx, resolve_loaded};
use console_kernel_core::{KernelError, OrgId, Timestamp};
use console_settings_domain::OverrideRow;
use sqlx::PgConnection;
use time::{Date, macros::offset};
use uuid::Uuid;

/// Which of somebody's days ask for an approval of overtime, as known at a cutoff.
#[derive(Debug)]
pub struct OvertimeRule {
    chain: Vec<SettingScope>,
    rows: Vec<OverrideRow>,
    confirmed_on: Option<Date>,
    as_of: Timestamp,
}

impl OvertimeRule {
    /// # Errors
    /// `setting_scope_unknown` for an entity without a scope; internal on a query failure.
    pub async fn load(
        conn: &mut PgConnection,
        org: OrgId,
        entity: Option<Uuid>,
        as_of: Timestamp,
    ) -> Result<Self, KernelError> {
        let key = SettingKey::AttendanceOvertimeRecognition;
        let (chain, mut rows) = load_rows_in_tx(&mut *conn, org, &[key], entity).await?;
        let chain_ids: Vec<Uuid> = chain.iter().map(|s| s.id).collect();
        let confirmed_on = sqlx::query_scalar(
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
        Ok(Self {
            chain,
            rows: rows.remove(&key).unwrap_or_default(),
            confirmed_on,
            as_of,
        })
    }

    /// Whether the work rules were confirmed before `date`: the approval rule holds from the day after.
    #[must_use]
    pub fn is_confirmed(&self, date: Date) -> bool {
        self.confirmed_on.is_some_and(|confirmed| confirmed < date)
    }

    /// A day goes by the setting in force when it began, so a change never reaches back over the days
    /// already worked. Without a confirmation nothing asks for an approval.
    ///
    /// # Errors
    /// Internal when the setting does not resolve.
    pub fn needs_approval(&self, date: Date) -> Result<bool, KernelError> {
        if !self.is_confirmed(date) {
            return Ok(false);
        }
        let began = date.midnight().assume_offset(offset!(+9)).min(self.as_of);
        let key = SettingKey::AttendanceOvertimeRecognition;
        resolve_loaded(key, &self.rows, &self.chain, began)
            .map(|resolved| resolved.value != SettingValue::Code("recorded"))
            .map_err(|e| KernelError::internal(e.to_string()))
    }
}

/// `"approval"` or `"recorded"`: how `entity`'s overtime on `work_date` is recognized.
///
/// # Errors
/// As [`OvertimeRule::load`].
pub async fn resolve_overtime_recognition_on_date_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    entity: Option<Uuid>,
    work_date: Date,
    as_of: Timestamp,
) -> Result<&'static str, KernelError> {
    let rule = OvertimeRule::load(conn, org, entity, as_of).await?;
    Ok(if rule.needs_approval(work_date)? {
        "approval"
    } else {
        "recorded"
    })
}
