// SPDX-License-Identifier: LicenseRef-Proprietary
//! What stands in the way of a setup batch's undo: last in, first out. The history says it and the
//! undo refuses by it, from the same rows, so the two cannot disagree. A workplace's undo would take
//! the empty departments under it along, so later departments and workplaces go first by their own.

use std::collections::{HashMap, HashSet};

use console_entity_application::{Actor, Target};
use console_entity_domain::{FieldIssue, Refusal};
use console_kernel_core::OrgId;
use uuid::Uuid;

use crate::entity_batch_check::role_facts;
use crate::org_tree::heads;
use crate::{PgEntityError, Tx};

/// In the order they are said, by the rank the queries give.
const REASONS: [&str; 7] = [
    "WORKPLACES",
    "DEPARTMENTS",
    "LATER_CHANGE",
    "PARENT",
    "PEOPLE",
    "RECORDS",
    "OTHER",
];

/// One thing in the way of `batch`, in the order it is said.
#[derive(Debug, sqlx::FromRow)]
struct Block {
    batch: Uuid,
    rank: i32,
    /// The batch's own record it is about.
    record: Uuid,
    /// What a scoped reader has to reach to be told of it.
    place_kind: String,
    place: Uuid,
    /// The later batch, still standing, that put it there.
    by: Option<Uuid>,
}

impl Block {
    fn reason(&self) -> &'static str {
        usize::try_from(self.rank - 1)
            .ok()
            .and_then(|i| REASONS.get(i).copied())
            .unwrap_or("OTHER")
    }
}

/// What the history says of a batch that cannot go back yet.
#[derive(Debug)]
pub(crate) struct Wait {
    pub reason: &'static str,
    /// The batch whose undo clears the way; `None` when no undo surely does.
    pub undo_first: Option<Uuid>,
}

const DEPARTMENT_BLOCKS: &str = concat!(
    "WITH RECURSIVE ",
    heads!(),
    ", later AS MATERIALIZED (SELECT l.id, l.created_at, r.org_unit_id AS unit, r.attributes->>'parent_id' AS under, \
         s->'before'->'attributes'->>'parent_id' AS was_under \
       FROM org_setup_batches l, jsonb_array_elements(l.steps) s JOIN org_unit_revisions r \
         ON r.org_unit_id = (s->>'org_unit_id')::uuid AND r.version = (s->>'after_version')::bigint \
       WHERE l.kind = 'APPLY' AND l.undone_by IS NULL), \
     wrote AS (SELECT b.id AS batch, b.created_at, (s->>'org_unit_id')::uuid AS id, max((s->>'after_version')::bigint) AS version, \
         bool_or(s->>'before' IS NULL) AS made, (array_agg(s->'before'->'attributes'->>'parent_id' ORDER BY n))[1] AS parent \
       FROM org_setup_batches b, jsonb_array_elements(b.steps) WITH ORDINALITY t(s, n) WHERE b.id = ANY($1) GROUP BY 1, 2, 3), \
     up AS (SELECT w.batch, w.id, w.parent AS at, 1 AS depth FROM wrote w WHERE NOT w.made \
       UNION ALL SELECT u.batch, u.id, CASE WHEN o.id IS NULL THEN h.attributes->>'parent_id' ELSE o.parent END, u.depth + 1 \
         FROM up u JOIN heads h ON h.org_unit_id::text = u.at LEFT JOIN wrote o ON o.batch = u.batch AND o.id = h.org_unit_id \
         WHERE u.at <> u.id::text AND u.depth < 64), \
     blocks AS ( \
       SELECT w.batch, w.created_at, 2 AS rank, w.id AS record, h.org_unit_id AS place, w.id::text AS under \
         FROM wrote w JOIN heads h ON h.attributes->>'parent_id' = w.id::text AND h.attributes->>'status' IS DISTINCT FROM 'dissolved' \
         WHERE w.made AND NOT EXISTS (SELECT 1 FROM wrote o WHERE o.batch = w.batch AND o.id = h.org_unit_id) \
       UNION ALL SELECT w.batch, w.created_at, 3, w.id, w.id, NULL \
         FROM wrote w JOIN heads h ON h.org_unit_id = w.id JOIN org_unit_revisions r ON r.org_unit_id = w.id AND r.version = w.version \
         WHERE h.version > w.version AND h.attributes - 'effective_from' IS DISTINCT FROM r.attributes - 'effective_from' \
       UNION ALL SELECT u.batch, w.created_at, 3, u.id, u.id, 'none' FROM up u JOIN wrote w USING (batch, id) WHERE u.at = u.id::text \
       UNION ALL SELECT w.batch, w.created_at, 4, w.id, h.org_unit_id, NULL FROM wrote w JOIN heads h ON h.org_unit_id::text = w.parent \
         WHERE NOT w.made AND h.attributes->>'status' = 'dissolved' \
           AND NOT EXISTS (SELECT 1 FROM wrote o WHERE o.batch = w.batch AND o.id = h.org_unit_id) \
       UNION ALL SELECT w.batch, w.created_at, 5, w.id, w.id, 'none' FROM wrote w WHERE w.made AND EXISTS (SELECT 1 FROM employees e \
         WHERE e.org_unit_id = w.id AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status))) \
     SELECT b.batch, b.rank, b.record, 'unit' AS place_kind, b.place, l.id AS by FROM blocks b \
       LEFT JOIN LATERAL (SELECT l.id, l.created_at FROM later l WHERE l.unit = b.place AND l.created_at > b.created_at \
         AND (b.under IS NULL OR l.under = b.under AND l.was_under IS DISTINCT FROM b.under) \
         ORDER BY l.created_at DESC LIMIT 1) l ON true \
       ORDER BY b.batch, b.rank, l.created_at DESC NULLS LAST",
);

/// A later version of a record stands in the way unless its batch was undone or an undo wrote it.
const RECORD_BLOCKS: &str = concat!(
    "WITH ",
    heads!(),
    ", steps AS MATERIALIZED (SELECT b.id AS batch, b.created_at, b.undone_by, (s->>'target_id')::uuid AS id, \
         s->>'target_type' = 'legal_entity' AS entity, (s->>'after_version')::int AS version, \
         COALESCE((s->>'created')::boolean, false) AS made \
       FROM entity_setup_batches b, jsonb_array_elements(b.steps) s WHERE b.kind = 'APPLY'), \
     wrote AS (SELECT batch, created_at, id, entity, max(version) AS version, bool_or(made) AS made \
       FROM steps WHERE batch = ANY($1) GROUP BY 1, 2, 3, 4), \
     pins AS (SELECT b.id AS batch, b.created_at, b.undone_by, (p->>'legal_entity_id')::uuid AS id, p->'after' AS after \
       FROM entity_setup_batches b, jsonb_array_elements(b.roles) p WHERE b.kind = 'APPLY'), \
     later AS MATERIALIZED (SELECT batch AS by, created_at, CASE WHEN made THEN 'made' ELSE 'wrote' END AS did, id, NULL::text AS under \
         FROM steps WHERE undone_by IS NULL \
       UNION ALL SELECT batch, created_at, 'roles', id, NULL FROM pins WHERE undone_by IS NULL \
       UNION ALL SELECT l.id, l.created_at, 'placed', r.org_unit_id, r.attributes->>'parent_id' \
         FROM org_setup_batches l, jsonb_array_elements(l.steps) s JOIN org_unit_revisions r \
           ON r.org_unit_id = (s->>'org_unit_id')::uuid AND r.version = (s->>'after_version')::bigint \
         WHERE l.kind = 'APPLY' AND l.undone_by IS NULL \
           AND s->'before'->'attributes'->>'parent_id' IS DISTINCT FROM r.attributes->>'parent_id'), \
     versions AS (SELECT w.batch, w.id, r.version, r.reason_code FROM wrote w JOIN legal_entity_revisions r ON w.entity AND r.legal_entity_id = w.id \
       UNION ALL SELECT w.batch, w.id, r.version, r.reason_code FROM wrote w JOIN workplace_revisions r ON NOT w.entity AND r.workplace_id = w.id), \
     sites AS (SELECT w.batch, w.created_at, w.id, p.org_unit_id, p.represents_workplace AS own FROM wrote w \
       JOIN org_unit_placements p ON p.valid_to IS NULL AND (p.workplace_id = w.id OR p.legal_entity_id = w.id) WHERE w.made), \
     blocks AS ( \
       SELECT w.batch, w.created_at, 1 AS rank, w.id AS record, 'workplace' AS place_kind, p.id AS place, 'made' AS did, NULL::text AS under \
         FROM wrote w JOIN workplaces p ON p.legal_entity_id = w.id AND p.voided_at IS NULL \
         WHERE w.made AND w.entity AND NOT EXISTS (SELECT 1 FROM wrote o WHERE o.batch = w.batch AND o.id = p.id) \
       UNION ALL SELECT s.batch, s.created_at, 2, s.id, 'unit', h.org_unit_id, 'placed', s.org_unit_id::text \
         FROM sites s JOIN heads h ON CASE WHEN s.own THEN h.attributes->>'parent_id' = s.org_unit_id::text \
           AND h.attributes->>'status' IS DISTINCT FROM 'dissolved' ELSE h.org_unit_id = s.org_unit_id END \
       UNION ALL SELECT w.batch, w.created_at, 3, w.id, CASE WHEN w.entity THEN 'legal_entity' ELSE 'workplace' END, w.id, NULL, NULL \
         FROM wrote w WHERE EXISTS (SELECT 1 FROM versions v WHERE v.batch = w.batch AND v.id = w.id AND v.version > w.version \
           AND v.reason_code <> 'SETUP_UNDO' \
           AND NOT EXISTS (SELECT 1 FROM steps u WHERE u.undone_by IS NOT NULL AND u.id = v.id AND u.version = v.version)) \
       UNION ALL SELECT p.batch, p.created_at, 3, p.id, 'whole_entity', p.id, 'roles', NULL FROM pins p JOIN legal_entities e ON e.id = p.id \
         WHERE p.batch = ANY($1) AND ",
    role_facts!("e"),
    " IS DISTINCT FROM p.after \
       UNION ALL SELECT DISTINCT w.batch, w.created_at, CASE WHEN entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
           AND (a.valid_to IS NULL OR a.valid_to > entity_today()) THEN 5 ELSE 6 END, w.id, \
           CASE WHEN a.workplace_id IS NULL THEN 'legal_entity' ELSE 'workplace' END, COALESCE(a.workplace_id, a.legal_entity_id), 'none', NULL \
         FROM wrote w JOIN employment_assignments a ON a.superseded_at IS NULL AND (a.workplace_id = w.id OR a.legal_entity_id = w.id) \
           JOIN employees e ON e.id = a.employee_id WHERE w.made \
       UNION ALL SELECT DISTINCT s.batch, s.created_at, 5, s.id, 'unit', s.org_unit_id, 'none', NULL FROM sites s JOIN employees e \
         ON e.org_unit_id = s.org_unit_id AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
       UNION ALL SELECT w.batch, w.created_at, 7, w.id, CASE WHEN w.entity THEN 'legal_entity' ELSE 'workplace' END, w.id, 'none', NULL \
         FROM wrote w WHERE EXISTS (SELECT 1 FROM legal_entities e WHERE e.id = w.id AND (e.voided_at IS NOT NULL OR w.made AND e.closed_on IS NOT NULL)) \
           OR EXISTS (SELECT 1 FROM workplaces p WHERE p.id = w.id AND p.voided_at IS NOT NULL)) \
     SELECT b.batch, b.rank, b.record, b.place_kind, b.place, l.by FROM blocks b \
       LEFT JOIN LATERAL (SELECT l.by, l.created_at FROM later l WHERE l.id = b.place AND l.created_at > b.created_at \
         AND (l.did = b.did OR b.did IS NULL AND l.did IN ('made', 'wrote')) AND l.under IS NOT DISTINCT FROM b.under \
         ORDER BY l.created_at DESC LIMIT 1) l ON true \
       ORDER BY b.batch, b.rank, l.created_at DESC NULLS LAST",
);

async fn blocks(tx: &mut Tx<'_>, batches: &[Uuid]) -> Result<Vec<Block>, PgEntityError> {
    let mut rows = Vec::new();
    for sql in [DEPARTMENT_BLOCKS, RECORD_BLOCKS] {
        rows.extend(
            sqlx::query_as::<_, Block>(sql)
                .bind(batches)
                .fetch_all(tx.as_mut())
                .await?,
        );
    }
    Ok(rows)
}

/// The first of one batch's `blocks` the reader may be told of.
async fn told<'b>(
    tx: &mut Tx<'_>,
    org: OrgId,
    granted: Option<&[Uuid]>,
    blocks: &'b [Block],
) -> Result<Option<&'b Block>, PgEntityError> {
    let Some(granted) = granted else {
        return Ok(blocks.first());
    };
    for block in blocks {
        let reached = match block.place_kind.as_str() {
            "unit" => {
                crate::head_appointments_store::unit_reached(tx, org, block.place, granted).await?
            }
            "workplace" => {
                crate::scope::reaches_target(tx, granted, Target::Workplace(block.place)).await?
            }
            "legal_entity" => {
                crate::scope::reaches_target(tx, granted, Target::Entity(block.place)).await?
            }
            _ => granted.contains(&block.place),
        };
        if reached {
            return Ok(Some(block));
        }
    }
    Ok(None)
}

/// The batches of `batches` that cannot go back yet, with what the reader may know of why.
pub(crate) async fn waits(
    tx: &mut Tx<'_>,
    org: OrgId,
    granted: Option<&[Uuid]>,
    batches: &[Uuid],
) -> Result<HashMap<Uuid, Wait>, PgEntityError> {
    let mut known: HashMap<Uuid, Vec<Block>> = HashMap::new();
    let mut asked: HashSet<Uuid> = HashSet::new();
    let mut next = batches.to_vec();
    while !next.is_empty() {
        asked.extend(&next);
        for block in blocks(tx, &next).await? {
            known.entry(block.batch).or_default().push(block);
        }
        let named: HashSet<Uuid> = known.values().flatten().filter_map(|b| b.by).collect();
        next = named.difference(&asked).copied().collect();
    }
    // Each step goes to a strictly later batch, so the walk ends.
    let last = |mut at: Uuid| {
        while let Some(blocks) = known.get(&at) {
            at = blocks.first()?.by?;
        }
        Some(at)
    };
    let mut out = HashMap::new();
    for batch in batches {
        let Some(blocks) = known.get(batch) else {
            continue;
        };
        let told = told(tx, org, granted, blocks).await?;
        out.insert(
            *batch,
            Wait {
                reason: told.map_or("OTHER", Block::reason),
                undo_first: told.and_then(|b| b.by).and_then(last),
            },
        );
    }
    Ok(out)
}

/// Refuse the undo of `batch` while something stands in its way; `in_use` is the refusal for what
/// its own records still hold.
pub(crate) async fn ensure_last(
    tx: &mut Tx<'_>,
    actor: &Actor,
    batch: Uuid,
    in_use: &'static str,
) -> Result<(), PgEntityError> {
    let blocks = blocks(tx, &[batch]).await?;
    if blocks.is_empty() {
        return Ok(());
    }
    let told = told(tx, actor.org, actor.scope.granted(), &blocks).await?;
    let refusal = match told.map_or("OTHER", Block::reason) {
        "OTHER" => Refusal::conflict("undo_blocked", "this batch cannot be undone now"),
        "PEOPLE" => Refusal::conflict(in_use, "people are placed in what this batch added")
            .with_remedy("move_people_first"),
        "RECORDS" => Refusal::conflict(in_use, "placement records name what this batch added")
            .with_remedy("reassign_people_first"),
        "DEPARTMENTS" if in_use == "undo_unit_in_use" => {
            Refusal::conflict(in_use, "a unit this batch added has units of its own now")
                .with_remedy("move_or_dissolve_units_first")
        }
        reason => {
            let mut refusal = Refusal::conflict(
                "undo_conflict",
                "what this batch wrote changed after it; undo the later changes first",
            )
            .with_remedy("undo_later_batches_first");
            let changed: HashSet<Uuid> = blocks
                .iter()
                .filter(|b| b.reason() == reason)
                .map(|b| b.record)
                .collect();
            refusal.fields = changed
                .iter()
                .map(|id| FieldIssue {
                    field: id.to_string(),
                    code: "changed_since_batch",
                })
                .collect();
            refusal
        }
    };
    Err(refusal.into())
}
