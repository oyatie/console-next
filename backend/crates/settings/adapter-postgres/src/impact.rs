// SPDX-License-Identifier: LicenseRef-Proprietary
//! Scoped people-reach and worker-favorability impact calculation for settings previews.

use crate::read::db_error;
use console_kernel_core::{KernelError, OrgId, Timestamp};
use console_settings_application::ScopeImpact;
use console_settings_domain::{SettingKey, SettingValue, WorkerFavorable};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Everybody employed today, once: whether the change's scope is above them, whether a more specific
/// value in force at `as_of` keeps the change away, and the values in force for them now and then.
/// A change is to somebody's disadvantage when it is worse than either: a value planned in between
/// may still be taken back.
pub(crate) async fn compute_scope_impact(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
    entity: Option<Uuid>,
    proposed: SettingValue,
    as_of: Timestamp,
) -> Result<ScopeImpact, KernelError> {
    let groups: Vec<(bool, Vec<Option<serde_json::Value>>, i64)> = sqlx::query_as(
        "WITH overrides AS MATERIALIZED (
            SELECT DISTINCT ON (t.at_start, o.scope_entity_id) t.at_start, o.scope_entity_id, o.value
              FROM (VALUES (false, clock_timestamp()), (true, $4)) t(at_start, at)
              JOIN tenant_setting_overrides o ON o.org_id = $1 AND o.key = $2 AND o.effective_from <= t.at
             ORDER BY t.at_start, o.scope_entity_id, o.effective_from DESC
         ), people AS (
            SELECT ($3::uuid IS NULL OR changed.seq IS NOT NULL)
                   AND NOT EXISTS (
                       SELECT 1 FROM unnest(chain.ids) WITH ORDINALITY c(id, seq)
                         JOIN overrides o ON o.at_start AND o.scope_entity_id = c.id
                        WHERE changed.seq IS NULL OR c.seq < changed.seq) AS reached,
                   ARRAY(SELECT (SELECT o.value FROM overrides o
                                  WHERE o.at_start = t.at_start
                                    AND (o.scope_entity_id IS NULL OR o.scope_entity_id = ANY(chain.ids))
                                  ORDER BY array_position(chain.ids, o.scope_entity_id) NULLS LAST LIMIT 1)
                           FROM (VALUES (false), (true)) t(at_start)) AS in_force
              FROM employees e
             CROSS JOIN LATERAL (
                   SELECT COALESCE(array_agg(s.scope_id ORDER BY s.seq), '{}') AS ids
                     FROM setting_scope_chain($1, e.id) s) chain
             CROSS JOIN LATERAL (SELECT array_position(chain.ids, $3) AS seq) changed
             WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL
               AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)
         )
         SELECT reached, in_force, count(*) FROM people GROUP BY reached, in_force",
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
    let worse_than = |raw: Option<serde_json::Value>| {
        let in_force = raw.and_then(|raw| def.parse(&raw)).or(def.default);
        let (Some(from), Some(to)) = (
            in_force.and_then(|value| def.ordinal(value)),
            def.ordinal(proposed),
        ) else {
            return false;
        };
        match def.worker_favorable {
            WorkerFavorable::Higher => to < from,
            WorkerFavorable::Lower => to > from,
            WorkerFavorable::Neutral => false,
        }
    };
    for (reached, in_force, people) in groups {
        if !reached {
            impact.out_of_scope_people_count += people;
            continue;
        }
        impact.affected_people_count += people;
        if in_force.into_iter().any(worse_than) {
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
