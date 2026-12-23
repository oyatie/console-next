// SPDX-License-Identifier: LicenseRef-Proprietary
//! Layers retain actor references for the audit writer. Only tenant-wide
//! readers can see unrelated operators in the returned schedule.
use super::{ScheduleStoreError, Universe, today_kst};
use console_attendance_application::schedule::{LayerRead, layer_state};
use console_attendance_domain::schedule::Level;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

const READ_SQL: &str = "SELECT l.id, l.scope_kind, COALESCE(l.legal_entity_id, l.workplace_id, l.org_unit_id, l.crew_id, l.employee_id) AS scope_id, \
     l.pattern_id, p.name AS pattern_name, l.effective_from, l.effective_to, l.rotation_start, l.start_choice, l.reason, \
     l.evidence_ref, l.version, l.status, l.cancel_reason, l.created_at, COALESCE(cu.display_name, '') AS created_by_name, \
     cu.id AS created_by, xu.id AS cancelled_by, l.cancelled_at, xu.display_name AS cancelled_by_name, e.name AS person_name, \
     (SELECT min(n.effective_from) FROM attendance_schedule_layers n WHERE n.status = 'ACTIVE' AND n.effective_to IS NULL \
        AND n.scope_kind = l.scope_kind AND n.effective_from > l.effective_from \
        AND COALESCE(n.legal_entity_id, n.workplace_id, n.org_unit_id, n.crew_id, n.employee_id) \
          = COALESCE(l.legal_entity_id, l.workplace_id, l.org_unit_id, l.crew_id, l.employee_id)) AS next_from \
     FROM attendance_schedule_layers l JOIN attendance_work_patterns p ON p.id = l.pattern_id AND p.org_id = l.org_id \
     LEFT JOIN person_accounts_current cu ON cu.id = l.created_by AND cu.org_id = l.org_id \
     LEFT JOIN person_accounts_current xu ON xu.id = l.cancelled_by AND xu.org_id = l.org_id \
     LEFT JOIN person_employees_current e ON e.id = l.employee_id AND e.org_id = l.org_id";

pub(crate) fn scope_name(u: &Universe, level: Level, id: Uuid, person: Option<String>) -> String {
    match level {
        Level::LegalEntity => u.org.entities.get(&id).cloned(),
        Level::Workplace => u.org.workplaces.get(&id).map(|w| w.name.clone()),
        Level::Department => u.org.units.get(&id).map(|x| x.name.clone()),
        Level::Crew => u.org.crews.get(&id).map(|(_, n)| n.clone()),
        Level::Person => person,
    }
    .unwrap_or_default()
}

pub(super) async fn reads(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    org_wide: bool,
    filter: &str,
    bind: Uuid,
    text: Option<&str>,
) -> Result<Vec<LayerRead>, ScheduleStoreError> {
    let today = today_kst();
    let sql = format!("{READ_SQL} WHERE {filter} ORDER BY l.effective_from DESC, l.version DESC");
    let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
        .bind(bind)
        .bind(text)
        .fetch_all(tx.as_mut())
        .await?;
    rows.iter()
        .map(|r| {
            let kind: String = r.try_get("scope_kind")?;
            let level = Level::parse(&kind).ok_or(ScheduleStoreError::Corrupt("scope_kind"))?;
            let scope_id: Uuid = r.try_get("scope_id")?;
            let status: String = r.try_get("status")?;
            let from = r.try_get("effective_from")?;
            let to = r.try_get("effective_to")?;
            Ok(LayerRead {
                access_subject_users: [
                    r.try_get::<Option<Uuid>, _>("created_by")?,
                    r.try_get("cancelled_by")?,
                ]
                .into_iter()
                .flatten()
                .collect(),
                id: r.try_get("id")?,
                scope_kind: level,
                scope_id,
                scope_name: scope_name(u, level, scope_id, r.try_get("person_name")?),
                pattern_id: r.try_get("pattern_id")?,
                pattern_name: r.try_get("pattern_name")?,
                effective_from: from,
                effective_to: to,
                rotation_start: r.try_get("rotation_start")?,
                start_choice: r.try_get("start_choice")?,
                reason: r.try_get("reason")?,
                evidence_ref: r.try_get("evidence_ref")?,
                version: r.try_get("version")?,
                state: layer_state(
                    status == "CANCELLED",
                    from,
                    to,
                    r.try_get("next_from")?,
                    today,
                ),
                cancel_reason: r.try_get("cancel_reason")?,
                created_at: r.try_get("created_at")?,
                created_by_name: if org_wide {
                    r.try_get("created_by_name")?
                } else {
                    String::new()
                },
                cancelled_at: r.try_get("cancelled_at")?,
                cancelled_by_name: if org_wide {
                    r.try_get("cancelled_by_name")?
                } else {
                    None
                },
            })
        })
        .collect()
}
