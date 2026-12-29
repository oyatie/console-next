//! A workplace's own org-tree unit (decisions #14.1): the SITE unit that
//! `represents_workplace` is created together with the workplace, so people
//! can be registered there with no department, and is dissolved when the
//! workplace (or its legal entity) is voided during setup. Writes go through
//! the canonical OrgUnit owner ([`OrgUnitSetupWritePort`]); the client never
//! creates SITE units (design §3.7).

use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::command::command_id;
use crate::org_units::{OrgUnitSetupWritePort, port_refusal};
use crate::{Admitted, PgEntityError, Tx};
use console_entity_application::Actor;
use console_entity_domain::Refusal;

/// The SITE unit that represents `workplace`, created (and placed) if none.
pub(crate) async fn workplace_unit(
    tx: &mut Tx<'_>,
    actor: &Actor,
    workplace: Uuid,
    today: time::Date,
    admitted: Admitted,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<Uuid, PgEntityError> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT org_unit_id FROM org_unit_placements WHERE workplace_id = $1 AND represents_workplace AND valid_to IS NULL",
    )
    .bind(workplace)
    .fetch_optional(tx.as_mut())
    .await?;
    if let Some(id) = existing {
        return Ok(id);
    }
    // A workplace's first unit starts at its opening date, like the workplace
    // record itself: a structure is dated at its real start, never at the day
    // it was entered, so a department under it can be dated from the day it
    // really began. A unit made after an earlier one ended (a reopened
    // workplace) starts today.
    let row = sqlx::query(
        "SELECT w.legal_entity_id, r.name, \
           CASE WHEN EXISTS (SELECT 1 FROM org_unit_placements p WHERE p.workplace_id = w.id AND p.represents_workplace) \
                THEN NULL ELSE (SELECT min(x.effective_from) FROM workplace_revisions x WHERE x.workplace_id = w.id) END AS opened \
         FROM workplaces w JOIN LATERAL (SELECT name FROM workplace_revisions x \
           WHERE x.workplace_id = w.id ORDER BY x.effective_from DESC, x.version DESC LIMIT 1) r ON true \
         WHERE w.id = $1 AND w.voided_at IS NULL AND w.closed_on IS NULL",
    )
    .bind(workplace)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(|| Refusal::field("workplace_id", "workplace_not_found"))?;
    let entity: Uuid = row.try_get("legal_entity_id")?;
    let name: String = row.try_get("name")?;
    let opened: Option<time::Date> = row.try_get("opened")?;
    let today = opened.map_or(today, |opened| opened.min(today));
    let attributes = json!({ "name": name.chars().take(120).collect::<String>(), "kind": "site", "status": "active", "effective_from": today.to_string() });
    let site = port
        .write(tx, actor.org, actor.user, Uuid::new_v4(), None, attributes)
        .await
        .map_err(port_refusal)?;
    sqlx::query(
        "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, represents_workplace, \
           valid_from, change_mode, actor_id, command_id) \
         VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, $2, $3, true, $4, $5, $6, $7)",
    )
    .bind(site)
    .bind(entity)
    .bind(workplace)
    .bind(today)
    .bind(admitted.mode.as_str())
    .bind(*actor.user.as_uuid())
    .bind(command_id(actor)?)
    .execute(tx.as_mut())
    .await?;
    Ok(site)
}

/// Start the SITE unit `site` at its workplace's opening date, typed after the unit was made and
/// earlier than its start: the unit and its placement are recorded from that day on as they stand
/// now. `false`, and nothing written, when that does not make it stand on the batch's day.
pub(crate) async fn start_at_opening(
    tx: &mut Tx<'_>,
    run: &crate::org_batch::Run<'_>,
    site: Uuid,
) -> Result<bool, PgEntityError> {
    // Only a workplace's first unit goes back to its opening (see `workplace_unit`).
    let opened: Option<time::Date> = sqlx::query_scalar(
        "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, represents_workplace, \
           valid_from, valid_to, change_mode, actor_id, command_id) \
         SELECT p.org_id, p.org_unit_id, p.legal_entity_id, p.workplace_id, true, r.opened_on, p.valid_from, $3, $4, $5 \
         FROM org_unit_placements p CROSS JOIN LATERAL (SELECT x.opened_on FROM workplace_revisions x \
           WHERE x.workplace_id = p.workplace_id ORDER BY x.version DESC LIMIT 1) r \
         WHERE p.org_unit_id = $1 AND p.represents_workplace AND p.valid_to IS NULL \
           AND r.opened_on <= $2 AND r.opened_on < p.valid_from \
           AND NOT EXISTS (SELECT 1 FROM org_unit_placements e WHERE e.workplace_id = p.workplace_id \
             AND e.represents_workplace AND e.valid_to IS NOT NULL) \
         RETURNING valid_from",
    )
    .bind(site)
    .bind(run.today)
    .bind(run.admitted.mode.as_str())
    .bind(*run.actor.user.as_uuid())
    .bind(command_id(run.actor)?)
    .fetch_optional(tx.as_mut())
    .await?;
    let (Some(opened), Some(head)) = (opened, crate::org_tree::head(tx, site).await?) else {
        return Ok(false);
    };
    let mut attributes = head.attributes;
    attributes["effective_from"] = json!(opened.to_string());
    run.port
        .write(
            tx,
            run.actor.org,
            run.actor.user,
            Uuid::new_v4(),
            Some(site),
            attributes,
        )
        .await
        .map_err(port_refusal)?;
    Ok(true)
}

/// The open SITE placements of the workplace `id` (`column = "workplace_id"`)
/// or of every workplace of the legal entity `id`
/// (`column = "legal_entity_id"`). `$1` is that id, `$2` whether it names a
/// legal entity.
macro_rules! sites {
    () => {
        "WITH sites AS (SELECT p.id, p.org_unit_id FROM org_unit_placements p \
         WHERE p.valid_to IS NULL AND p.represents_workplace AND (p.workplace_id = $1 OR p.legal_entity_id = $1 AND $2)) "
    };
}

/// The SITE units of the workplace `id` (or of every workplace of the legal entity `id`).
pub(crate) async fn site_units(
    tx: &mut Tx<'_>,
    column: &'static str,
    id: Uuid,
) -> Result<Vec<Uuid>, PgEntityError> {
    Ok(
        sqlx::query_scalar(concat!(sites!(), "SELECT org_unit_id FROM sites"))
            .bind(id)
            .bind(column == "legal_entity_id")
            .fetch_all(tx.as_mut())
            .await?,
    )
}

/// Refuse a void while people are placed in the record (or, for an entity,
/// any of its workplaces): an open placement there, or anyone who has not
/// left in the workplace's own unit or any department under it. Empty
/// departments do not block: they are dissolved with the workplace (MR-12;
/// before, a void here was a dead end, since setup had no way to remove a department).
pub(crate) async fn ensure_unused(
    tx: &mut Tx<'_>,
    column: &'static str,
    id: Uuid,
) -> Result<(), PgEntityError> {
    let whole_entity = column == "legal_entity_id";
    let sites = site_units(tx, column, id).await?;
    let units = crate::org_tree::subtree(tx, &sites).await?;
    let (people, placements): (i64, i64) = sqlx::query_as(
        "SELECT \
           (SELECT count(*) FROM ( \
              SELECT a.employee_id FROM employment_assignments a WHERE a.superseded_at IS NULL \
                AND (a.workplace_id = $1 OR $2 AND (a.legal_entity_id = $1 \
                     OR a.workplace_id IN (SELECT w.id FROM workplaces w WHERE w.legal_entity_id = $1))) \
              UNION SELECT e.id FROM employees e \
               WHERE e.org_unit_id = ANY($3) AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)) x), \
           (SELECT count(*) FROM org_unit_placements p WHERE p.valid_to IS NULL AND NOT p.represents_workplace \
              AND (p.workplace_id = $1 OR $2 AND (p.legal_entity_id = $1 \
                   OR p.workplace_id IN (SELECT w.id FROM workplaces w WHERE w.legal_entity_id = $1))))",
    )
    .bind(id)
    .bind(whole_entity)
    .bind(&units)
    .fetch_one(tx.as_mut())
    .await?;
    if people > 0 || placements > 0 {
        return Err(Refusal::conflict(
            "record_in_use",
            format!("{people} people and {placements} org units still point at this record"),
        )
        .with_remedy("reassign_people_first")
        .into());
    }
    Ok(())
}

/// Dissolve the SITE units of a voided workplace (or of every workplace of a
/// voided legal entity), and the empty departments under them, deepest first,
/// and close the SITE placements. Call after [`ensure_unused`], in the void's
/// transaction. A placement opened today closes tomorrow: the period CHECK
/// forbids an empty range, and the unit is dissolved either way.
pub(crate) async fn dissolve_sites(
    tx: &mut Tx<'_>,
    actor: &Actor,
    column: &'static str,
    id: Uuid,
    today: time::Date,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<(), PgEntityError> {
    let sites = site_units(tx, column, id).await?;
    for unit in crate::org_tree::subtree(tx, &sites).await? {
        let Some(head) = crate::org_tree::head(tx, unit).await? else {
            continue;
        };
        let mut attributes = head.attributes;
        attributes["status"] = json!("dissolved");
        attributes["effective_from"] = json!(today.to_string());
        port.write(
            tx,
            actor.org,
            actor.user,
            Uuid::new_v4(),
            Some(unit),
            attributes,
        )
        .await
        .map_err(port_refusal)?;
    }
    sqlx::query(concat!(
        sites!(),
        "UPDATE org_unit_placements p SET valid_to = GREATEST($3, p.valid_from + 1) FROM sites s WHERE p.id = s.id"
    ))
    .bind(id)
    .bind(column == "legal_entity_id")
    .bind(today)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Keep a workplace's SITE unit named after it: people placed "without a
/// department" see the unit's name in the org-unit list and the directory.
/// Called when a revision renames the workplace and takes effect today or earlier.
///
/// a future-dated rename leaves the unit until the next revise;
/// the scheduled-revision runner should call this on its effective date.
pub(crate) async fn rename_site(
    tx: &mut Tx<'_>,
    actor: &Actor,
    workplace: Uuid,
    name: &str,
    today: time::Date,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<(), PgEntityError> {
    let row = sqlx::query(
        "SELECT p.org_unit_id, (SELECT attributes FROM org_unit_revisions r WHERE r.org_unit_id = p.org_unit_id \
                                ORDER BY r.version DESC LIMIT 1) AS attributes \
         FROM org_unit_placements p WHERE p.workplace_id = $1 AND p.represents_workplace AND p.valid_to IS NULL",
    )
    .bind(workplace)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(row) = row else { return Ok(()) };
    let mut attributes: serde_json::Value = row.try_get("attributes")?;
    let name: String = name.chars().take(120).collect();
    if attributes["name"] == name.as_str() || attributes["status"] == "dissolved" {
        return Ok(());
    }
    attributes["name"] = json!(name);
    attributes["effective_from"] = json!(today.to_string());
    port.write(
        tx,
        actor.org,
        actor.user,
        Uuid::new_v4(),
        Some(row.try_get("org_unit_id")?),
        attributes,
    )
    .await
    .map_err(port_refusal)?;
    Ok(())
}
