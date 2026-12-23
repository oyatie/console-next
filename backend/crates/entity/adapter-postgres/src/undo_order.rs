// SPDX-License-Identifier: LicenseRef-Proprietary
//! What has to go before a setup batch's undo, for the history to say instead of a refusal:
//! last in, first out. A workplace's undo also takes the empty departments under it, so later
//! departments and workplaces go first by their own undo.

use std::collections::HashMap;

use uuid::Uuid;

use crate::org_tree::heads;
use crate::{PgEntityError, Tx};

/// Department batches of `batches` something still stands in the way of, with what it is.
pub(crate) async fn org_waits(
    tx: &mut Tx<'_>,
    batches: &[Uuid],
) -> Result<HashMap<Uuid, String>, PgEntityError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(concat!(
        "WITH ",
        heads!(),
        ", wrote AS (SELECT b.id AS batch, (s->>'org_unit_id')::uuid AS id, max((s->>'after_version')::bigint) AS version, \
             bool_or(s->>'before' IS NULL) AS made \
           FROM org_setup_batches b, jsonb_array_elements(b.steps) s WHERE b.id = ANY($1) GROUP BY 1, 2), \
         waits AS (SELECT w.batch, CASE \
             WHEN w.made AND EXISTS (SELECT 1 FROM heads h WHERE h.attributes->>'parent_id' = w.id::text \
               AND h.attributes->>'status' IS DISTINCT FROM 'dissolved' \
               AND NOT EXISTS (SELECT 1 FROM wrote o WHERE o.batch = w.batch AND o.id = h.org_unit_id)) THEN 'DEPARTMENTS' \
             WHEN w.made AND EXISTS (SELECT 1 FROM employees e WHERE e.org_unit_id = w.id \
               AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)) THEN 'PEOPLE' \
             WHEN EXISTS (SELECT 1 FROM heads h JOIN org_unit_revisions r ON r.org_unit_id = h.org_unit_id AND r.version = w.version \
               WHERE h.org_unit_id = w.id AND h.version > w.version \
                 AND h.attributes - 'effective_from' IS DISTINCT FROM r.attributes - 'effective_from') THEN 'LATER_CHANGE' \
             END AS reason FROM wrote w) \
         SELECT DISTINCT ON (batch) batch, reason FROM waits WHERE reason IS NOT NULL ORDER BY batch, reason",
    ))
    .bind(batches)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows.into_iter().collect())
}

/// Legal entity · workplace batches of `batches` something still stands in the way of, with what it is.
pub(crate) async fn entity_waits(
    tx: &mut Tx<'_>,
    batches: &[Uuid],
) -> Result<HashMap<Uuid, String>, PgEntityError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(concat!(
        "WITH ",
        heads!(),
        ", wrote AS (SELECT b.id AS batch, (s->>'target_id')::uuid AS id, s->>'target_type' = 'legal_entity' AS entity, \
             (s->>'after_version')::int AS version, COALESCE((s->>'created')::boolean, false) AS made \
           FROM entity_setup_batches b, jsonb_array_elements(b.steps) s WHERE b.id = ANY($1)), \
         waits AS (SELECT w.batch, CASE \
             WHEN w.made AND w.entity AND EXISTS (SELECT 1 FROM workplaces p WHERE p.legal_entity_id = w.id AND p.voided_at IS NULL \
               AND NOT EXISTS (SELECT 1 FROM wrote o WHERE o.batch = w.batch AND o.id = p.id)) THEN 1 \
             WHEN w.made AND EXISTS (SELECT 1 FROM org_unit_placements p WHERE p.valid_to IS NULL AND (p.workplace_id = w.id OR p.legal_entity_id = w.id) \
               AND (NOT p.represents_workplace OR EXISTS (SELECT 1 FROM heads h WHERE h.attributes->>'parent_id' = p.org_unit_id::text \
                 AND h.attributes->>'status' IS DISTINCT FROM 'dissolved'))) THEN 2 \
             WHEN w.made AND (EXISTS (SELECT 1 FROM employment_assignments a WHERE a.superseded_at IS NULL AND (a.workplace_id = w.id OR a.legal_entity_id = w.id)) \
               OR EXISTS (SELECT 1 FROM org_unit_placements p JOIN employees e ON e.org_unit_id = p.org_unit_id \
                 WHERE p.valid_to IS NULL AND (p.workplace_id = w.id OR p.legal_entity_id = w.id) \
                   AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status))) THEN 3 \
             WHEN w.entity AND EXISTS (SELECT 1 FROM legal_entity_revisions r WHERE r.legal_entity_id = w.id AND r.version > w.version) \
               OR NOT w.entity AND EXISTS (SELECT 1 FROM workplace_revisions r WHERE r.workplace_id = w.id AND r.version > w.version) THEN 4 \
             END AS reason FROM wrote w) \
         SELECT batch, (ARRAY['WORKPLACES', 'DEPARTMENTS', 'PEOPLE', 'LATER_CHANGE'])[min(reason)] FROM waits \
         WHERE reason IS NOT NULL GROUP BY batch",
    ))
    .bind(batches)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows.into_iter().collect())
}
