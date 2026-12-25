use crate::*;
use console_platform_authz::cedar_pbac::visible::EmployeeVisibility;

/// What the rehearsal borrows from other contexts: the transfer, the unit write, the placed facts.
pub(crate) type RehearsalPorts<'a> = (
    Option<&'a dyn EmploymentTransferPort>,
    Option<&'a dyn OrgUnitWritePort>,
    Option<&'a dyn PlacedFactsPort>,
);

/// UX-R3 STRUCT org-01: the preflight runs what submit runs. A change that
/// would apply is replayed inside a savepoint and rolled back, and a refusal becomes a
/// named blocker with its fix, so "preflight passed" is never followed by a 409, now or on
/// the date it is scheduled for.
/// A freeze stays the compute's warning (the hard stop is effectuate's). What it alters is
/// read inside the savepoint and again after the rollback. `routed`: the change goes through
/// approval, so it does not apply with the submission. `reader`: whom the check may name.
pub(crate) async fn dry_run_apply(
    tx: Tx<'_, '_>,
    (org, actor, now): (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    request: &RequestRow,
    ports: RehearsalPorts<'_>,
    (routed, reader): (bool, Option<&EmployeeVisibility>),
    report: &mut PreflightReport,
) -> Result<(), PgOrgChangeError> {
    if !report.blockers.is_empty() {
        return Ok(());
    }
    let immediate = today_kst() >= request.effective_date && !routed;
    sqlx::query("SAVEPOINT org_change_dry_run")
        .execute(tx.as_mut())
        .await?;
    // The freeze gate remains a warning here; the live apply still enforces it.
    let outcome = match replay_ops(tx, (org, actor, now), id, request, ports.0, ports.1).await {
        Ok(applied) => {
            let after = read_side(tx, org, &applied.people, request, ports.2).await;
            after.map(|after| (applied, after))
        }
        Err(refusal) => Err(refusal),
    };
    sqlx::query("ROLLBACK TO SAVEPOINT org_change_dry_run")
        .execute(tx.as_mut())
        .await?;
    sqlx::query("RELEASE SAVEPOINT org_change_dry_run")
        .execute(tx.as_mut())
        .await?;
    match outcome {
        Ok((applied, after)) => {
            report.headcount = applied.headcount();
            report.passed.push("CHANGE_REHEARSED".to_owned());
            let before = read_side(tx, org, &applied.people, request, ports.2).await?;
            report.effects = effects(tx, request, (&before, &after)).await?;
            Ok(())
        }
        Err(PgOrgChangeError::Frozen(_)) => end_early(tx, request, report).await,
        Err(PgOrgChangeError::Domain(refusal)) if refusal.kind != ErrorKind::Internal => {
            let about = refusal.field.and_then(|id| Uuid::parse_str(&id).ok());
            let code = refusal.code.unwrap_or("org_change_apply_refused");
            let (person, clears) = by_its_date(tx, request, code, about).await?;
            if !immediate && clears {
                return end_early(tx, request, report).await;
            }
            let people = match (person, reader) {
                (Some(person), Some(reader)) => person_named(tx, person, reader).await?,
                _ => Vec::new(),
            };
            report.blockers.push(PreflightBlocker {
                code: code.to_owned(),
                label: blocker_label(code, request.effective_date).unwrap_or(refusal.message),
                dependent_kind: "employee".to_owned(),
                count: 1,
                people,
            });
            Ok(())
        }
        Err(other) => Err(other),
    }
}

/// The rehearsal ended early at something that is gone by the change's date: the check says so
/// and counts whom the change may reach, not nobody.
async fn end_early(
    tx: Tx<'_, '_>,
    request: &RequestRow,
    report: &mut PreflightReport,
) -> Result<(), PgOrgChangeError> {
    report.headcount = people_in_reach(tx, request).await?;
    report.warnings.push(checked_in_part());
    Ok(())
}

pub(crate) const CHECKED_IN_PART: &str = "CHECKED_IN_PART";

pub(crate) fn checked_in_part() -> PreflightWarning {
    PreflightWarning {
        code: CHECKED_IN_PART.to_owned(),
        label: "Checked only in part; the rest is checked on the effective date".to_owned(),
        dependent_kind: None,
        count: None,
        acknowledge: false,
        changes: Vec::new(),
    }
}

/// Whom a refusal is `about`, and whether what refuses the change today is gone by its date: a
/// closing branch or region is emptied during settlement, a closed period can be reopened (it
/// stays the compute's warning), and an appointment due by then runs before the change does.
/// shortcut: such a refusal ends the rehearsal, so one of someone after them is first seen on
/// the date; replay the appointments first if that comes up.
async fn by_its_date(
    tx: Tx<'_, '_>,
    request: &RequestRow,
    code: &str,
    about: Option<Uuid>,
) -> Result<(Option<Uuid>, bool), PgOrgChangeError> {
    let emptied =
        request.kind == OrgChangeKind::Dissolve && request.target.kind != TargetKind::OrgUnit;
    if code != "lifecycle_schedule_conflict" {
        return Ok((about, emptied || code == PERIOD_LOCKED));
    }
    let appointment: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT employee_id, effective_date <= $2 FROM employee_lifecycle_events WHERE id = $1",
    )
    .bind(about)
    .bind(request.effective_date.to_string())
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(appointment.map_or((None, emptied), |(person, past)| {
        (Some(person), emptied || past)
    }))
}

/// The blocker's words: what stops the change and the fix (decisions #18).
fn blocker_label(code: &str, on: Date) -> Option<String> {
    let next = on.next_day().unwrap_or(on);
    Some(match code {
        "assignment_starts_on_move_date" => format!(
            "적용일({on})에 사업장 배치가 시작되는 사람이 있어 같은 날 옮길 수 없습니다 · 적용일을 {next}로 바꾸십시오"
        ),
        "employee_unassigned" => {
            "법인·사업장이 기록되지 않은 사람이 있습니다 · 먼저 인사카드에 기록하십시오".to_owned()
        }
        "lifecycle_schedule_conflict" => {
            "옮길 사람에게 적용일 뒤로 예약된 발령이 있습니다 · 그 예약을 먼저 정리하십시오"
                .to_owned()
        }
        "assignment_after_move" => {
            "옮길 사람에게 적용일 뒤의 사업장 배치가 있습니다 · 그 배치를 먼저 정리하십시오"
                .to_owned()
        }
        "workplace_not_open" => {
            "닫혔거나 아직 열지 않은 사업장으로는 옮길 수 없습니다 · 열린 사업장을 고르십시오"
                .to_owned()
        }
        "transfer_cross_entity" | "entity_change_needs_group_transfer" => {
            "다른 법인으로 옮기는 것은 전적입니다 · 전적으로 처리하십시오".to_owned()
        }
        _ => return None,
    })
}
