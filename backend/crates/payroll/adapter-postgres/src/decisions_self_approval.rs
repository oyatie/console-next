// SPDX-License-Identifier: LicenseRef-Proprietary
//! Self-approval detection on payroll run decisions: raises an idempotent
//! `anomaly.self_approval` finding whenever an approver who commits `APPROVE`
//! also created the payroll run, attested its attendance close, resolved
//! exceptions on that run, or has their own payroll line in the run (directly
//! or via another account/employee bound to the same natural person).

use console_kernel_core::OrgId;
use console_platform_db::{OpenFinding, upsert_open_finding_best_effort_tx};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::lifecycle::{LifecycleError, RunHead};

async fn same_actor_or_person(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
    other: Option<Uuid>,
) -> Result<bool, LifecycleError> {
    let Some(other) = other else {
        return Ok(false);
    };
    if actor == other {
        return Ok(true);
    }
    let same_person: bool = sqlx::query_scalar(
        "SELECT dp.maker_person IS NOT NULL \
         AND dp.checker_person IS NOT NULL \
         AND NOT public.console_independent_people($1, $2, $3) \
         FROM public.console_decision_people($1, $2, $3) dp",
    )
    .bind(org_id)
    .bind(other)
    .bind(actor)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(same_person)
}

async fn actor_has_line_in_run(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    actor: Uuid,
) -> Result<bool, LifecycleError> {
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
            SELECT 1 \
            FROM payroll_draft_lines l \
            JOIN users actor_u \
              ON actor_u.org_id = l.org_id \
             AND actor_u.id = $2 \
            LEFT JOIN employee_person_bindings actor_bind \
              ON actor_bind.org_id = actor_u.org_id \
             AND actor_bind.employee_id = actor_u.employee_id \
            LEFT JOIN employee_person_bindings line_bind \
              ON line_bind.org_id = l.org_id \
             AND line_bind.employee_id = l.employee_id \
            WHERE l.org_id = $1 \
              AND l.run_id = $3 \
              AND l.employee_id IS NOT NULL \
              AND ( \
                  l.employee_id = actor_u.employee_id \
                  OR ( \
                      actor_bind.person_id IS NOT NULL \
                      AND actor_bind.person_id = line_bind.person_id \
                  ) \
                  OR ( \
                      actor_u.person_id IS NOT NULL \
                      AND actor_u.person_id = line_bind.person_id \
                  ) \
              ) \
        )",
    )
    .bind(org_id)
    .bind(actor)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(present)
}

pub(crate) async fn record_if_self_prepared(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
    actor: Uuid,
) -> Result<(), LifecycleError> {
    let created_by_self = same_actor_or_person(tx, run.org_id, actor, run.created_by).await?;
    let attested_by = run
        .close_receipt
        .as_ref()
        .and_then(|v| v.get("attested_by"))
        .and_then(|v| v.as_str())
        .and_then(|raw| Uuid::parse_str(raw).ok());
    let attested_close_by_self = same_actor_or_person(tx, run.org_id, actor, attested_by).await?;
    let resolvers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT resolved_by FROM payroll_run_exceptions \
         WHERE run_id = $1 AND resolved_by IS NOT NULL",
    )
    .bind(run.id)
    .fetch_all(tx.as_mut())
    .await?;
    let mut self_resolved_exceptions = 0_i64;
    for resolver in resolvers {
        if same_actor_or_person(tx, run.org_id, actor, Some(resolver)).await? {
            self_resolved_exceptions += 1;
        }
    }
    let own_line_in_run = actor_has_line_in_run(tx, run.org_id, run.id, actor).await?;
    if !created_by_self
        && !attested_close_by_self
        && self_resolved_exceptions == 0
        && !own_line_in_run
    {
        return Ok(());
    }
    let entity_id = run.id.to_string();
    upsert_open_finding_best_effort_tx(
        tx,
        OrgId::from_uuid(run.org_id),
        OpenFinding {
            detector_id: "anomaly.self_approval",
            entity_type: "payroll_draft_run",
            entity_id: &entity_id,
            branch_id: None,
            subject_user_id: Some(actor),
            score: 1.0,
            severity: "HIGH",
            evidence: json!({
                "action": "payroll_run.decision.approve",
                "run_id": run.id,
                "decided_by": actor,
                "submitted_by": run.submitted_by,
                "created_by": run.created_by,
                "close_attested_by": attested_by,
                "self_prepared": {
                    "created_run": created_by_self,
                    "attested_attendance_close": attested_close_by_self,
                    "resolved_exception_actors": self_resolved_exceptions,
                    "own_line_in_run": own_line_in_run,
                },
            }),
        },
    )
    .await?;
    Ok(())
}
