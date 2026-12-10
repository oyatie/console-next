// SPDX-License-Identifier: LicenseRef-Proprietary
//! Self-approval detection on payroll run decisions: raises an idempotent
//! `anomaly.self_approval` finding whenever an approver who commits `APPROVE`
//! also created the payroll run, attested its attendance close, resolved
//! exceptions on that run, or has their own payroll line in the run (directly
//! or via another account/employee bound to the same natural person).

use console_kernel_core::OrgId;
use console_platform_db::{OpenFinding, run_best_effort_finding_tx, upsert_open_finding_tx};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::lifecycle::RunHead;

/// Read-only person-equivalence check without `FOR SHARE` row locks so
/// best-effort finding detection never blocks on concurrent `users` updates.
async fn same_actor_or_person(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
    other: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let Some(other) = other else {
        return Ok(false);
    };
    if actor == other {
        return Ok(true);
    }
    let same_person: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
            SELECT 1 \
            FROM users u_actor \
            JOIN users u_other \
              ON u_other.org_id = u_actor.org_id \
             AND u_other.id = $3 \
            LEFT JOIN employee_person_bindings b_actor \
              ON b_actor.org_id = u_actor.org_id \
             AND b_actor.employee_id = u_actor.employee_id \
            LEFT JOIN employee_person_bindings b_other \
              ON b_other.org_id = u_other.org_id \
             AND b_other.employee_id = u_other.employee_id \
            WHERE u_actor.org_id = $1 \
              AND u_actor.id = $2 \
              AND ( \
                  (u_actor.employee_id IS NOT NULL \
                   AND u_actor.employee_id = u_other.employee_id) \
                  OR ( \
                      COALESCE(b_actor.person_id, u_actor.person_id) IS NOT NULL \
                      AND COALESCE(b_actor.person_id, u_actor.person_id) \
                          = COALESCE(b_other.person_id, u_other.person_id) \
                  ) \
              ) \
        )",
    )
    .bind(org_id)
    .bind(actor)
    .bind(other)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(same_person)
}

async fn actor_has_line_in_run(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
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
) {
    let run_id = run.id;
    let org_id = run.org_id;
    let submitted_by = run.submitted_by;
    let created_by = run.created_by;
    let attested_by = run
        .close_receipt
        .as_ref()
        .and_then(|v| v.get("attested_by"))
        .and_then(|v| v.as_str())
        .and_then(|raw| Uuid::parse_str(raw).ok());
    let entity_id = run_id.to_string();
    let entity_id_for_work = entity_id.clone();

    run_best_effort_finding_tx(
        tx,
        "anomaly.self_approval",
        "payroll_draft_run",
        &entity_id,
        |sp| {
            Box::pin(async move {
                let org = OrgId::from_uuid(org_id);
                if !console_platform_db::integrity_module_enabled_in_tx(sp, org).await? {
                    return Ok(());
                }
                let created_by_self = same_actor_or_person(sp, org_id, actor, created_by).await?;
                let attested_close_by_self =
                    same_actor_or_person(sp, org_id, actor, attested_by).await?;
                let resolvers: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT DISTINCT resolved_by FROM payroll_run_exceptions \
                     WHERE run_id = $1 AND resolved_by IS NOT NULL",
                )
                .bind(run_id)
                .fetch_all(sp.as_mut())
                .await?;
                let mut self_resolved_exceptions = 0_i64;
                for resolver in resolvers {
                    if same_actor_or_person(sp, org_id, actor, Some(resolver)).await? {
                        self_resolved_exceptions += 1;
                    }
                }
                let own_line_in_run = actor_has_line_in_run(sp, org_id, run_id, actor).await?;
                if !created_by_self
                    && !attested_close_by_self
                    && self_resolved_exceptions == 0
                    && !own_line_in_run
                {
                    return Ok(());
                }
                upsert_open_finding_tx(
                    sp,
                    OrgId::from_uuid(org_id),
                    OpenFinding {
                        detector_id: "anomaly.self_approval",
                        entity_type: "payroll_draft_run",
                        entity_id: &entity_id_for_work,
                        branch_id: None,
                        subject_user_id: Some(actor),
                        score: 1.0,
                        severity: "HIGH",
                        evidence: json!({
                            "action": "payroll_run.decision.approve",
                            "run_id": run_id,
                            "decided_by": actor,
                            "submitted_by": submitted_by,
                            "created_by": created_by,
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
                .await
            })
        },
    )
    .await;
}
