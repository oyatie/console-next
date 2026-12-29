// SPDX-License-Identifier: LicenseRef-Proprietary
//! Birth dates for people who came in with a registration number and without a birth date. The number stays sealed: its
//! mask keeps the first seven digits, which say the date.
use console_hr_domain::import::rrn_value::birth_date_of;
use console_kernel_core::{AuditAction, AuditEvent, AuditSource, OrgId, TraceContext};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{HrError, HrService};

/// Few at once: a colleague who saves one of these people waits for the whole batch.
const BATCH: i64 = 100;
/// The rest of a large company comes with the next minute.
const BATCHES: usize = 10;

impl HrService {
    /// Fills the empty birth dates of every tenant that a number on file says. A tenant that fails is logged and left
    /// for the next pass. Returns how many it filled.
    pub async fn fill_birth_dates_from_numbers(&self) -> Result<usize, HrError> {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; each batch below runs under with_audits
            .fetch_all(&self.pool)
            .await?;
        let mut filled = 0;
        for org in orgs.into_iter().map(OrgId::from_uuid) {
            let mut after = Uuid::nil();
            for _ in 0..BATCHES {
                match fill_batch(&self.pool, org, after).await {
                    Ok((count, last)) => {
                        filled += count;
                        let Some(last) = last else { break };
                        after = last;
                    }
                    Err(error) => {
                        tracing::warn!(org = %org, error = %error.message, "birth dates not filled from the numbers on file; the next pass tries again");
                        break;
                    }
                }
            }
        }
        Ok(filled)
    }
}

/// How many of the next [`BATCH`] people got their date, and the last of them unless none is left.
async fn fill_batch(
    pool: &PgPool,
    org: OrgId,
    after: Uuid,
) -> Result<(usize, Option<Uuid>), HrError> {
    let org_id = *org.as_uuid();
    with_audits::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move {
            // Somebody saving one of them goes first: given up long before the database would break a tie between the two.
            sqlx::query("SET LOCAL lock_timeout = '500ms'")
                .execute(tx.as_mut())
                .await?;
            let people: Vec<(Uuid, String, Date)> = sqlx::query_as(
                "SELECT e.id, r.masked, (now() AT TIME ZONE 'Asia/Seoul')::date FROM employees e \
                 JOIN employee_rrn r ON r.org_id = e.org_id AND r.employee_id = e.id \
                 WHERE e.org_id = $1 AND e.id > $2 AND e.birth_date IS NULL AND e.pii_destroyed_at IS NULL \
                 ORDER BY e.id LIMIT $3 FOR NO KEY UPDATE OF e SKIP LOCKED",
            )
            .bind(org_id)
            .bind(after)
            .bind(BATCH)
            .fetch_all(tx.as_mut())
            .await?;
            let last = (people.len() as i64 == BATCH)
                .then(|| people.last().map(|(id, ..)| *id))
                .flatten();
            let (ids, dates): (Vec<Uuid>, Vec<Date>) = people
                .into_iter()
                .filter_map(|(id, masked, today)| {
                    let born = birth_date_of(&masked).filter(|born| *born <= today)?;
                    Some((id, born))
                })
                .unzip();
            if ids.is_empty() {
                return Ok(((0, last), Vec::new()));
            }
            // The person's facts and their other records follow by the triggers that follow a correction.
            sqlx::query(
                "UPDATE employees e SET birth_date = born.on_day, updated_at = now() \
                 FROM unnest($2::uuid[], $3::date[]) AS born(id, on_day) \
                 WHERE e.org_id = $1 AND e.id = born.id",
            )
            .bind(org_id)
            .bind(&ids)
            .bind(&dates)
            .execute(tx.as_mut())
            .await?;
            let events = ids
                .iter()
                .map(|id| {
                    Ok(AuditEvent::new(
                        None,
                        AuditAction::new("employee.correct").map_err(HrError::from_kernel)?,
                        "employee",
                        id.to_string(),
                        TraceContext::generate(),
                        OffsetDateTime::now_utc(),
                    )
                    .with_source(AuditSource::Scheduler)
                    .with_org(org)
                    .with_snapshots(
                        None,
                        Some(json!({ "applied": ["birth_date"], "source": "registration_number" })),
                    ))
                })
                .collect::<Result<Vec<_>, HrError>>()?;
            Ok(((ids.len(), last), events))
        })
    })
    .await
}
