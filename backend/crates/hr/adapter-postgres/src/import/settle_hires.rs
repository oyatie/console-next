// SPDX-License-Identifier: LicenseRef-Proprietary
//! The hiring event of the people a run inserted, with the tasks and filings it opens, as a
//! registration by hand records them.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::directory::create_onboard::{RegistrationOnboard, record_registration_onboards};

type Hire = (
    Uuid,
    String,
    Option<String>,
    Option<Uuid>,
    Option<String>,
    String,
    bool,
);

/// The starts a run recorded: still to come, and already begun.
#[derive(Default)]
pub(super) struct Hires {
    pub scheduled: usize,
    pub started: usize,
}

/// Records the ONBOARD of the people the run inserted who have a first day and no ONBOARD yet:
/// whoever is still to start, and whoever started on or after the go-live day. Whoever started
/// before it, or comes in during setup, is already employed and opens nothing. Written once, after
/// everybody's place, profile and identity: those decide what is asked for, and opening the cases
/// chunk by chunk would read every case opened before.
pub(super) async fn record_hires(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    run: Uuid,
) -> Result<Hires, HrError> {
    let people: Vec<Hire> = sqlx::query_as(
        "SELECT e.id, e.company, e.org_unit, e.org_unit_id, e.position, e.hire_date, \
                e.employment_status = 'PRE_HIRE' \
         FROM employees e \
         WHERE e.org_id = $1 AND e.id = ANY(ARRAY(SELECT s.employee_id FROM import_run_row_snapshots s \
             WHERE s.org_id = $1 AND s.run_id = $2 AND s.outcome = 'INSERTED')) \
           AND e.hire_on IS NOT NULL \
           AND (e.employment_status = 'PRE_HIRE' OR (e.employment_status <> 'EXITED' \
             AND e.hire_on >= lifecycle_go_live_on(e.org_id, e.id, e.hire_on, NULL) \
             AND NOT EXISTS (SELECT 1 FROM tenant_phase p \
                             WHERE p.org_id = e.org_id AND p.phase = 'SETUP'))) \
           AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events l WHERE l.org_id = e.org_id \
                             AND l.employee_id = e.id AND l.event_type = 'ONBOARD') \
         ORDER BY e.created_at, e.id",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    let onboards: Vec<_> = (people.iter())
        .map(|(id, company, unit, unit_id, position, hire, _)| {
            let onboard = RegistrationOnboard {
                company,
                org_unit: unit.as_deref().unwrap_or_default(),
                org_unit_id: *unit_id,
                position: position.as_deref().unwrap_or_default(),
                hire_date: Some(hire),
            };
            (*id, onboard)
        })
        .collect();
    let events = record_registration_onboards(tx, org, actor, &onboards, today_kst()).await?;
    // One effect names both: an undo takes back whichever state it finds.
    let recorded: Vec<(Uuid, Uuid)> = people.iter().map(|p| p.0).zip(events).collect();
    super::effects::record_all(tx, org, run, "onboard_scheduled", &recorded).await?;
    let scheduled = people.iter().filter(|p| p.6).count();
    Ok(Hires {
        scheduled,
        started: people.len() - scheduled,
    })
}
