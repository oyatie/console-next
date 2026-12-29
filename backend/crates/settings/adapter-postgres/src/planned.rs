// SPDX-License-Identifier: LicenseRef-Proprietary
//! Changes that have not started yet: who planned them, taking them back, and the loosenings the
//! others who may change settings are shown until they start.

use crate::read::{EffectiveSetting, db_error};
use crate::{PgSettingsError, PgSettingsStore, lock_key};
use console_kernel_core::{AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext};
use console_platform_db::with_audits;
use console_settings_application::{Actor, ChangeFacts, cancel_planned, planned::planned_gone};
use console_settings_domain::{Direction, OverrideRow, SettingKey, direction};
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
           JOIN person_accounts_current u ON u.org_id = o.org_id AND u.id = o.set_by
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
    /// Its scope and the scopes above it: who may change it there reads it.
    pub resource_entities: Vec<Uuid>,
    pub created_at: Timestamp,
    pub effective_from: Timestamp,
    pub set_by_name: String,
}

/// The loosenings not started yet that somebody other than `reader` planned, the soonest first: looser
/// than the value in force now or than the one in force when they start, as the change was judged. The
/// stored direction compares with the latter only, which another planned value may have hidden or which
/// may have been taken back since. A place closed since has nobody left whom the change would reach, and
/// nobody was ever reached through a workplace's own unit.
///
/// # Errors
/// Internal on a query failure.
pub async fn planned_loosenings_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    reader: Uuid,
) -> Result<Vec<PlannedLoosening>, KernelError> {
    type Row = (
        Uuid,
        String,
        Option<Uuid>,
        Vec<Uuid>,
        serde_json::Value,
        Vec<Option<serde_json::Value>>,
        Timestamp,
        Timestamp,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT o.id, o.key, o.scope_entity_id,
                chain.ids, o.value,
                ARRAY(SELECT (SELECT p.value FROM tenant_setting_overrides p
                               WHERE p.org_id = $1 AND p.key = o.key AND p.id <> o.id AND p.effective_from <= t.at
                                 AND (p.scope_entity_id IS NULL OR p.scope_entity_id = ANY(chain.ids))
                               ORDER BY array_position(chain.ids, p.scope_entity_id) NULLS LAST, p.effective_from DESC
                               LIMIT 1)
                        FROM (VALUES (now()), (o.effective_from)) t(at)),
                o.created_at, o.effective_from, u.display_name
           FROM tenant_setting_overrides o
           JOIN person_accounts_current u ON u.org_id = o.org_id AND u.id = o.set_by
          CROSS JOIN LATERAL (
                SELECT ARRAY(SELECT c.scope_id FROM setting_scope_chain($1, o.scope_entity_id) c
                              ORDER BY c.seq) AS ids) chain
          WHERE o.org_id = $1 AND o.effective_from > now() AND o.set_by <> $2
            AND (o.scope_entity_id IS NULL OR o.scope_entity_id = ANY(chain.ids))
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
            |(
                id,
                key,
                scope_entity_id,
                resource_entities,
                value,
                in_force,
                created_at,
                effective_from,
                set_by_name,
            )| {
                let key: SettingKey = key.parse().ok()?;
                let def = key.def();
                let value = def.parse(&value)?;
                let looser = in_force.into_iter().any(|raw| {
                    let before = raw.and_then(|raw| def.parse(&raw)).or(def.default);
                    direction(key, before, value) == Direction::Loosen
                });
                looser.then_some(PlannedLoosening {
                    id,
                    key,
                    scope_entity_id,
                    resource_entities,
                    created_at,
                    effective_from,
                    set_by_name,
                })
            },
        )
        .collect())
}
