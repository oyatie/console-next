// SPDX-License-Identifier: LicenseRef-Proprietary
//! A planned change of a company, a business registration or a workplace, taken back before its day. Its rows stay for
//! the history and leave every other read. The state that stands without them is written again, so that the newest
//! version tells an open page the record has moved on.

use console_entity_application::{Actor, WithdrawPlanned};
use console_entity_domain::{Issues, Refusal, SystemReason};
use console_kernel_core::{AuditEvent, WriteClass};
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use crate::command::{Outcome, claim, command_id, finish};
use crate::history::{Record, seal_changed_fields};
use crate::{Admitted, PgEntityError, PgEntityStore, Tx, admit, audit, ensure_version, today_kst};

mod tables;
use tables::{Tables, tables};

const REASON: &str = SystemReason::PlannedWithdrawn.as_str();

/// A revision as the checks read it: its id, day and version, when it was written, and whether it closes the record.
type Written = (Uuid, time::Date, i32, time::OffsetDateTime, bool);

impl PgEntityStore {
    /// Take back everything planned for one day of a record.
    ///
    /// # Errors
    /// 404 for an unknown record; 409 `stale_revision`, `planned_change_gone` (nothing planned for that day any more),
    /// `planned_change_followed` (a later planned change stands on it), `planned_change_closes`,
    /// `planned_change_first`; field refusals, or database faults.
    pub async fn withdraw_planned(
        &self,
        actor: &Actor,
        record: Record,
        id: Uuid,
        body: WithdrawPlanned,
    ) -> Result<(), PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let request = json!({ "id": id, "withdraw": body });
                if claim(tx, &actor, "planned_change.withdraw", request)
                    .await?
                    .is_some()
                {
                    return Ok(((), vec![]));
                }
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                let event = withdraw(tx, &actor, admitted, (record, id), &body).await?;
                let outcome = Outcome {
                    target: Some(id),
                    change_mode: Some(admitted.mode.as_str().into()),
                    count: None,
                };
                finish(tx, &actor, &outcome).await?;
                Ok(((), vec![event]))
            })
        })
        .await
    }
}

async fn withdraw(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    (record, id): (Record, Uuid),
    body: &WithdrawPlanned,
) -> Result<AuditEvent, PgEntityError> {
    let mut is = Issues::default();
    if body.expected_version.is_none_or(|v| v < 1) {
        is.push("expected_version", "required");
    }
    let day = is.date("effective_from", body.effective_from.as_deref(), true, None);
    let (day, expected) = is.finish_opt(|| Some((day?, body.expected_version?)))?;
    let t = tables(record);
    let owner = match record {
        Record::Registration => "legal_entity_id",
        _ => "id",
    };
    // The names are this module's constants, never input.
    let entity: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {owner} FROM {} WHERE id = $1 AND voided_at IS NULL FOR UPDATE",
        t.head
    )))
    .bind(id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(|| Refusal::not_found(t.missing))?;
    ensure_version(expected, newest(tx, &t, id).await?)?;
    let from_day = from(tx, record, id, day).await?;
    if day <= today_kst(tx).await? || !from_day.iter().any(|w| w.1 == day) {
        return Err(refused("planned_change_gone"));
    }
    if from_day.iter().any(|w| w.1 > day) {
        return Err(refused("planned_change_followed"));
    }
    if from_day.iter().any(|w| w.4) {
        return Err(refused("planned_change_closes"));
    }
    let earlier: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM {} WHERE {} = $1 AND effective_from < $2)",
        t.revisions, t.key
    )))
    .bind(id)
    .bind(day)
    .fetch_one(tx.as_mut())
    .await?;
    if !earlier {
        return Err(refused("planned_change_first"));
    }
    let ids: Vec<Uuid> = from_day.iter().map(|w| w.0).collect();
    let version = take_back(tx, actor, admitted, (&t, id), &ids).await?;
    if matches!(record, Record::Registration) {
        // What the certificate's plan changed of the company's VAT unit goes with it.
        let at: Vec<_> = from_day.iter().map(|w| w.3).collect();
        take_back_vat_unit(tx, actor, admitted, entity, (day, &at)).await?;
        let policy = crate::CheckSchedulePolicy::in_tx(tx, actor.org).await?;
        crate::registration_check::reconcile(tx, id, policy.reflection_lag_days).await?;
    }
    let event = audit(
        actor,
        &format!("{}.revise", t.target),
        t.target,
        id,
        admitted,
        json!({ "version": version, "effective_from": day.to_string(), "reason_code": REASON }),
    )?;
    seal_changed_fields(tx, event, record, version).await
}

fn refused(code: &'static str) -> PgEntityError {
    Refusal::conflict(code, code).into()
}

async fn newest(tx: &mut Tx<'_>, t: &Tables, id: Uuid) -> Result<i32, PgEntityError> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COALESCE(max(version), 0) FROM {} WHERE {} = $1",
        t.revisions, t.key
    )))
    .bind(id)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The revisions dated on or after `day`.
async fn from(
    tx: &mut Tx<'_>,
    record: Record,
    id: Uuid,
    day: time::Date,
) -> Result<Vec<Written>, PgEntityError> {
    let t = tables(record);
    let closes = match record {
        Record::Entity => "false",
        _ => "status = 'CLOSED'",
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, effective_from, version, created_at, {closes} FROM {} WHERE {} = $1 AND effective_from >= $2",
        t.revisions, t.key
    )))
    .bind(id)
    .bind(day)
    .fetch_all(tx.as_mut())
    .await?)
}

/// Mark the revisions `ids` as taken back and write the last state that stands without them again; its version.
async fn take_back(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    (t, id): (&Tables, Uuid),
    ids: &[Uuid],
) -> Result<i32, PgEntityError> {
    let version = newest(tx, t, id).await? + 1;
    let copy = Uuid::new_v4();
    let mut over = json!({
        "id": copy, "version": version, "command_id": command_id(actor)?, "reason_code": REASON,
        "actor_id": actor.user.as_uuid(), "settings_snapshot": admitted.snapshot(),
    });
    if t.target == "workplace" {
        // The opening day is one fact of the workplace, whichever revision its last correction was written into.
        let opened: Option<time::Date> = sqlx::query_scalar(
            "SELECT opened_on FROM workplace_revisions WHERE workplace_id = $1 AND opened_on IS NOT NULL \
             ORDER BY version DESC LIMIT 1",
        )
        .bind(id)
        .fetch_optional(tx.as_mut())
        .await?;
        if let Some(opened) = opened {
            over["opened_on"] = json!(opened.to_string());
        }
    }
    include_withdrawn(tx, true).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {} SET withdrawn_at = now() WHERE id = ANY($1)",
        t.revisions
    )))
    .bind(ids)
    .execute(tx.as_mut())
    .await?;
    include_withdrawn(tx, false).await?;
    // An imported revision keeps its form: it may lack what the completeness rule asks of any other.
    let stands: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "WITH stands AS (SELECT * FROM {table} WHERE {key} = $1 ORDER BY effective_from DESC, version DESC LIMIT 1), \
         copy AS (INSERT INTO {table} SELECT (jsonb_populate_record(NULL::{table}, to_jsonb(r) || $2::jsonb \
             || jsonb_build_object('created_at', now(), 'change_mode', \
                CASE WHEN r.change_mode = 'MIGRATION' THEN r.change_mode ELSE $3 END))).* FROM stands r) \
         SELECT id FROM stands",
        table = t.revisions,
        key = t.key
    )))
    .bind(id)
    .bind(over)
    .bind(admitted.mode.as_str())
    .fetch_one(tx.as_mut())
    .await?;
    for (part, columns) in t.parts {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {part} (org_id, revision_id, {columns}) SELECT org_id, $2, {columns} FROM {part} WHERE revision_id = $1"
        )))
        .bind(stands)
        .bind(copy)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(version)
}

/// The VAT unit the company takes from `day` because of a certificate's change written at one of the times `at`.
async fn take_back_vat_unit(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    entity: Uuid,
    (day, at): (time::Date, &[time::OffsetDateTime]),
) -> Result<(), PgEntityError> {
    crate::workplace::lock_entity(tx, entity).await?;
    let derived: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM legal_entity_revisions WHERE legal_entity_id = $1 AND effective_from = $2 \
           AND reason_code = $3 AND created_at = ANY($4)",
    )
    .bind(entity)
    .bind(day)
    .bind(SystemReason::VatUnitDerived.as_str())
    .bind(at)
    .fetch_all(tx.as_mut())
    .await?;
    if derived.is_empty() {
        return Ok(());
    }
    let written = from(tx, Record::Entity, entity, day).await?;
    let first = written
        .iter()
        .filter(|w| derived.contains(&w.0))
        .map(|w| w.2)
        .min();
    if written
        .iter()
        .any(|w| Some(w.2) > first && !derived.contains(&w.0))
    {
        return Err(refused("planned_change_followed"));
    }
    take_back(
        tx,
        actor,
        admitted,
        (&tables(Record::Entity), entity),
        &derived,
    )
    .await?;
    Ok(())
}

/// Open the reads of the rest of the transaction to what was taken back, or close them again.
pub(crate) async fn include_withdrawn(tx: &mut Tx<'_>, on: bool) -> Result<(), PgEntityError> {
    sqlx::query("SELECT set_config('app.include_withdrawn', $1, true)")
        .bind(if on { "on" } else { "off" })
        .execute(tx.as_mut())
        .await?;
    Ok(())
}
