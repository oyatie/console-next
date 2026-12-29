// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::lifecycle::LifecycleError;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

#[must_use]
pub fn payroll_decision_version(
    updated_at: OffsetDateTime,
    submitted_at: Option<OffsetDateTime>,
    latest_step_decided_at: Option<OffsetDateTime>,
    latest_calc_version: Option<i32>,
) -> String {
    let stamp = updated_at
        .max(submitted_at.unwrap_or(updated_at))
        .max(latest_step_decided_at.unwrap_or(updated_at))
        .unix_timestamp_nanos();
    format!("{stamp}:{}", latest_calc_version.unwrap_or(0))
}

pub async fn load_payroll_decision_version_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
) -> Result<Option<String>, LifecycleError> {
    let row = sqlx::query(concat!(
        "SELECT r.updated_at, r.submitted_at, \
                (SELECT MAX(s.decided_at) FROM payroll_run_approval_steps s \
                 WHERE s.org_id = r.org_id AND s.run_id = r.id) AS latest_step_decided_at, \
                (SELECT MAX(c.version) FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$2"),
        " WHERE l.run_id = $2) AS latest_calc_version \
         FROM payroll_draft_runs r WHERE r.org_id = $1 AND r.id = $2",
    ))
    .bind(org_id)
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(|r| {
        Ok(payroll_decision_version(
            r.try_get("updated_at")?,
            r.try_get("submitted_at")?,
            r.try_get("latest_step_decided_at")?,
            r.try_get("latest_calc_version")?,
        ))
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::payroll_decision_version;
    use time::{Duration, OffsetDateTime};

    #[test]
    fn decision_version_changes_on_step_submit_and_calc_updates() {
        let t0 = OffsetDateTime::UNIX_EPOCH;
        let t1 = t0 + Duration::seconds(5);
        let t2 = t1 + Duration::seconds(5);
        let v0 = payroll_decision_version(t0, Some(t0), None, Some(1));
        assert_ne!(
            v0,
            payroll_decision_version(t0, Some(t0), Some(t1), Some(1))
        );
        assert_ne!(v0, payroll_decision_version(t0, Some(t0), None, Some(2)));
        assert_ne!(
            payroll_decision_version(t0, Some(t1), None, Some(1)),
            payroll_decision_version(t2, Some(t1), None, Some(1))
        );
    }
}
