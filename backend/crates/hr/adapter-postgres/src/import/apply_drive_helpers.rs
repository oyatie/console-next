// SPDX-License-Identifier: LicenseRef-Proprietary
//! Helper methods split from `apply_drive.rs` to stay under the file-size cap.

use console_kernel_core::{OrgId, UserId};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use uuid::Uuid;

use crate::import::apply::apply_support_reference;
use crate::import::apply_job::{ApplyJob, STALE_AFTER_SECS, progress_audit, read_job, write_job};
use crate::import::apply_progress;
use crate::own_record::record_break_glass;
use crate::{HrError, HrService};

/// The one transaction of an apply or an undo job is background work, not a request: it and each of its
/// statements take ten minutes instead of the serving role's caps. Postgres keeps a running
/// transaction's timer when the cap is only raised, so that cap is turned off and on again,
/// which starts the new timer here. Nobody sits in front of it, so it also waits that long for a
/// lock: a month being closed for thousands of people holds one longer than a request may wait.
pub(crate) async fn lift_serving_cap(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<(), HrError> {
    sqlx::raw_sql(
        "SET LOCAL transaction_timeout = 0; SET LOCAL transaction_timeout = '10min'; \
         SET LOCAL statement_timeout = '10min'; SET LOCAL lock_timeout = '10min'",
    )
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The own lines a sole-holder operations account writes, each flagged for review once per
/// import, whichever of its steps comes first.
pub(super) async fn flag_own_lines(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    run: Uuid,
    lines: Vec<(UserId, Uuid)>,
) -> Result<(), HrError> {
    for (who, employee) in lines {
        let flagged: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM audit_events WHERE org_id = $1 AND target_type = 'employee' \
               AND target_id = $2 AND actor = $3 AND action = 'authz.own_record.break_glass' \
               AND after_snap->>'import_run_id' = $4)",
        )
        .bind(org.as_uuid())
        .bind(employee.to_string())
        .bind(who.as_uuid())
        .bind(run.to_string())
        .fetch_one(tx.as_mut())
        .await?;
        if !flagged {
            let feature = Feature::EmployeeDirectoryManage;
            record_break_glass(tx, org, who, employee, feature, Some(run)).await?;
        }
    }
    Ok(())
}

pub(super) async fn fresh(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(apply_heartbeat_at > now() - make_interval(secs => $3), false) \
           FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .bind(f64::from(STALE_AFTER_SECS))
    .fetch_one(tx.as_mut())
    .await?)
}

impl HrService {
    pub(super) async fn save_apply_job(&self, org: OrgId, job: &ApplyJob) -> Result<(), HrError> {
        let job = job.clone();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                sqlx::query("SELECT 1 FROM data_import_runs WHERE org_id=$1 AND id=$2 FOR UPDATE")
                    .bind(org.as_uuid())
                    .bind(job.run_id)
                    .execute(tx.as_mut())
                    .await?;
                if read_job(tx, *org.as_uuid(), job.run_id)
                    .await?
                    .is_some_and(|stored| stored.state == "done")
                {
                    return Ok(((), Vec::new()));
                }
                if job.state == "applying" {
                    apply_progress::reset(tx, *org.as_uuid(), &job).await?;
                }
                write_job(tx, *org.as_uuid(), &job).await?;
                let audit = progress_audit(org, &job)?;
                Ok(((), vec![audit]))
            })
        })
        .await
    }

    pub(super) async fn fail_apply_job(
        &self,
        org: OrgId,
        job: ApplyJob,
        error: HrError,
    ) -> HrError {
        let support_ref = apply_support_reference();
        if error.status.is_server_error() && error.status != http::StatusCode::SERVICE_UNAVAILABLE {
            tracing::error!(%support_ref, code = error.code, detail = %error.message, "import apply job failed");
        } else {
            tracing::warn!(%support_ref, code = error.code, detail = %error.message, "import apply job failed");
        }
        if let Err(stored) = self.save_apply_job(org, &job.failed(&error)).await {
            tracing::warn!(error = %stored.message, "import apply job failure could not be stored");
        }
        error
    }
}
