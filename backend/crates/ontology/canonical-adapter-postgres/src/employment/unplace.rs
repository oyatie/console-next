// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup removal of a department: the people still in it keep their workplace and lose the
//! department, exactly as an import leaves a row whose department bound no unit (the unplaced
//! queue lists them with the old department's name, to be placed again). Also the head of a
//! person an import places first, and of one its rollback unplaces.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Clears the department of everyone not exited or voided who is in one of `units`, keeping each
/// unit's name (`names`, in the same order; empty for a workplace's own unit, whose people had no
/// department) as the department they came from, and bumps their head version. Returns the
/// people unplaced.
///
/// # Errors
/// The driver error verbatim.
pub async fn unplace_from_units_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    units: &[Uuid],
    names: &[String],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE employees e SET org_unit_id = NULL, org_unit = NULL, \
           source_metadata = COALESCE(e.source_metadata, '{}'::jsonb) \
             || CASE WHEN u.name = '' THEN '{}'::jsonb \
                     ELSE jsonb_build_object('unresolved_org_unit', u.name) END, \
           head_version = e.head_version + 1, updated_at = now() \
         FROM unnest($2::uuid[], $3::text[]) AS u(id, name) \
         WHERE e.org_id = $1 AND e.org_unit_id = u.id AND e.merged_into_employee_id IS NULL \
           AND entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
               NOT IN ('EXITED', 'VOIDED') \
         RETURNING e.id",
    )
    .bind(org_id)
    .bind(units)
    .bind(names)
    .fetch_all(tx.as_mut())
    .await
}

/// Setup removal of a legal entity that moves its people to another: the open employments at
/// `from` of the people the removal counted (`people`) are re-pointed to `to` (before go-live, a
/// correction of where they were employed; the heads guard allows it only then), and the company
/// text of those people and of `placed` (the people who worked there until now) becomes
/// `company`, the receiving entity's label. Closed employments keep their legal entity. Returns
/// the people whose employment was re-pointed.
///
/// # Errors
/// The driver error verbatim (the guard's refusal after go-live).
pub async fn repoint_open_employments_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    (from, to): (Uuid, Uuid),
    company: &str,
    (people, placed): (&[Uuid], &[Uuid]),
) -> Result<Vec<Uuid>, sqlx::Error> {
    let repointed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE employment_heads SET legal_entity_id = $3 \
          WHERE org_id = $1 AND legal_entity_id = $2 AND valid_to IS NULL \
            AND employee_id = ANY($4) RETURNING employee_id",
    )
    .bind(org_id)
    .bind(from)
    .bind(to)
    .bind(people)
    .fetch_all(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE employees SET company = $3, head_version = head_version + 1, updated_at = now() \
          WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org_id)
    .bind([repointed.as_slice(), placed].concat())
    .bind(company)
    .execute(tx.as_mut())
    .await?;
    Ok(repointed)
}

/// What a first place, or its undoing, writes on one person's head; `None` keeps what is there.
#[derive(Debug, Clone)]
pub struct PlaceHead {
    pub employee_id: Uuid,
    pub company: Option<String>,
    /// The department and its display name (`None`, `None` clears it).
    pub department: Option<(Option<Uuid>, Option<String>)>,
    /// The file's department that bound none, for the unplaced queue; an empty text clears it.
    pub unresolved: Option<String>,
}

/// Writes `heads` and bumps their head versions.
///
/// # Errors
/// The driver error verbatim.
pub async fn write_place_heads_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    heads: &[PlaceHead],
) -> Result<(), sqlx::Error> {
    let rows: Vec<serde_json::Value> = (heads.iter())
        .map(|h| {
            let (unit, name) = h.department.clone().unwrap_or_default();
            serde_json::json!({
                "id": h.employee_id, "company": h.company, "moves": h.department.is_some(),
                "unit": unit, "name": name, "unresolved": h.unresolved,
            })
        })
        .collect();
    sqlx::query(
        "UPDATE employees e SET company = COALESCE(h.company, e.company), \
           org_unit_id = CASE WHEN h.moves THEN h.unit ELSE e.org_unit_id END, \
           org_unit = CASE WHEN h.moves THEN h.name ELSE e.org_unit END, \
           source_metadata = CASE WHEN h.unresolved = '' \
             THEN e.source_metadata - 'unresolved_org_unit' \
             ELSE COALESCE(e.source_metadata, '{}'::jsonb) \
               || jsonb_strip_nulls(jsonb_build_object('unresolved_org_unit', h.unresolved)) END, \
           head_version = e.head_version + 1, updated_at = now() \
         FROM jsonb_to_recordset($2) h(id uuid, company text, moves boolean, unit uuid, \
           name text, unresolved text) \
         WHERE e.org_id = $1 AND e.id = h.id",
    )
    .bind(org_id)
    .bind(serde_json::Value::Array(rows))
    .execute(tx.as_mut())
    .await
    .map(drop)
}
