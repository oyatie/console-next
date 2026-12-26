// SPDX-License-Identifier: LicenseRef-Proprietary
//! Crews an employee import names: each person joins the crew of that name at
//! the workplace they are placed at today, made there when the workplace has
//! none. Nothing is moved: a person already in that crew is left as is, and
//! one in another crew (today or later) is held for a person to decide, as is
//! everyone at a workplace whose month is closed: a crew brings its schedule
//! along. No schedule or pattern is made, and no membership is ended.

use std::collections::BTreeMap;

use console_attendance_application::CallerScope;
use console_attendance_domain::schedule::month_of;
use console_kernel_core::AuditEvent;
use console_platform_db::lock_close_key;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::org::{load_org, load_roster};
use super::universe::today_kst;
use super::{Closes, ScheduleStoreError, audit, fingerprint};

/// Why a person was not put in their crew.
pub const HELD_OVERLAP: &str = "crew_membership_overlap";
pub const HELD_NAME: &str = "crew_name_invalid";
pub const HELD_CLOSED: &str = "schedule_month_closed";

/// One crew at one workplace and what happens to the people the file puts in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCrew {
    pub workplace_id: Uuid,
    pub workplace_name: String,
    pub name: String,
    /// `None` only in a preview of a crew still to make.
    pub crew_id: Option<Uuid>,
    /// Made by this command (a preview: would be made).
    pub created: bool,
    pub joined: Vec<Uuid>,
    pub unchanged: Vec<Uuid>,
    pub held: Vec<(Uuid, &'static str)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportCrewPlan {
    pub crews: Vec<ImportCrew>,
    /// Not placed at a workplace today (not started yet, or left): no crew to join.
    pub unplaced: Vec<Uuid>,
}

/// `members`: each person and the crew name the file gives them. With `write`
/// false nothing is written (the preview the person confirms). `seed` makes
/// each new crew's idempotency key; one per command. Every crew's workplace
/// must be in the caller's crew scope, else nothing is done (`Forbidden`).
pub async fn join_import_crews(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    seed: &str,
    members: &[(Uuid, String)],
    write: bool,
) -> Result<(ImportCrewPlan, Vec<AuditEvent>), ScheduleStoreError> {
    if write {
        // Whoever closes, locks or plans a month waits here. A clock-in must not: thousands of people take seconds.
        lock_close_key(tx, caller.org_id).await?;
    }
    let today = today_kst();
    let org = load_org(tx).await?;
    let closes = Closes::load(tx).await?;
    let placed: BTreeMap<Uuid, (Uuid, Option<Uuid>)> = load_roster(tx, today, None)
        .await?
        .into_iter()
        .filter_map(|p| Some((p.id, (p.workplace_id?, p.crew))))
        .collect();
    let mut plan = ImportCrewPlan::default();
    // (workplace, name as compared) -> (name as written first, people)
    let mut groups: BTreeMap<(Uuid, String), (String, Vec<Uuid>)> = BTreeMap::new();
    for (employee, text) in members {
        let name = text.trim();
        match placed.get(employee) {
            Some((workplace, _)) if !name.is_empty() => {
                let group = groups
                    .entry((*workplace, name.to_lowercase()))
                    .or_insert_with(|| (name.to_owned(), Vec::new()));
                if !group.1.contains(employee) {
                    group.1.push(*employee);
                }
            }
            Some(_) => {}
            None => plan.unplaced.push(*employee),
        }
    }
    for (workplace, _) in groups.keys() {
        let branch = org.workplaces.get(workplace).and_then(|w| w.branch_id);
        if !caller.permits_branch(branch) {
            return Err(ScheduleStoreError::Forbidden);
        }
    }
    let mut events = Vec::new();
    for ((workplace, compared), (written, people)) in groups {
        // A crew the workplace has keeps its own name; else the file's first spelling names the new one.
        let existing = org
            .crews
            .iter()
            .find(|(_, (w, n))| *w == workplace && n.trim().to_lowercase() == compared);
        let name = existing.map_or(written, |(_, (_, n))| n.clone());
        let mut crew = ImportCrew {
            workplace_id: workplace,
            workplace_name: org
                .workplaces
                .get(&workplace)
                .map(|w| w.name.clone())
                .unwrap_or_default(),
            name: name.clone(),
            crew_id: existing.map(|(id, _)| *id),
            created: false,
            joined: Vec::new(),
            unchanged: Vec::new(),
            held: Vec::new(),
        };
        if name.chars().count() > 40 {
            crew.held = people.into_iter().map(|p| (p, HELD_NAME)).collect();
            plan.crews.push(crew);
            continue;
        }
        if crew.crew_id.is_none() {
            crew.created = true;
            if write {
                let id = Uuid::new_v4();
                let key = format!(
                    "import-crew:{}",
                    fingerprint(&json!([seed, workplace, compared]))
                );
                let made: Option<Uuid> = sqlx::query_scalar("INSERT INTO attendance_crews (id, org_id, workplace_id, name, created_by, idempotency_key, request_fingerprint) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (org_id, workplace_id, lower(btrim(name))) WHERE status = 'ACTIVE' DO NOTHING RETURNING id")
                    .bind(id).bind(caller.org_id).bind(workplace).bind(&name).bind(caller.user_id).bind(&key)
                    .bind(fingerprint(&json!([workplace, name])))
                    .fetch_optional(tx.as_mut()).await?;
                if made.is_some() {
                    events.push(audit(
                        caller,
                        "attendance.crew.create",
                        "attendance_crew",
                        id,
                        json!({"name": name, "source": "employee_import"}),
                    )?);
                    crew.crew_id = Some(id);
                } else {
                    // Another command made this crew since the read above: its people join that one.
                    let (id, made_name): (Uuid, String) = sqlx::query_as("SELECT id, name FROM attendance_crews WHERE org_id = $1 AND workplace_id = $2 AND status = 'ACTIVE' AND lower(btrim(name)) = lower(btrim($3))")
                        .bind(caller.org_id).bind(workplace).bind(&name)
                        .fetch_one(tx.as_mut()).await?;
                    (crew.crew_id, crew.name, crew.created) = (Some(id), made_name, false);
                }
            }
        }
        let branch = org.workplaces.get(&workplace).and_then(|w| w.branch_id);
        let closed = closes
            .closed(&[branch])
            .last()
            .is_some_and(|m| *m >= month_of(today));
        for person in people {
            if write {
                // The lock the one-crew trigger takes: the check below sees every committed membership.
                sqlx::query(
                    "SELECT pg_advisory_xact_lock(hashtextextended($1::text || $2::text, 7319))",
                )
                .bind(caller.org_id)
                .bind(person)
                .execute(tx.as_mut())
                .await?;
            }
            let current: Option<Uuid> = sqlx::query_scalar("SELECT crew_id FROM attendance_crew_members WHERE employee_id = $1 AND valid_from <= $2 AND (valid_to IS NULL OR valid_to > $2)")
                .bind(person).bind(today).fetch_optional(tx.as_mut()).await?;
            if current.is_some() && current == crew.crew_id {
                crew.unchanged.push(person);
                continue;
            }
            let other: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM attendance_crew_members WHERE employee_id = $1 AND (valid_to IS NULL OR valid_to > $2))")
                .bind(person).bind(today).fetch_one(tx.as_mut()).await?;
            if other {
                crew.held.push((person, HELD_OVERLAP));
                continue;
            }
            if closed {
                crew.held.push((person, HELD_CLOSED));
                continue;
            }
            if let (true, Some(id)) = (write, crew.crew_id) {
                sqlx::query("INSERT INTO attendance_crew_members (id, org_id, crew_id, employee_id, valid_from, created_by) VALUES ($1, $2, $3, $4, $5, $6)")
                    .bind(Uuid::new_v4()).bind(caller.org_id).bind(id).bind(person).bind(today).bind(caller.user_id)
                    .execute(tx.as_mut()).await?;
                events.push(audit(caller, "attendance.crew.members", "attendance_crew", id, json!({"employee_id": person, "valid_from": today.to_string(), "source": "employee_import"}))?);
            }
            crew.joined.push(person);
        }
        plan.crews.push(crew);
    }
    Ok((plan, events))
}
