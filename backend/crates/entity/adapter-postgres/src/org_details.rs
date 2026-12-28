//! Setup department codes and department heads (G5, D19). They live in the
//! unit's revision attributes under the keys the org change's
//! `SET_ORG_UNIT_DETAILS` writes (`code`, `head_employee_id`, `head_since`),
//! so one read serves both phases. `head_since` dates the head: it moves only
//! when the head changes. During setup it is the day the head took office, not
//! the day it was typed (`crate::head_setup`).

use console_entity_domain::head_appointments::HeadTargetKind;
use console_entity_domain::structure_code::structure_code;
use console_kernel_core::TenantPhase;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::head_setup::Start;
use crate::org_batch::Run;
use crate::{PgEntityError, Tx};

/// Validate `code` and `head` (the full new values; `None` clears) and write
/// them into `attributes`. Gives the day the head is recorded from.
pub(crate) async fn set(
    tx: &mut Tx<'_>,
    run: &Run<'_>,
    i: usize,
    unit: Option<Uuid>,
    attributes: &mut Value,
    code: Option<&str>,
    head: Option<Uuid>,
) -> Result<Start, PgEntityError> {
    let code = structure_code(&run.field(i, "code"), code)?;
    if let Some(code) = &code
        && code_taken(tx, code, unit).await?
    {
        return Err(run.refuse(i, "code", "code_taken"));
    }
    match code {
        Some(code) => attributes["code"] = json!(code),
        None => remove(attributes, "code"),
    }
    let Some(head) = head else {
        remove(attributes, "head_employee_id");
        remove(attributes, "head_since");
        return first_day(tx, run, unit, None).await;
    };
    if attributes["head_employee_id"] == json!(head.to_string()) {
        return Ok(Start::entered(run.today));
    }
    if !head_available(tx, head).await? {
        return Err(run.refuse(i, "head_employee_id", "head_unavailable"));
    }
    let since = first_day(tx, run, unit, Some(head)).await?;
    attributes["head_employee_id"] = json!(head.to_string());
    attributes["head_since"] = json!(since.on.to_string());
    Ok(since)
}

/// The day a changed head counts from: the batch's own, or during setup, for a batch without one,
/// the day they took office.
async fn first_day(
    tx: &mut Tx<'_>,
    run: &Run<'_>,
    unit: Option<Uuid>,
    head: Option<Uuid>,
) -> Result<Start, PgEntityError> {
    let today = crate::today_kst(tx).await?;
    let opens = match unit {
        _ if run.admitted.phase != TenantPhase::Setup => return Ok(Start::entered(run.today)),
        Some(_) if run.today < today => return Ok(Start::entered(run.today)),
        Some(unit) => crate::org_batch_date::first_day(tx, unit).await?,
        None => Some(run.today),
    };
    crate::head_setup::change(tx, HeadTargetKind::OrgUnit, unit, opens, head, today).await
}

fn remove(attributes: &mut Value, key: &str) {
    if let Some(bag) = attributes.as_object_mut() {
        bag.remove(key);
    }
}

/// Another active unit already has `code` (exact match).
pub(crate) async fn code_taken(
    tx: &mut Tx<'_>,
    code: &str,
    except: Option<Uuid>,
) -> Result<bool, PgEntityError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes \
           FROM org_unit_revisions ORDER BY org_unit_id, version DESC) h \
         WHERE h.attributes->>'code' = $1 AND h.attributes->>'status' IS DISTINCT FROM 'dissolved' \
           AND h.org_unit_id IS DISTINCT FROM $2)",
    )
    .bind(code)
    .bind(except)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The employee exists and has not left.
pub(crate) async fn head_available(tx: &mut Tx<'_>, employee: Uuid) -> Result<bool, PgEntityError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees WHERE id = $1 AND employment_status <> 'EXITED')",
    )
    .bind(employee)
    .fetch_one(tx.as_mut())
    .await?)
}

/// Record the corresponding PRIMARY appointment row when department details write a head.
pub(crate) async fn record_head(
    tx: &mut Tx<'_>,
    run: &Run<'_>,
    unit: Uuid,
    head: Option<Uuid>,
    start: Start,
) -> Result<(), PgEntityError> {
    crate::head_appointments::sync_primary_appointment_in_tx(
        tx,
        run.actor.org,
        HeadTargetKind::OrgUnit,
        unit,
        head,
        start,
        Some(*run.actor.user.as_uuid()),
    )
    .await
}
