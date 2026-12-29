//! Correction (A3-correct), record void (A3-void) and bulk undo (A3-receipt).

use console_attendance_application::CallerScope;
use console_attendance_application::records::{
    CellInput, CorrectInput, Evidence, UndoInput, VoidInput,
};
use console_attendance_application::records_read::{MarkCounts, SaveReceipt};
use console_attendance_domain::records::Declared;
use console_kernel_core::OrgId;
use console_platform_db::{AttendanceQueue, queue_attendance_change, with_audits};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::BoardAccessFuture;
use super::cells::{Judging, Outcome, judge};
use super::entries::{current, one};
use super::next_month::retire_next_month;
use super::own_record::{recorded_alone, records_alone};
use super::roster::{load_members, own_employee};
use super::save::{check_evidence, tally, write_batch};
use super::save_rules::{deltas, refusal_of};
use super::write_reach::WriteReach;
use crate::PgAttendanceStore;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::Universe;
use crate::schedule::{
    ScheduleStoreError, audit, claim_key, closed_months, codes, fingerprint, lock_months,
};

fn reason_of(raw: &str) -> Result<String, ScheduleStoreError> {
    let r = raw.trim();
    if r.is_empty() || r.chars().count() > 500 {
        return Err(ScheduleStoreError::Invalid(codes::REASON_REQUIRED));
    }
    Ok(r.to_owned())
}

/// The entry must still be the person-day's current one.
async fn current_entry(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(Uuid, Date), ScheduleStoreError> {
    let (employee, date, entry) = one(tx, id)
        .await?
        .ok_or(ScheduleStoreError::NotFound(codes::ENTRY_NOT_FOUND))?;
    let now = current(tx, date, date, Some(&[employee])).await?;
    if entry.undone || now.get(&(employee, date)).map(|e| e.id) != Some(id) {
        return Err(ScheduleStoreError::Conflict(codes::ENTRY_SUPERSEDED));
    }
    Ok((employee, date))
}

impl PgAttendanceStore {
    /// Correction (`value = Some`) or record void (`None`) of one current entry.
    #[allow(clippy::too_many_arguments)]
    async fn amend<F>(
        &self,
        caller: &CallerScope,
        key: &str,
        id: Uuid,
        value: Option<(String, bool, Option<Declared>, u32)>,
        clocked_at: Option<OffsetDateTime>,
        reason: String,
        evidence: Evidence,
        approve: F,
    ) -> Result<(SaveReceipt, bool), ScheduleStoreError>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        check_evidence(&evidence)?;
        let reason = reason_of(&reason)?;
        let mut intent = json!([id, value.as_ref().map(|v| &v.0), reason, evidence]);
        if let Some(hours) = value.as_ref().and_then(|v| v.2) {
            intent
                .as_array_mut()
                .ok_or(ScheduleStoreError::Corrupt("amend intent"))?
                .push(json!(hours));
        }
        if let Some(shown) = value.as_ref().map(|v| v.3).filter(|m| *m > 0) {
            intent
                .as_array_mut()
                .ok_or(ScheduleStoreError::Corrupt("amend intent"))?
                .push(json!({ "approves_minutes": shown }));
        }
        if value.as_ref().is_some_and(|v| v.1) {
            intent
                .as_array_mut()
                .ok_or(ScheduleStoreError::Corrupt("amend intent"))?
                .push(json!(true));
        }
        if let Some(at) = clocked_at {
            intent
                .as_array_mut()
                .ok_or(ScheduleStoreError::Corrupt("amend intent"))?
                .push(json!({ "clocked_at": at.unix_timestamp_nanos().to_string() }));
        }
        let print = fingerprint(&intent);
        let (caller, key) = (caller.clone(), key.to_owned());
        let hours = self.declared_hours;
        with_audits::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let key = claim_key(tx, &caller, &key).await?;
                let prior: Option<(Uuid, String)> = sqlx::query_as("SELECT id, request_fingerprint FROM attendance_batches WHERE idempotency_key = $1")
                    .bind(&key)
                    .fetch_optional(tx.as_mut())
                    .await?;
                if let Some((batch, f)) = prior {
                    if f != print {
                        return Err(ScheduleStoreError::Conflict(codes::IDEMPOTENCY_KEY_REUSED));
                    }
                    let receipt = SaveReceipt { batch_id: batch, saved: 1, unchanged: 0, closes: MarkCounts::default(), opens: MarkCounts::default(), adjusted: Vec::new() };
                    return Ok(((receipt, false), vec![]));
                }
                queue_attendance_change(tx, caller.org_id, AttendanceQueue::Records).await?;
                // Before the entry is looked for: who may write nobody's hours learns nothing of it.
                WriteReach::load(tx, &caller).await?;
                let (employee, date) = current_entry(tx, id).await?;
                let cell = CellInput { employee_id: employee, work_date: date, value: value.as_ref().map(|v| v.0.clone()).unwrap_or_default(), long_span_confirmed: value.as_ref().is_some_and(|v| v.1), base_entry_id: Some(id), hours: value.as_ref().and_then(|v| v.2), approves_minutes: value.as_ref().map_or(0, |v| v.3), clocked_at };
                let judged = judge(tx, &caller, vec![cell], if value.is_none() { Judging::Void } else { Judging::Save }, hours).await?;
                // Asked for by its id: whose day it is stays unsaid.
                if !caller.org_wide && matches!(judged[0].outcome, Outcome::Refused(codes::NOT_ON_ROSTER)) {
                    return Err(ScheduleStoreError::Forbidden);
                }
                if let Some(refusal) = refusal_of(&judged) {
                    return Err(refusal);
                }
                let (saved, unchanged) = tally(&judged);
                let (closes, opens) = deltas(&judged);
                let source = if value.is_some() { "CORRECTION" } else { "VOID" };
                let (batch, mut events) = write_batch(tx, &caller, (key.as_str(), print.as_str()), (source, &evidence), &judged, Some((id, reason.as_str()))).await?;
                events.extend(super::save_rules::approve_as_shown(tx, &caller, &judged, approve).await?);
                let adjusted = judged.iter().flat_map(|j| j.adjusted.iter().copied()).collect();
                Ok(((SaveReceipt { batch_id: batch, saved, unchanged, closes, opens, adjusted }, true), events))
            })
        })
        .await
    }

    pub async fn correct_entry(
        &self,
        caller: &CallerScope,
        key: &str,
        id: Uuid,
        input: CorrectInput,
    ) -> Result<(SaveReceipt, bool), ScheduleStoreError> {
        self.correct_entry_approving(caller, key, id, input, |_| {
            Box::pin(async { Err(ScheduleStoreError::Forbidden) })
        })
        .await
    }

    /// A correction whose typed overtime is approved when the typist may approve for the
    /// person: `approve` loads who that is.
    pub async fn correct_entry_approving<F>(
        &self,
        caller: &CallerScope,
        key: &str,
        id: Uuid,
        input: CorrectInput,
        approve: F,
    ) -> Result<(SaveReceipt, bool), ScheduleStoreError>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        self.amend(
            caller,
            key,
            id,
            Some((
                input.value,
                input.long_span_confirmed,
                input.hours,
                input.approves_minutes,
            )),
            input.clocked_at,
            input.reason,
            input.evidence,
            approve,
        )
        .await
    }

    pub async fn void_entry(
        &self,
        caller: &CallerScope,
        key: &str,
        id: Uuid,
        input: VoidInput,
    ) -> Result<(SaveReceipt, bool), ScheduleStoreError> {
        self.amend(
            caller,
            key,
            id,
            None,
            None,
            input.reason,
            input.evidence,
            |_| Box::pin(async { Err(ScheduleStoreError::Forbidden) }),
        )
        .await
    }

    /// Bulk undo: the whole batch stops counting until its month closes.
    pub async fn undo_batch(
        &self,
        caller: &CallerScope,
        batch: Uuid,
        input: UndoInput,
    ) -> Result<SaveReceipt, ScheduleStoreError> {
        let reason = reason_of(&input.reason)?;
        let caller = caller.clone();
        with_audits::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let reach = WriteReach::load(tx, &caller).await?;
                let row: Option<(bool, i32)> = sqlx::query_as("SELECT undone_at IS NOT NULL, cells FROM attendance_batches WHERE id = $1 FOR UPDATE")
                    .bind(batch)
                    .fetch_optional(tx.as_mut())
                    .await?;
                let (undone, cells) = row.ok_or(ScheduleStoreError::NotFound(codes::BATCH_NOT_FOUND))?;
                if undone {
                    return Err(ScheduleStoreError::Conflict(codes::BATCH_ALREADY_UNDONE));
                }
                let days: Vec<(Uuid, Date)> = sqlx::query_as("SELECT employee_id, work_date FROM attendance_entries WHERE batch_id = $1")
                    .bind(batch)
                    .fetch_all(tx.as_mut())
                    .await?;
                let (first, last) = (days.iter().map(|d| d.1).min(), days.iter().map(|d| d.1).max());
                let (Some(first), Some(last)) = (first, last) else {
                    return Err(ScheduleStoreError::NotFound(codes::BATCH_NOT_FOUND));
                };
                let org = load_org(tx).await?;
                let u = Universe::load(tx, org, (first.year(), last.year())).await?;
                let ids: Vec<Uuid> = days.iter().map(|d| d.0).collect();
                let members = load_members(tx, first, last, Some(&ids)).await?;
                let mut branches = Vec::new();
                for (employee, date) in &days {
                    let p = members.iter().find(|m| m.id == *employee).and_then(|m| m.on(*date));
                    if !p.as_ref().map_or(reach.unplaced(), |p| reach.covers(&u, p)) {
                        return Err(ScheduleStoreError::Forbidden);
                    }
                    branches.push(p.as_ref().and_then(|p| branch_of(&u, p)));
                }
                if let Some(own) = own_employee(tx, caller.user_id).await?.filter(|own| ids.contains(own)) {
                    let dates: Vec<_> = days.iter().filter(|(who, _)| *who == own).map(|(_, date)| *date).collect();
                    let mine = members.iter().find(|m| m.id == own);
                    if !records_alone(tx, &caller, mine, &dates).await? {
                        return Err(ScheduleStoreError::Invalid(codes::OWN_ROW));
                    }
                }
                lock_months(tx, caller.org_id, days.iter().map(|d| d.1)).await?;
                let closed = closed_months(tx, &branches).await?;
                if days.iter().any(|(_, d)| closed.contains(&(d.year(), u8::from(d.month())))) {
                    return Err(ScheduleStoreError::Conflict(codes::BATCH_MONTH_CLOSED));
                }
                sqlx::query("UPDATE attendance_batches SET undone_at = now(), undone_by = $2, undo_reason = $3 WHERE id = $1")
                    .bind(batch)
                    .bind(caller.user_id)
                    .bind(&reason)
                    .execute(tx.as_mut())
                    .await?;
                retire_next_month(tx, &days).await?;
                let own = recorded_alone(tx, &caller, Some(batch), &days).await?;
                let event = audit(&caller, "attendance.entries.undo", "attendance_batch", batch, json!({"reason": reason}))?;
                let receipt = SaveReceipt { batch_id: batch, saved: i64::from(cells), unchanged: 0, closes: MarkCounts::default(), opens: MarkCounts::default(), adjusted: Vec::new() };
                Ok((receipt, [event].into_iter().chain(own).collect()))
            })
        })
        .await
    }
}
