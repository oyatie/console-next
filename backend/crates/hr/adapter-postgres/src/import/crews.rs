// SPDX-License-Identifier: LicenseRef-Proprietary
//! The crews an applied import names (its crew column), as a command of its
//! own after the people are placed: read first (what would be made, joined
//! and held), then confirmed. Each person joins the crew of that name at the
//! workplace they are placed at today; one already in it is left as is, one
//! in another crew is held. No schedule is made, no membership ended, and a
//! rollback of the import leaves the crews as they are. A replay of the same
//! key answers what the first call did.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_adapter_postgres::schedule::import_crews::{
    ImportCrewPlan, join_import_crews,
};
use console_attendance_application::CallerScope;
use console_hr_domain::import::plan_own::{MAKERS_RECORD, OWN_RECORD};
use console_kernel_core::{AuditAction, AuditEvent, KernelError, TraceContext};
use console_platform_authz::{Feature, Principal, feature_branches};
use console_platform_db::idempotency::{
    IdempotencyClaim, claim_idempotency_key, complete_idempotency_key,
};
use console_platform_db::with_audits;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use super::apply_drive_helpers::flag_own_lines;
use super::own_lines::{makers, own_lines};
use super::reconcile::{applied_run, plan_cte};
use crate::authz::authorize_hr_org_wide;
use crate::{HrError, HrService};

const OPERATION: &str = "employee_import.crews";

/// A person the command could not put in their crew, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCrewPerson {
    pub employee_id: Uuid,
    pub name: String,
    /// `crew_membership_overlap`: in another crew today or later;
    /// `crew_name_invalid`: the name is over 40 characters;
    /// `schedule_month_closed`: attendance of this or a later month is closed at the workplace;
    /// `crew_unplaced`: not placed at a workplace today;
    /// `own_record`: the caller, `makers_record`: another person who made this import; somebody else
    /// puts them in a crew.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCrew {
    pub workplace_id: Uuid,
    pub workplace_name: String,
    pub name: String,
    /// Absent in a preview of a crew still to make.
    pub crew_id: Option<Uuid>,
    /// Made by the command (a preview: to make).
    pub created: bool,
    pub joined: usize,
    pub unchanged: usize,
    pub held: Vec<ImportCrewPerson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCrews {
    pub run_id: Uuid,
    /// False: a preview, nothing written.
    pub applied: bool,
    pub crews: Vec<ImportCrew>,
    pub held: Vec<ImportCrewPerson>,
}

/// The caller's crew scope: where the grant the attendance crew commands take
/// (`attendance_exception_manage`) admits them, the whole tenant or some branches.
fn crew_scope(p: &Principal) -> Result<CallerScope, HrError> {
    let audience =
        feature_branches(p, &[Feature::AttendanceExceptionManage]).map_err(HrError::from_kernel)?;
    if audience.is_empty() {
        return Err(HrError::from_kernel(KernelError::forbidden(
            "crew assignment is not granted",
        )));
    }
    let branch_ids = audience.branch_ids();
    Ok(CallerScope {
        org_id: *p.org_id.as_uuid(),
        user_id: *p.user_id.as_uuid(),
        org_wide: branch_ids.is_none(),
        branch_ids: branch_ids.unwrap_or_default(),
    })
}

fn crew_error(e: ScheduleStoreError) -> HrError {
    match e {
        ScheduleStoreError::Forbidden => HrError::from_kernel(KernelError::forbidden(
            "a crew of this import is at a workplace outside your crew scope",
        )),
        ScheduleStoreError::Sql(e) => e.into(),
        ScheduleStoreError::Database(e) => e.into(),
        other => HrError::internal(format!("import crews: {other}")),
    }
}

impl HrService {
    /// The crews of an applied run: a preview with no `key`, else the command.
    /// The crew grant is asked for only when the file names a crew.
    pub async fn import_crews(
        &self,
        principal: Principal,
        run_id: Uuid,
        key: Option<String>,
    ) -> Result<ImportCrews, HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
        let caller = principal.clone();
        let org = *principal.org_id.as_uuid();
        let (actor, principal_org) = (principal.user_id, principal.org_id);
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let write = key.is_some();
                applied_run(tx, org, run_id, write).await?;
                if let Some(key) = &key {
                    match claim_idempotency_key(tx, OPERATION, key, &json!({ "run_id": run_id })).await? {
                        IdempotencyClaim::Replay(value) => {
                            let done = serde_json::from_value(value)
                                .map_err(|_| HrError::internal("import crews replay"))?;
                            return Ok((done, vec![]));
                        }
                        IdempotencyClaim::Mismatch => return Err(crate::idempotency::idempotency_key_reused()),
                        IdempotencyClaim::Fresh => {}
                    }
                }
                let named = sqlx::query(concat!(
                    plan_cte!(),
                    "SELECT p.employee_id, p.name, btrim(r.canonical_row->'canonical'->>'crew') AS crew \
                     FROM plan p JOIN data_import_rows r \
                       ON r.org_id = $1 AND r.run_id = $2 AND r.source_key = p.source_key \
                     WHERE p.employee_id IS NOT NULL AND p.outcome IN ('insert', 'update', 'unchanged') \
                       AND COALESCE(btrim(r.canonical_row->'canonical'->>'crew'), '') <> '' \
                     ORDER BY p.sheet, p.row_no"
                ))
                .bind(org)
                .bind(run_id)
                .fetch_all(tx.as_mut())
                .await?
                .into_iter()
                .map(|row| Ok((row.try_get::<Uuid, _>(0)?, row.try_get::<String, _>(1)?, row.try_get::<String, _>(2)?)))
                .collect::<Result<Vec<_>, sqlx::Error>>()?;
                let people: Vec<Uuid> = named.iter().map(|(id, ..)| *id).collect();
                let who = makers(tx, principal_org, run_id, actor).await?;
                let mut own = own_lines(tx, principal_org, who, &people).await?;
                let mut members: Vec<(Uuid, String)> = named.iter().map(|(id, _, crew)| (*id, crew.clone())).collect();
                let seed = format!("{run_id}:{}", key.as_deref().unwrap_or_default());
                if !own.left.is_empty() {
                    // Somebody already in their crew asks for no change.
                    let (plan, _) = join_import_crews(tx, &crew_scope(&caller)?, &seed, &members, false)
                        .await
                        .map_err(crew_error)?;
                    own.left.retain(|id| plan.crews.iter().any(|crew| crew.joined.contains(id)));
                    members.retain(|(id, _)| !own.left.contains(id));
                }
                let (plan, mut events) = if members.is_empty() {
                    (ImportCrewPlan::default(), Vec::new())
                } else {
                    join_import_crews(tx, &crew_scope(&caller)?, &seed, &members, write)
                        .await
                        .map_err(crew_error)?
                };
                if write {
                    let joins = |id: &Uuid| plan.crews.iter().any(|crew| crew.joined.contains(id));
                    let flagged = own.passed.into_iter().filter(|(_, id)| joins(id)).collect();
                    flag_own_lines(tx, principal_org, run_id, flagged).await?;
                }
                let left: Vec<Uuid> = own.left.into_iter().collect();
                let mine = own_lines(tx, principal_org, [actor].into(), &left).await?.left;
                let own = left.into_iter().map(|id| (id, if mine.contains(&id) { OWN_RECORD } else { MAKERS_RECORD }));
                let done = answer(run_id, write, &plan, &named, own.collect());
                if let Some(key) = &key {
                    let joined: usize = done.crews.iter().map(|c| c.joined).sum();
                    let held = done.held.len() + done.crews.iter().map(|c| c.held.len()).sum::<usize>();
                    events.push(AuditEvent::new(
                        Some(actor),
                        AuditAction::new("data_import.crews").map_err(HrError::from_kernel)?,
                        "data_import_run",
                        run_id.to_string(),
                        TraceContext::generate(),
                        time::OffsetDateTime::now_utc(),
                    )
                    .with_source(console_kernel_core::AuditSource::Import)
                    .with_org(principal_org)
                    .with_snapshots(None, Some(json!({ "run_id": run_id, "crews": done.crews.len(),
                        "created": done.crews.iter().filter(|c| c.created).count(), "joined": joined, "held": held }))));
                    let value = serde_json::to_value(&done).map_err(|_| HrError::internal("import crews answer"))?;
                    complete_idempotency_key(tx, OPERATION, key, &value).await?;
                }
                Ok((done, events))
            })
        })
        .await
    }
}

fn answer(
    run_id: Uuid,
    applied: bool,
    plan: &ImportCrewPlan,
    named: &[(Uuid, String, String)],
    own: Vec<(Uuid, &str)>,
) -> ImportCrews {
    let person = |id: Uuid, reason: &str| ImportCrewPerson {
        employee_id: id,
        name: named
            .iter()
            .find(|(e, ..)| *e == id)
            .map(|(_, n, _)| n.clone())
            .unwrap_or_default(),
        reason: reason.to_owned(),
    };
    ImportCrews {
        run_id,
        applied,
        crews: plan
            .crews
            .iter()
            .map(|c| ImportCrew {
                workplace_id: c.workplace_id,
                workplace_name: c.workplace_name.clone(),
                name: c.name.clone(),
                crew_id: c.crew_id,
                created: c.created,
                joined: c.joined.len(),
                unchanged: c.unchanged.len(),
                held: c
                    .held
                    .iter()
                    .map(|(id, reason)| person(*id, reason))
                    .collect(),
            })
            .collect(),
        held: plan
            .unplaced
            .iter()
            .map(|id| person(*id, "crew_unplaced"))
            .chain(own.iter().map(|(id, whose)| person(*id, whose)))
            .collect(),
    }
}
