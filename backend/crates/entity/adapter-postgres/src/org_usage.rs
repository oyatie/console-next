//! What a department and its active sub-departments were used for (CRUD):
//! the facts that decide whether it is erased (never used) or abolished
//! (used), and the typed refusal for the way not offered. Read inside the
//! write's transaction, so the decision and the write see the same rows.

use console_entity_application::{Actor, OrgSetupOp};
use console_entity_domain::Refusal;
use console_kernel_core::{ChangeMode, TenantPhase};
use uuid::Uuid;

use crate::org_tree::{self, Head};
use crate::org_units::OrgUnitSetupWritePort;
use crate::{Admitted, PgEntityError, Tx, read_phase};

/// What a unit and its active sub-departments were used for.
pub(crate) struct Usage {
    pub units: Vec<Uuid>,
    pub members: i64,
    pub people_ever: i64,
    pub history: i64,
    /// Access given on them that counts now or is still to begin.
    pub access: i64,
    /// The open org change that names the unit (its id and code), if any.
    pub held_by: Option<(Uuid, String)>,
}

pub(crate) async fn usage(tx: &mut Tx<'_>, root: Uuid) -> Result<Usage, PgEntityError> {
    let units = org_tree::subtree(tx, &[root]).await?;
    let texts: Vec<String> = units.iter().map(Uuid::to_string).collect();
    let scheduled_in: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_lifecycle_events \
         WHERE to_org_unit_id = ANY($1) AND state = 'SCHEDULED'",
    )
    .bind(&units)
    .fetch_one(tx.as_mut())
    .await?;
    let members = org_tree::members(tx, &units).await? + scheduled_in;
    // A voided registration still holds the unit's key: count it.
    sqlx::query("SELECT set_config('app.include_voided', 'on', true)")
        .execute(tx.as_mut())
        .await?;
    let people_ever: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT id FROM employees WHERE org_unit_id = ANY($1) \
           UNION SELECT employee_id FROM employee_lifecycle_events \
            WHERE to_org_unit_id = ANY($1) OR from_org_unit_id = ANY($1)) x",
    )
    .bind(&units)
    .fetch_one(tx.as_mut())
    .await?;
    sqlx::query("SELECT set_config('app.include_voided', 'off', true)")
        .execute(tx.as_mut())
        .await?;
    let history: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM org_unit_revisions WHERE NOT (org_unit_id = ANY($1)) \
                   AND attributes->>'parent_id' = ANY($2)) \
              + (SELECT count(*) FROM access_grants WHERE org_unit_id = ANY($1)) \
              + (SELECT count(*) FROM change_set_lines WHERE to_org_unit_id = ANY($1)) \
              + (SELECT count(*) FROM job_positions WHERE org_unit_id = ANY($1)) \
              + (SELECT count(*) FROM payroll_draft_lines WHERE org_unit_id = ANY($1))",
    )
    .bind(&units)
    .bind(&texts)
    .fetch_one(tx.as_mut())
    .await?;
    let access: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access_grants \
          WHERE scope_kind = 'DEPARTMENT' AND org_unit_id = ANY($1) \
            AND status IN ('ACTIVE', 'PENDING') AND (valid_to IS NULL OR valid_to > now())",
    )
    .bind(&units)
    .fetch_one(tx.as_mut())
    .await?;
    let held_by = held_by(tx, &texts).await?;
    Ok(Usage {
        units,
        members,
        people_ever,
        history,
        access,
        held_by,
    })
}

/// An org change not yet closed names one of `units` (its target or an op).
pub(crate) async fn open_change(tx: &mut Tx<'_>, units: &[String]) -> Result<bool, PgEntityError> {
    Ok(held_by(tx, units).await?.is_some())
}

/// The oldest org change not yet closed that names one of `units` (its
/// target or an op): the one blocker a held unit names (UX-R3 org-16).
pub(crate) async fn held_by(
    tx: &mut Tx<'_>,
    units: &[String],
) -> Result<Option<(Uuid, String)>, PgEntityError> {
    Ok(sqlx::query_as(
        "SELECT r.id, r.code FROM org_change_requests r \
           WHERE r.status IN ('DRAFT','PRECHECKED','IN_APPROVAL','APPROVED','SETTLING') \
             AND (r.target_ref = ANY($1) \
                  OR EXISTS (SELECT 1 FROM unnest($1::text[]) u WHERE strpos(r.proposal::text, u) > 0)) \
           ORDER BY r.created_at, r.id LIMIT 1",
    )
    .bind(units)
    .fetch_optional(tx.as_mut())
    .await?)
}

/// Why the unit cannot be erased, if it cannot.
pub(crate) fn erase_refusal(u: &Usage) -> Option<&'static str> {
    if u.people_ever > 0 {
        Some("org_unit_has_people_history")
    } else if u.history > 0 {
        Some("org_unit_has_history")
    } else if u.held_by.is_some() {
        Some("org_unit_change_open")
    } else {
        None
    }
}

/// Why the unit cannot be dissolved (abolished), if it cannot. A never-used
/// unit is erased instead, so abolition is not offered for it. `operating`: after go-live the
/// access given on it is settled too, which only an org change asks about.
pub(crate) fn dissolve_refusal(u: &Usage, operating: bool, routed: bool) -> Option<&'static str> {
    if erase_refusal(u).is_none() {
        Some("org_unit_never_used")
    } else if u.held_by.is_some() {
        // org-16: the change that holds the unit is its one blocker (members are that change's, or the next one's).
        Some("org_unit_change_open")
    } else if u.members > 0 {
        Some("org_unit_has_members")
    } else if routed {
        Some("org_change_routed")
    } else if operating && u.access > 0 {
        Some("org_unit_has_access")
    } else {
        None
    }
}

/// An active department (a workplace's own unit ends with the workplace).
pub(crate) async fn department(tx: &mut Tx<'_>, id: Uuid) -> Result<Head, PgEntityError> {
    let head = department_or_dissolved(tx, id).await?;
    if head.active() {
        return Ok(head);
    }
    Err(Refusal::not_found("org_unit_not_found").into())
}

/// [`department`], or one that was dissolved.
pub(crate) async fn department_or_dissolved(
    tx: &mut Tx<'_>,
    id: Uuid,
) -> Result<Head, PgEntityError> {
    let head = org_tree::head(tx, id)
        .await?
        .filter(|head| head.active() || head.kind() != "site")
        .ok_or_else(|| Refusal::not_found("org_unit_not_found"))?;
    if head.kind() == "site" {
        return Err(
            Refusal::conflict("site_is_a_workplace", "end the 사업장 instead")
                .with_remedy("void_workplace")
                .into(),
        );
    }
    Ok(head)
}

pub(crate) fn refuse(code: &'static str) -> Refusal {
    let (message, remedy) = match code {
        "org_unit_has_people_history" => (
            "people were placed in this unit or moved through it",
            "dissolve_instead",
        ),
        "org_unit_has_history" => ("other records name this unit", "dissolve_instead"),
        "org_unit_change_open" => (
            "an org change not yet closed names this unit",
            "open_org_change",
        ),
        "org_unit_has_members" => (
            "people are placed in this unit or under it",
            "move_people_first",
        ),
        "org_unit_has_access" => (
            "access is still given on this unit or under it",
            "submit_org_change",
        ),
        "org_unit_never_used" => (
            "this unit was never used; delete it instead",
            "erase_instead",
        ),
        _ => ("org changes are routed through 결재", "submit_org_change"),
    };
    Refusal::conflict(code, message).with_remedy(remedy)
}

/// Admit a direct department write ([`PgEntityStore::run_batch`] with
/// `direct`): SETUP as a setup write; after go-live GOVERNED, unless the
/// tenant routes org changes or an open org change names a unit the ops
/// touch. An abolition (`Dissolve`) is refused for a unit nobody ever used
/// (erase it) and while anyone is placed in it or moving into it, in either phase, and after
/// go-live while access is given on it: an org change settles both.
pub(crate) async fn admit_direct(
    tx: &mut Tx<'_>,
    actor: &Actor,
    port: &dyn OrgUnitSetupWritePort,
    ops: &[OrgSetupOp],
) -> Result<Admitted, PgEntityError> {
    let phase = read_phase(tx, true).await?;
    let operating = phase == TenantPhase::Operating;
    let routed = operating
        && port
            .org_changes_routed(tx, actor.org)
            .await
            .map_err(Refusal::from)?;
    if routed {
        return Err(refuse("org_change_routed").into());
    }
    let named: Vec<Uuid> = ops.iter().flat_map(crate::org_ops::named_units).collect();
    org_tree::lock_units(tx, &named).await?;
    org_tree::require_reach(tx, actor, &named).await?;
    for op in ops {
        if let OrgSetupOp::Dissolve {
            org_unit_id: Some(id),
            ..
        } = op
        {
            department(tx, *id).await?;
            let used = usage(tx, *id).await?;
            org_tree::require_reach(tx, actor, &used.units).await?;
            if let Some(code) = dissolve_refusal(&used, operating, false) {
                let refusal = refuse(code);
                return Err(if operating && code == "org_unit_has_members" {
                    refusal.with_remedy("submit_org_change").into()
                } else {
                    refusal.into()
                });
            }
        }
    }
    let named: Vec<String> = named.iter().map(Uuid::to_string).collect();
    if operating && open_change(tx, &named).await? {
        return Err(refuse("org_unit_change_open").into());
    }
    let mode = if operating {
        ChangeMode::Governed
    } else {
        ChangeMode::Setup
    };
    Ok(Admitted { phase, mode })
}
