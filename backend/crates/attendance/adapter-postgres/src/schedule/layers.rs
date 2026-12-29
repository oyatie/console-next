//! Schedule layers: preview, assign, cancel before effect, history.

use console_attendance_application::CallerScope;
use console_attendance_application::schedule::{
    AssignInput, AssignReceipt, Items, LayerRead, ReasonInput, SchedulePreview,
};
use console_attendance_domain::schedule::{
    Level, PatternSpec, ScheduleRefusal, check_cancel, reaches_closed,
};
use console_kernel_core::OrgId;
use console_platform_db::{AttendanceQueue, queue_attendance_change, with_audits, with_org_conn};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::org::{Person, load_org, load_roster};
use super::placed::person_near;
use super::preview::{authorize_scope, preview, reached_branches};
use super::universe::{Universe, today_kst};
use super::{
    ScheduleStoreError, audit, claim_key, closed_months, codes, fingerprint, lock_out_closes,
};
use crate::PgAttendanceStore;
use crate::records::off_work::owing_no_schedule;

#[path = "layers_read.rs"]
mod projection;
use projection::reads;
pub(crate) use projection::scope_name;

/// The refusal behind a preview code, so a commit answers 409 or 422 alike.
fn refusal(code: &str) -> ScheduleStoreError {
    [
        ScheduleRefusal::EffectiveRangeInvalid,
        ScheduleRefusal::PatternRetired,
        ScheduleRefusal::EvidenceRequired,
        ScheduleRefusal::SubstituteNeedsEnd,
        ScheduleRefusal::StartChoiceInvalid,
        ScheduleRefusal::MonthClosed,
    ]
    .into_iter()
    .find(|r| r.code() == code)
    .map_or(
        ScheduleStoreError::Corrupt("refusal"),
        ScheduleStoreError::Refused,
    )
}

async fn plan(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    input: &AssignInput,
) -> Result<(Universe, SchedulePreview), ScheduleStoreError> {
    if input.targets.is_empty() || input.targets.len() > 20 {
        return Err(ScheduleStoreError::Invalid(codes::TARGETS_INVALID));
    }
    let year = input.effective_from.year();
    let org = load_org(tx).await?;
    let u = Universe::load(tx, org, (year, year)).await?;
    let roster = load_roster(tx, input.effective_from, None).await?;
    let mut branches = Vec::new();
    for t in &input.targets {
        branches.push(authorize_scope(
            caller,
            &u,
            &roster,
            t.scope_kind,
            t.scope_id,
        )?);
    }
    // A legal entity target reaches the branches of the people it reaches.
    for t in &input.targets {
        branches.extend(reached_branches(&u, &roster, t.scope_kind, t.scope_id));
    }
    let closed = closed_months(tx, &branches).await?;
    let ids: Vec<Uuid> = roster.iter().map(|p| p.id).collect();
    let excused = owing_no_schedule(tx, caller.org_id, input.effective_from, &ids).await?;
    let p = preview(caller, &u, &roster, &excused, input, today_kst(), &closed)?;
    Ok((u, p))
}

/// Who a scope is opened for: the person it names, before they start and after they left too.
/// Every other scope is judged by itself.
async fn opened(
    tx: &mut Transaction<'_, Postgres>,
    level: Level,
    id: Uuid,
) -> Result<Vec<Person>, ScheduleStoreError> {
    if level != Level::Person {
        return Ok(Vec::new());
    }
    let person = person_near(tx, id, today_kst()).await?;
    Ok(person.map(|(_, p)| p).into_iter().collect())
}

impl PgAttendanceStore {
    pub async fn preview_schedule(
        &self,
        caller: &CallerScope,
        input: AssignInput,
    ) -> Result<SchedulePreview, ScheduleStoreError> {
        let caller = caller.clone();
        with_org_conn::<_, _, ScheduleStoreError>(
            &self.pool,
            OrgId::from_uuid(caller.org_id),
            move |tx| Box::pin(async move { Ok(plan(tx, &caller, &input).await?.1) }),
        )
        .await
    }

    pub async fn assign_schedule(
        &self,
        caller: &CallerScope,
        key: &str,
        input: AssignInput,
    ) -> Result<(AssignReceipt, bool), ScheduleStoreError> {
        let targets: Vec<_> = input
            .targets
            .iter()
            .map(|t| {
                json!([
                    t.scope_kind,
                    t.scope_id,
                    t.rotation_start.map(|d| d.to_string()),
                    t.start_choice
                ])
            })
            .collect();
        let print = fingerprint(&json!([
            targets,
            input.pattern_id,
            input.effective_from.to_string(),
            input.effective_to.map(|d| d.to_string()),
            input.reason,
            input.evidence_ref
        ]));
        let (caller, key) = (caller.clone(), key.to_owned());
        with_audits::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let key = claim_key(tx, &caller, &key).await?;
                let prior: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, request_fingerprint FROM attendance_schedule_layers WHERE idempotency_key = $1")
                    .bind(&key).fetch_all(tx.as_mut()).await?;
                queue_attendance_change(tx, caller.org_id, AttendanceQueue::Schedules).await?;
                lock_out_closes(tx, caller.org_id).await?;
                let (u, preview) = plan(tx, &caller, &input).await?;
                if let Some((_, f)) = prior.first() {
                    if *f != print {
                        return Err(ScheduleStoreError::Conflict(codes::IDEMPOTENCY_KEY_REUSED));
                    }
                    let layers = reads(tx, &u, caller.org_wide, "l.idempotency_key = $2 AND $1::uuid IS NOT NULL", Uuid::nil(), Some(&key)).await?;
                    return Ok(((AssignReceipt { layers, people_changed: preview.people_changed }, false), vec![]));
                }
                if let Some(r) = preview.refusals.first() {
                    return Err(refusal(r.code));
                }
                let rotation = matches!(u.patterns.get(&input.pattern_id).map(|p| &p.spec.pattern), Some(PatternSpec::Rotation { .. }));
                let mut events = Vec::new();
                for t in &input.targets {
                    let id = Uuid::new_v4();
                    let col = match t.scope_kind {
                        Level::LegalEntity => "legal_entity_id",
                        Level::Workplace => "workplace_id",
                        Level::Department => "org_unit_id",
                        Level::Crew => "crew_id",
                        Level::Person => "employee_id",
                    };
                    let sql = format!(
                        "INSERT INTO attendance_schedule_layers (id, org_id, scope_kind, {col}, pattern_id, effective_from, effective_to, \
                         rotation_start, start_choice, reason, evidence_ref, version, created_by, idempotency_key, request_fingerprint) \
                         SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, COALESCE(max(version), 0) + 1, $12, $13, $14 \
                         FROM attendance_schedule_layers WHERE scope_kind = $3 AND {col} = $4"
                    );
                    sqlx::query(sqlx::AssertSqlSafe(&*sql))
                        .bind(id).bind(caller.org_id).bind(t.scope_kind.as_str()).bind(t.scope_id).bind(input.pattern_id)
                        .bind(input.effective_from).bind(input.effective_to)
                        .bind(t.rotation_start.or(rotation.then_some(input.effective_from)))
                        .bind(t.start_choice.and_then(|c| i16::try_from(c).ok()))
                        .bind(&input.reason).bind(input.evidence_ref.as_deref().map(str::trim).filter(|e| !e.is_empty()))
                        .bind(caller.user_id).bind(&key).bind(&print)
                        .execute(tx.as_mut()).await?;
                    events.push(audit(&caller, "attendance.schedule.assign", "attendance_schedule_layer", id,
                        json!({"scope_kind": t.scope_kind, "scope_id": t.scope_id, "pattern_id": input.pattern_id, "effective_from": input.effective_from.to_string()}))?);
                }
                let layers = reads(tx, &u, caller.org_wide, "l.idempotency_key = $2 AND $1::uuid IS NOT NULL", Uuid::nil(), Some(&key)).await?;
                Ok(((AssignReceipt { layers, people_changed: preview.people_changed }, true), events))
            })
        })
        .await
    }

    pub async fn cancel_layer(
        &self,
        caller: &CallerScope,
        id: Uuid,
        input: ReasonInput,
    ) -> Result<LayerRead, ScheduleStoreError> {
        let reason = input.reason.trim().to_owned();
        if reason.is_empty() || reason.chars().count() > 500 {
            return Err(ScheduleStoreError::Invalid(codes::REASON_REQUIRED));
        }
        let caller = caller.clone();
        with_audits::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                lock_out_closes(tx, caller.org_id).await?;
                let row = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {}, status FROM attendance_schedule_layers WHERE id = $1 FOR UPDATE", super::universe::LAYER_COLUMNS)))
                    .bind(id).fetch_optional(tx.as_mut()).await?.ok_or(ScheduleStoreError::NotFound(codes::LAYER_NOT_FOUND))?;
                let layer = super::universe::layer_from_row(&row)?;
                let org = load_org(tx).await?;
                let u = Universe::load(tx, org, (layer.from.year(), layer.from.year())).await?;
                let roster = opened(tx, layer.level, layer.scope_id).await?;
                let own = authorize_scope(&caller, &u, &roster, layer.level, layer.scope_id)?;
                let status: String = row.try_get("status")?;
                if status != "ACTIVE" {
                    return Err(ScheduleStoreError::Conflict(codes::LAYER_ALREADY_CANCELLED));
                }
                check_cancel(today_kst(), layer.from)?;
                let planned = load_roster(tx, layer.from, None).await?;
                let mut branches = reached_branches(&u, &planned, layer.level, layer.scope_id);
                // Whoever comes there later has the schedule too. A person may have moved since `own` was theirs.
                if layer.level != Level::Person {
                    branches.push(own);
                }
                if reaches_closed(layer.from, layer.to, &closed_months(tx, &branches).await?) {
                    return Err(ScheduleRefusal::MonthClosed.into());
                }
                sqlx::query("UPDATE attendance_schedule_layers SET status = 'CANCELLED', cancel_reason = $2, cancelled_by = $3, cancelled_at = now() WHERE id = $1")
                    .bind(id).bind(&reason).bind(caller.user_id).execute(tx.as_mut()).await?;
                let event = audit(&caller, "attendance.schedule.cancel", "attendance_schedule_layer", id, json!({"reason": reason}))?;
                let read = reads(tx, &u, caller.org_wide, "l.id = $1 AND $2::text IS NULL", id, None).await?.pop().ok_or(ScheduleStoreError::NotFound(codes::LAYER_NOT_FOUND))?;
                Ok((read, vec![event]))
            })
        })
        .await
    }

    pub async fn list_layers(
        &self,
        caller: &CallerScope,
        level: Level,
        scope_id: Uuid,
    ) -> Result<Items<LayerRead>, ScheduleStoreError> {
        let caller = caller.clone();
        with_org_conn::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let today = today_kst();
                let org = load_org(tx).await?;
                let u = Universe::load(tx, org, (today.year(), today.year())).await?;
                let roster = opened(tx, level, scope_id).await?;
                authorize_scope(&caller, &u, &roster, level, scope_id)?;
                let items = reads(tx, &u, caller.org_wide, "l.scope_kind = $2 AND COALESCE(l.legal_entity_id, l.workplace_id, l.org_unit_id, l.crew_id, l.employee_id) = $1", scope_id, Some(level.as_str())).await?;
                Ok(Items { items })
            })
        })
        .await
    }
}
