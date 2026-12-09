// SPDX-License-Identifier: LicenseRef-Proprietary
//! Post-go-live reactivate / undo-dissolve for a dissolved department.
//!
//! Restores a dissolved department by appending a new active revision through
//! the canonical `OrgUnitSetupWritePort` in either tenant phase (`SETUP` or
//! `GOVERNED` post-go-live), verifying optimistic revision lock, active parent
//! & open workplace, and sibling name / active code uniqueness.

use std::collections::HashMap;
use std::sync::Arc;

use console_entity_application::{Actor, OrgSetupReceipt};
use console_entity_domain::Refusal;
use console_kernel_core::{ChangeMode, TenantPhase};
use console_platform_db::with_audits;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::command::claim;
use crate::org_batch::Run;
use crate::org_batch_undo::replay;
use crate::org_details;
use crate::org_tree::{self, Head};
use crate::org_units::OrgUnitSetupWritePort;
use crate::org_usage;
use crate::{Admitted, PgEntityError, PgEntityStore, read_phase, today_kst};

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReactivateFacts {
    pub(crate) open_change: bool,
    pub(crate) parent_active: bool,
    pub(crate) workplace_open: bool,
    pub(crate) name_taken: bool,
    pub(crate) code_taken: bool,
}

pub(crate) fn validate_reactivate(
    head: &Head,
    expected_version: i32,
    facts: ReactivateFacts,
) -> Result<Value, PgEntityError> {
    if head.kind() == "site" {
        return Err(
            Refusal::conflict("site_is_a_workplace", "reactivate the workplace instead")
                .with_remedy("reopen_workplace")
                .into(),
        );
    }
    if head.active() {
        return Err(Refusal::conflict(
            "org_unit_not_dissolved",
            "org unit is already active and cannot be reactivated",
        )
        .into());
    }
    let current = i32::try_from(head.version).unwrap_or(i32::MAX);
    if current != expected_version {
        return Err(Refusal::stale_revision(expected_version, current).into());
    }
    if facts.open_change {
        return Err(org_usage::refuse("org_unit_change_open"));
    }
    if !facts.parent_active {
        return Err(Refusal::conflict(
            "parent_not_active",
            "parent org unit must be active before reactivating this unit",
        )
        .with_remedy("reactivate_parent_first")
        .into());
    }
    if !facts.workplace_open {
        return Err(
            Refusal::conflict("workplace_closed", "the workplace for this unit is closed").into(),
        );
    }
    if facts.name_taken {
        return Err(Refusal::conflict(
            "name_taken",
            "an active sibling department already uses this name",
        )
        .into());
    }
    if facts.code_taken {
        return Err(
            Refusal::conflict("code_taken", "an active org unit already uses this code").into(),
        );
    }
    let mut restored = head.attributes.clone();
    restored["status"] = json!("active");
    if let Some(map) = restored.as_object_mut() {
        map.remove("merged_into");
    }
    Ok(restored)
}

impl PgEntityStore {
    /// Restore a dissolved department with a new active revision in either phase.
    ///
    /// # Errors
    /// `org_unit_not_found`, `site_is_a_workplace`, `org_unit_not_dissolved`,
    /// `stale_revision`, `org_unit_change_open`, `parent_not_active`,
    /// `workplace_closed`, `name_taken`, `code_taken`, or database faults.
    pub async fn reactivate_org_unit(
        &self,
        actor: &Actor,
        id: Uuid,
        expected_version: i32,
        port: Arc<dyn OrgUnitSetupWritePort>,
    ) -> Result<OrgSetupReceipt, PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let request = json!({ "id": id, "expected_version": expected_version });
                if let Some(done) = claim(tx, &actor, "org_unit.reactivate", request).await? {
                    return Ok((replay(tx, done).await?, vec![]));
                }
                let phase = read_phase(tx, true).await?;
                let admitted = Admitted {
                    phase,
                    mode: if phase == TenantPhase::Setup {
                        ChangeMode::Setup
                    } else {
                        ChangeMode::Governed
                    },
                };
                org_tree::lock_units(tx, &[id]).await?;
                let head = org_tree::head(tx, id)
                    .await?
                    .ok_or_else(|| Refusal::not_found("org_unit_not_found"))?;
                let parent_id = head.parent();
                if let Some(parent) = parent_id {
                    org_tree::lock_units(tx, &[id, parent]).await?;
                }
                let open_change = phase == TenantPhase::Operating
                    && org_usage::open_change(tx, &[id.to_string()]).await?;
                let parent_head = match parent_id {
                    Some(parent) => org_tree::head(tx, parent).await?,
                    None => None,
                };
                let parent_active = parent_head.as_ref().is_some_and(Head::active);
                let workplace_open = match parent_id {
                    Some(parent) => match org_tree::workplace_of(tx, parent).await? {
                        Some(wp) => org_tree::workplace_open(tx, wp).await?,
                        None => true,
                    },
                    None => false,
                };
                let name_taken = match parent_id {
                    Some(parent) if parent_active => {
                        org_tree::sibling_taken(tx, parent, head.name(), Some(id)).await?
                    }
                    _ => false,
                };
                let code = head.attributes["code"]
                    .as_str()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let code_taken = match code {
                    Some(value) => org_details::code_taken(tx, value, Some(id)).await?,
                    None => false,
                };
                let restored = validate_reactivate(
                    &head,
                    expected_version,
                    ReactivateFacts {
                        open_change,
                        parent_active,
                        workplace_open,
                        name_taken,
                        code_taken,
                    },
                )?;
                let mut run = Run {
                    actor: &actor,
                    port: port.as_ref(),
                    admitted,
                    today: today_kst(tx).await?,
                    batch: Uuid::new_v4(),
                    legacy: true,
                    refs: HashMap::new(),
                    steps: Vec::new(),
                    events: Vec::new(),
                };
                run.write(
                    tx,
                    0,
                    None,
                    Some((id, head)),
                    restored,
                    "org_unit.reactivate",
                )
                .await?;
                run.record(tx, "APPLY", None).await
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dissolved_head(version: i64) -> Head {
        Head {
            version,
            attributes: json!({
                "name": "Engineering",
                "kind": "department",
                "status": "dissolved",
                "parent_id": Uuid::new_v4().to_string(),
                "code": "ENG-01",
                "merged_into": Uuid::new_v4().to_string(),
            }),
        }
    }

    fn clean_facts() -> ReactivateFacts {
        ReactivateFacts {
            open_change: false,
            parent_active: true,
            workplace_open: true,
            name_taken: false,
            code_taken: false,
        }
    }

    #[test]
    fn reactivate_restores_active_status_and_clears_merged_into() {
        let head = dissolved_head(3);
        let restored = validate_reactivate(&head, 3, clean_facts()).expect("should reactivate");
        assert_eq!(restored["status"], "active");
        assert_eq!(restored["name"], "Engineering");
        assert_eq!(restored["code"], "ENG-01");
        assert!(restored.get("merged_into").is_none());
    }

    fn refusal_code(err: PgEntityError) -> &'static str {
        match err {
            PgEntityError::Refused(refusal) => refusal.code,
            other => panic!("expected Refusal, got {other:?}"),
        }
    }

    #[test]
    fn reactivate_refuses_active_unit_stale_revision_and_collisions() {
        let mut active = dissolved_head(2);
        active.attributes["status"] = json!("active");
        assert_eq!(
            refusal_code(validate_reactivate(&active, 2, clean_facts()).unwrap_err()),
            "org_unit_not_dissolved"
        );

        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(4), 3, clean_facts()).unwrap_err()),
            "stale_revision"
        );

        let mut no_parent = clean_facts();
        no_parent.parent_active = false;
        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(3), 3, no_parent).unwrap_err()),
            "parent_not_active"
        );

        let mut closed_wp = clean_facts();
        closed_wp.workplace_open = false;
        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(3), 3, closed_wp).unwrap_err()),
            "workplace_closed"
        );

        let mut dup_name = clean_facts();
        dup_name.name_taken = true;
        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(3), 3, dup_name).unwrap_err()),
            "name_taken"
        );

        let mut dup_code = clean_facts();
        dup_code.code_taken = true;
        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(3), 3, dup_code).unwrap_err()),
            "code_taken"
        );

        let mut open = clean_facts();
        open.open_change = true;
        assert_eq!(
            refusal_code(validate_reactivate(&dissolved_head(3), 3, open).unwrap_err()),
            "org_unit_change_open"
        );

        let mut site = dissolved_head(2);
        site.attributes["kind"] = json!("site");
        assert_eq!(
            refusal_code(validate_reactivate(&site, 2, clean_facts()).unwrap_err()),
            "site_is_a_workplace"
        );
    }
}
