// SPDX-License-Identifier: LicenseRef-Proprietary
//! Changes that have not started yet: who planned them, taking them back, and the loosenings the
//! others who may change settings are shown until they start.

use crate::read::{EffectiveSetting, db_error};
use crate::{PgSettingsError, PgSettingsStore, lock_key};
use console_kernel_core::{AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext};
use console_platform_db::with_audits;
use console_settings_application::{Actor, ChangeFacts, cancel_planned, planned::planned_gone};
use console_settings_domain::{OverrideRow, SettingKey};
use sqlx::PgConnection;
use std::collections::HashMap;
use uuid::Uuid;

impl PgSettingsStore {
    /// Takes back the planned change `id` of `key` in one audited transaction.
    ///
    /// # Errors
    /// See [`cancel_planned`]; database failures as [`PgSettingsError::Db`].
    pub async fn cancel_planned<A>(
        &self,
        actor: Actor,
        (key, id): (String, Uuid),
        audit: (TraceContext, AuditRequestContext),
        authorize: A,
    ) -> Result<(), PgSettingsError>
    where
        A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send + 'static,
    {
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                lock_key(tx.as_mut(), actor.org, &key).await?;
                let mut port = crate::tx::PgSettingsTx {
                    tx,
                    org: actor.org,
                    write: true,
                    step_up: None,
                };
                cancel_planned(&mut port, authorize, actor, (&key, id), audit)
                    .await
                    .map(|events| ((), events))
                    .map_err(PgSettingsError::from)
            })
        })
        .await
    }
}

pub(crate) async fn planned_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
    id: Uuid,
) -> Result<Option<OverrideRow>, KernelError> {
    let row: Option<(Option<Uuid>, serde_json::Value, Timestamp)> = sqlx::query_as(
        "SELECT scope_entity_id, value, effective_from FROM tenant_setting_overrides
          WHERE org_id = $1 AND key = $2 AND id = $3 AND effective_from > clock_timestamp()",
    )
    .bind(org.as_uuid())
    .bind(key.as_str())
    .bind(id)
    .fetch_optional(conn)
    .await
    .map_err(db_error)?;
    row.map(|(scope_entity_id, value, effective_from)| {
        Ok(OverrideRow {
            id,
            scope_entity_id,
            value: key.def().parse(&value).ok_or_else(|| {
                KernelError::internal("stored setting value does not match its definition")
            })?,
            effective_from,
        })
    })
    .transpose()
}

pub(crate) async fn cancel_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    ids: &[Uuid],
) -> Result<(), KernelError> {
    let cancelled = sqlx::query(
        "DELETE FROM tenant_setting_overrides
          WHERE org_id = $1 AND id = ANY($2) AND effective_from > clock_timestamp()",
    )
    .bind(org.as_uuid())
    .bind(ids)
    .execute(conn)
    .await
    .map_err(db_error)?
    .rows_affected();
    if usize::try_from(cancelled) == Ok(ids.len()) {
        Ok(())
    } else {
        Err(planned_gone())
    }
}

/// Puts the name of who planned it on every planned change of `items`.
pub(crate) async fn name_planners(
    conn: &mut PgConnection,
    org: OrgId,
    items: &mut [EffectiveSetting],
) -> Result<(), KernelError> {
    let ids: Vec<Uuid> = items
        .iter()
        .flat_map(|item| item.scheduled.iter().map(|row| row.id))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let mut names: HashMap<Uuid, String> = sqlx::query_as(
        "SELECT o.id, u.display_name FROM tenant_setting_overrides o
           JOIN users u ON u.org_id = o.org_id AND u.id = o.set_by
          WHERE o.org_id = $1 AND o.id = ANY($2)",
    )
    .bind(org.as_uuid())
    .bind(&ids)
    .fetch_all(conn)
    .await
    .map_err(db_error)?
    .into_iter()
    .collect();
    for row in items.iter_mut().flat_map(|item| &mut item.scheduled) {
        row.set_by_name = names.remove(&row.id);
    }
    Ok(())
}

/// A loosening somebody else planned.
#[derive(Debug, Clone)]
pub struct PlannedLoosening {
    pub id: Uuid,
    pub key: SettingKey,
    pub scope_entity_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub effective_from: Timestamp,
    pub set_by_name: String,
}

/// The loosenings not started yet that somebody other than `reader` planned, the soonest first.
///
/// # Errors
/// Internal on a query failure.
pub async fn planned_loosenings_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    reader: Uuid,
) -> Result<Vec<PlannedLoosening>, KernelError> {
    let rows: Vec<(Uuid, String, Option<Uuid>, Timestamp, Timestamp, String)> = sqlx::query_as(
        "SELECT o.id, o.key, o.scope_entity_id, o.created_at, o.effective_from, u.display_name
           FROM tenant_setting_overrides o
           JOIN users u ON u.org_id = o.org_id AND u.id = o.set_by
          WHERE o.org_id = $1 AND o.effective_from > now() AND o.set_by <> $2
            AND o.direction = 'loosen'
          ORDER BY o.effective_from, o.id",
    )
    .bind(org.as_uuid())
    .bind(reader)
    .fetch_all(conn)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .filter_map(
            |(id, key, scope_entity_id, created_at, effective_from, set_by_name)| {
                Some(PlannedLoosening {
                    id,
                    key: key.parse().ok()?,
                    scope_entity_id,
                    created_at,
                    effective_from,
                    set_by_name,
                })
            },
        )
        .collect())
}
