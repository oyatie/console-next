// SPDX-License-Identifier: LicenseRef-Proprietary
//! Scoped people-reach and worker-favorability impact calculation for settings previews.

use crate::read::db_error;
use console_kernel_core::{KernelError, OrgId, Timestamp};
use console_settings_application::ScopeImpact;
use console_settings_domain::{SettingKey, SettingValue, WorkerFavorable};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Everybody employed today, once: whether the change's scope is above them, whether a more specific
/// value in force at `as_of` keeps the change away, and the value in force for them then.
pub(crate) async fn compute_scope_impact(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
    entity: Option<Uuid>,
    proposed: SettingValue,
    as_of: Timestamp,
) -> Result<ScopeImpact, KernelError> {
    let groups: Vec<(bool, Option<serde_json::Value>, i64)> = sqlx::query_as(
        "WITH overrides AS MATERIALIZED (
            SELECT DISTINCT ON (scope_entity_id) scope_entity_id, value
              FROM tenant_setting_overrides
             WHERE org_id = $1 AND key = $2 AND effective_from <= $4
             ORDER BY scope_entity_id, effective_from DESC
         ), people AS (
            SELECT ($3::uuid IS NULL OR changed.seq IS NOT NULL)
                   AND NOT EXISTS (
                       SELECT 1 FROM unnest(chain.ids) WITH ORDINALITY c(id, seq)
                         JOIN overrides o ON o.scope_entity_id = c.id
                        WHERE changed.seq IS NULL OR c.seq < changed.seq) AS reached,
                   COALESCE((SELECT o.value FROM unnest(chain.ids) WITH ORDINALITY c(id, seq)
                               JOIN overrides o ON o.scope_entity_id = c.id ORDER BY c.seq LIMIT 1),
                            (SELECT o.value FROM overrides o WHERE o.scope_entity_id IS NULL)) AS value
              FROM employees e
             CROSS JOIN LATERAL (
                   SELECT COALESCE(array_agg(s.scope_id ORDER BY s.seq), '{}') AS ids
                     FROM setting_scope_chain($1, e.id) s) chain
             CROSS JOIN LATERAL (SELECT array_position(chain.ids, $3) AS seq) changed
             WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL
               AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)
         )
         SELECT reached, value, count(*) FROM people GROUP BY reached, value",
    )
    .bind(org.as_uuid())
    .bind(key.as_str())
    .bind(entity)
    .bind(as_of)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;

    let def = key.def();
    let mut impact = ScopeImpact::default();
    for (reached, value, people) in groups {
        if !reached {
            impact.out_of_scope_people_count += people;
            continue;
        }
        impact.affected_people_count += people;
        let in_force = value.and_then(|raw| def.parse(&raw)).or(def.default);
        let (Some(from), Some(to)) = (
            in_force.and_then(|value| def.ordinal(value)),
            def.ordinal(proposed),
        ) else {
            continue;
        };
        let worse = match def.worker_favorable {
            WorkerFavorable::Higher => to < from,
            WorkerFavorable::Lower => to > from,
            WorkerFavorable::Neutral => false,
        };
        if worse {
            impact.disfavored_people_count += people;
        }
    }
    Ok(impact)
}

pub(crate) async fn descendant_overrides(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
    entity: Option<Uuid>,
    as_of: Timestamp,
) -> Result<Vec<Uuid>, KernelError> {
    let rows = sqlx::query(
        "SELECT DISTINCT scope_entity_id
           FROM tenant_setting_overrides
          WHERE org_id = $1 AND key = $2 AND effective_from <= $3
            AND scope_entity_id IS NOT NULL
          ORDER BY scope_entity_id",
    )
    .bind(org.as_uuid())
    .bind(key.as_str())
    .bind(as_of)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;

    let mut out = Vec::new();
    for row in rows {
        let candidate: Uuid = row.try_get("scope_entity_id").map_err(db_error)?;
        if Some(candidate) == entity {
            continue;
        }
        let Some(parent) = entity else {
            out.push(candidate);
            continue;
        };
        let under: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM setting_scope_chain($1, $2) WHERE scope_id = $3)",
        )
        .bind(org.as_uuid())
        .bind(candidate)
        .bind(parent)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?;
        if under {
            out.push(candidate);
        }
    }
    Ok(out)
}
