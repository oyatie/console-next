// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup removal of a department, workplace or legal entity that still has people (owner: in
//! setup, history never blocks a delete, and one dialog asks only what the system cannot decide).
//!
//! - A department's people keep their workplace and lose the department, as an import leaves a
//!   department it could not bind: the unplaced queue lists them under the old name. The
//!   department (and those under it) is then dissolved in an undoable setup batch.
//! - A workplace's people, former people too, either move to another workplace of the same legal
//!   entity the dialog picks (a setup correction of where they work) or have their registrations
//!   cancelled, as a setup delete does one by one. A legal entity's people move to a workplace of
//!   another legal entity, and their open employments go there with them (before go-live that
//!   corrects where they were employed; closed employments keep the removed entity), or are
//!   cancelled. Their departments there go with the place, so the moved people arrive unplaced at
//!   the new workplace.
//!
//! The dialog sends the count it showed; a different count now is refused, nothing written.
//! Nothing runs after go-live, while an import is applying, or while a transfer is scheduled
//! into a department the removal ends.

pub(crate) mod people;
mod types;

pub use types::{SetupRemovalPeople, SetupRemovalPlace, SetupRemovalReceipt, SetupRemovalRequest};

use console_entity_adapter_postgres::setup_removal::{
    RemovedPlace, removal_units_in_tx, repoint_placements_in_tx, retire_voided_placements_in_tx,
};
use console_entity_adapter_postgres::{org_setup_batch_in_tx, void_drafts_in_tx};
use console_entity_application::{Actor, EntityScope, OrgSetupOp};
use console_hr_domain::registration_void::check_setup_delete;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_ontology_canonical_adapter_postgres::employment::unplace_from_units_in_tx;
use console_platform_authz::{Feature, Principal};
use console_platform_db::{with_audits, with_org_conn};
use http::StatusCode;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::authz::authorize_hr_org_wide;
use crate::lifecycle::close_plan::types::entity_error;
use crate::own_record::own_record_guard_many;
use crate::registration_void::{SETUP_DELETE, setup_delete_in_tx};
use crate::{HrError, HrService};

fn refused(status: StatusCode, code: &'static str, message: &str) -> HrError {
    HrError {
        errors: None,
        status,
        code,
        message: message.to_owned(),
        refusals: None,
    }
}

fn place(p: SetupRemovalPlace) -> Result<RemovedPlace, HrError> {
    match (p.org_unit_id, p.workplace_id, p.legal_entity_id) {
        (Some(id), None, None) => Ok(RemovedPlace::Unit(id)),
        (None, Some(id), None) => Ok(RemovedPlace::Workplace(id)),
        (None, None, Some(id)) => Ok(RemovedPlace::Entity(id)),
        _ => Err(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "removal_place_invalid",
            "name exactly one of org_unit_id, workplace_id and legal_entity_id",
        )),
    }
}

/// The doors the organisation screens use: org-wide `employee_directory_manage` for the people,
/// `org_unit_manage` for a department, and `legal_entity_manage` tenant-wide for a workplace or
/// legal entity (the HR door is tenant-wide, as the import's setup create asks it).
pub(crate) fn may_remove(principal: &Principal, place: RemovedPlace) -> Result<(), HrError> {
    use console_platform_authz::AuthorizationResource;
    use console_platform_authz::cedar_pbac::actions::{legal_entity_manage, org_unit_manage};
    use console_platform_authz::cedar_pbac::enforce::enforce_action;
    authorize_hr_org_wide(principal, Feature::EmployeeDirectoryManage)?;
    let org = principal.org_id;
    let decided = if matches!(place, RemovedPlace::Unit(_)) {
        let resource = AuthorizationResource::org_wide(org, "org_unit");
        let facts = org_unit_manage::decision_facts(principal);
        enforce_action(principal, Feature::OrgUnitManage, resource, &facts)
    } else {
        let resource = AuthorizationResource::org_wide(org, "legal_entity");
        let facts = legal_entity_manage::decision_facts(principal, None, &[]);
        enforce_action(principal, Feature::LegalEntityManage, resource, &facts)
    };
    decided.map_err(HrError::from_kernel)
}

pub(crate) fn actor(principal: &Principal) -> Actor {
    Actor {
        org: principal.org_id,
        user: principal.user_id,
        trace: TraceContext::generate(),
        command_id: Some(Uuid::new_v4()),
        scope: EntityScope::Tenant,
    }
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The facts both the read and the write stand on, in the caller's transaction.
async fn admitted(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
) -> Result<(), HrError> {
    if !crate::corrections::in_setup(tx, org).await? {
        return Err(refused(
            StatusCode::CONFLICT,
            "phase_not_setup",
            "people go with a place only while the tenant sets up",
        ));
    }
    if let Some(code) = people::busy(tx, org).await? {
        return Err(refused(
            StatusCode::CONFLICT,
            code,
            "an import is applying or rolling back; remove the place once it has finished",
        ));
    }
    Ok(())
}

impl HrService {
    /// How many people removing the place touches, and what cancelling them would ask.
    ///
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409 `phase_not_setup`,
    /// `import_applying`; 422 `removal_place_invalid`; the org tree's 404.
    pub async fn setup_removal_people(
        &self,
        principal: &Principal,
        at: SetupRemovalPlace,
    ) -> Result<SetupRemovalPeople, HrError> {
        let place = place(at)?;
        may_remove(principal, place)?;
        let org = *principal.org_id.as_uuid();
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                admitted(tx, org).await?;
                let units = removal_units_in_tx(tx, place).await.map_err(entity_error)?;
                let ids: Vec<Uuid> = units.iter().map(|(id, _)| *id).collect();
                let touched = people::touched(tx, org, place, &ids, false).await?;
                Ok(SetupRemovalPeople {
                    people: count(touched.len()),
                    former_in_register: inside_register(tx, org, &touched).await?,
                    scheduled_in: people::scheduled_in(tx, org, &ids).await?,
                })
            })
        })
        .await
    }

    /// Removes the place with its people, as [`SetupRemovalRequest`] says, in one transaction.
    ///
    /// # Errors
    /// As [`Self::setup_removal_people`]; 409 `removal_people_changed`,
    /// `org_unit_scheduled_moves`; 422 `removal_choice_required`; a setup delete's refusals for
    /// a cancelled registration; the org tree's refusals (`stale_revision`, `record_in_use`,
    /// `move_target_invalid`).
    pub async fn setup_remove_place(
        &self,
        principal: Principal,
        body: SetupRemovalRequest,
    ) -> Result<SetupRemovalReceipt, HrError> {
        let at = SetupRemovalPlace {
            org_unit_id: body.org_unit_id,
            workplace_id: body.workplace_id,
            legal_entity_id: body.legal_entity_id,
        };
        let place = place(at)?;
        may_remove(&principal, place)?;
        if matches!(place, RemovedPlace::Unit(_)) && body.expected_version.is_none() {
            let missing = console_entity_domain::Refusal::field("expected_version", "required");
            return Err(entity_error(missing.into()));
        }
        let port = (self.org_units.clone())
            .ok_or_else(|| HrError::internal("the setup removal has no org-tree writer"))?;
        let org = *principal.org_id.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                // The tenant's recording lock before any unit or person, as an apply (its start, its
                // driver and its settle chunks) and both rollbacks take it, so none interleave.
                // Waited for two seconds at most: an apply holds it longer than a request may wait.
                if !crate::import::identities::lock_recording_within(tx, org, "2s").await? {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        "import_applying",
                        "an import is applying or rolling back; remove the place once it has finished",
                    ));
                }
                admitted(tx, org).await?;
                let units = removal_units_in_tx(tx, place).await.map_err(entity_error)?;
                let (ids, names): (Vec<Uuid>, Vec<String>) = units.into_iter().unzip();
                let touched = people::touched(tx, org, place, &ids, true).await?;
                if count(touched.len()) != body.people {
                    return Err(changed());
                }
                if people::scheduled_in(tx, org, &ids).await? > 0 {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        "org_unit_scheduled_moves",
                        "a transfer is scheduled into a department this removes; cancel it first",
                    ));
                }
                let who = actor(&principal);
                retire_voided_placements_in_tx(tx, org, place)
                    .await
                    .map_err(entity_error)?;
                let mut done = SetupRemovalReceipt::default();
                let mut done_inside = 0;
                let mut events = Vec::new();
                let unit = matches!(place, RemovedPlace::Unit(_));
                // Moving or cancelling a registration is a change to that person's record.
                let there = touched.iter().filter(|p| p.placed || p.earlier);
                let subjects: Vec<Uuid> = there.map(|p| p.id).collect();
                let (tenant, me) = (principal.org_id, principal.user_id);
                let feature = Feature::EmployeeDirectoryManage;
                own_record_guard_many(tx, tenant, me, &subjects, feature).await?;
                match (body.move_to_workplace_id, body.cancel_registrations) {
                    _ if unit || touched.is_empty() => {}
                    (Some(to), false) => {
                        let locked: Vec<Uuid> = touched.iter().map(|p| p.id).collect();
                        let (moved, entity) =
                            repoint_placements_in_tx(tx, &who, place, to, &locked)
                                .await
                                .map_err(entity_error)?;
                        if let RemovedPlace::Entity(from) = place {
                            let placed: Vec<Uuid> =
                                touched.iter().filter(|p| p.placed).map(|p| p.id).collect();
                            repoint_employments(tx, org, (from, entity), &placed).await?;
                        }
                        done.moved = count(moved.len());
                    }
                    (None, true) => {
                        if touched.iter().any(|p| p.earlier) {
                            // Cancelling would void someone who works elsewhere now; moving the
                            // people takes their history here with them instead.
                            return Err(if matches!(place, RemovedPlace::Entity(_)) {
                                refused(
                                    StatusCode::CONFLICT,
                                    "entity_removal_person_transferred",
                                    "someone here was group-transferred out since; move the people to another legal entity instead",
                                )
                            } else {
                                refused(
                                    StatusCode::CONFLICT,
                                    "removal_person_placed_elsewhere",
                                    "someone placed here earlier works elsewhere now; move the people instead",
                                )
                            });
                        }
                        done_inside = inside_register(tx, org, &touched).await?;
                        for person in touched.iter().filter(|p| p.placed) {
                            let (_, event) =
                                setup_delete_in_tx(tx, &principal, person.id, SETUP_DELETE, None)
                                    .await?;
                            events.push(event);
                            done.cancelled += 1;
                        }
                    }
                    _ => {
                        return Err(refused(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "removal_choice_required",
                            "say whether the people move to another workplace or their registrations are cancelled",
                        ));
                    }
                }
                let unplaced = unplace_from_units_in_tx(tx, org, &ids, &names).await?;
                done.unplaced = count(unplaced.len());
                events.extend(end_place(tx, &who, place, body.expected_version, port.as_ref()).await?);
                events.push(event(&principal, place, &body, &done, done_inside)?);
                Ok((done, events))
            })
        })
        .await
    }
}

/// A legal entity's people moved to `to`: their open employments go there too, and the receiving
/// entity's name becomes the company of those and of the people placed there until now.
async fn repoint_employments(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    (from, to): (Uuid, Uuid),
    placed: &[Uuid],
) -> Result<(), HrError> {
    let today = crate::registration_void::today_kst_in(tx).await?;
    let label = console_entity_adapter_postgres::employment_moves::entity_label(
        tx.as_mut(),
        org,
        to,
        today,
    )
    .await
    .map_err(HrError::from_kernel)?
    .ok_or_else(|| HrError::internal("the receiving legal entity has no name on today's date"))?;
    console_ontology_canonical_adapter_postgres::employment::repoint_open_employments_in_tx(
        tx,
        org,
        (from, to),
        &label,
        placed,
    )
    .await?;
    Ok(())
}

/// Former people placed there still inside the worker register period. Before go-live the
/// company's own register is the register of record, so they go without a question; the count
/// is shown and audited.
async fn inside_register(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    touched: &[people::Touched],
) -> Result<i64, HrError> {
    let today = crate::registration_void::today_kst_in(tx).await?;
    let years = crate::registration_void::register_years(tx, org).await?;
    let inside = touched
        .iter()
        .filter(|p| p.placed && check_setup_delete(p.exit_on, today, years, false).is_err());
    Ok(count(inside.count()))
}

/// The people there changed since the dialog read them.
fn changed() -> HrError {
    refused(
        StatusCode::CONFLICT,
        "removal_people_changed",
        "the people there changed since the dialog read them; read again",
    )
}

/// Ends the emptied place: the department's undoable setup batch, or the workplace's or legal
/// entity's setup void.
async fn end_place(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    who: &Actor,
    place: RemovedPlace,
    expected_version: Option<i32>,
    port: &dyn console_entity_adapter_postgres::OrgUnitSetupWritePort,
) -> Result<Vec<AuditEvent>, HrError> {
    let ended = match place {
        RemovedPlace::Unit(id) => {
            let op = OrgSetupOp::Dissolve {
                org_unit_id: Some(id),
                expected_version,
            };
            org_setup_batch_in_tx(tx, who, &[op], port)
                .await
                .map(|(_, events)| events)
        }
        RemovedPlace::Workplace(id) => {
            void_drafts_in_tx(tx, who, (&[], &[id]), SETUP_DELETE, port).await
        }
        RemovedPlace::Entity(id) => {
            void_drafts_in_tx(tx, who, (&[id], &[]), SETUP_DELETE, port).await
        }
    };
    ended.map_err(entity_error)
}

fn event(
    principal: &Principal,
    place: RemovedPlace,
    body: &SetupRemovalRequest,
    done: &SetupRemovalReceipt,
    inside_register_period: i64,
) -> Result<AuditEvent, HrError> {
    let (kind, id) = match place {
        RemovedPlace::Unit(id) => ("org_unit", id),
        RemovedPlace::Workplace(id) => ("workplace", id),
        RemovedPlace::Entity(id) => ("legal_entity", id),
    };
    Ok(AuditEvent::new(
        Some(principal.user_id),
        AuditAction::new("org.setup_removal").map_err(HrError::from_kernel)?,
        kind,
        id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(principal.org_id)
    .with_snapshots(
        None,
        Some(json!({
            "people": body.people, "unplaced": done.unplaced, "moved": done.moved,
            "cancelled": done.cancelled, "move_to_workplace_id": body.move_to_workplace_id,
            "register_kept": done.cancelled > 0, "register_kept_basis": "setup_phase",
            "inside_register_period": inside_register_period,
        })),
    ))
}
