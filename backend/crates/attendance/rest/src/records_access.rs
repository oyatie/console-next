// SPDX-License-Identifier: LicenseRef-Proprietary
//! Attendance read set, filter and count decisions use one Cedar snapshot.
use console_attendance_adapter_postgres::{BoardReadAccess, BoardReadTarget, ScheduleStoreError};
use console_attendance_application::CallerScope;
use console_attendance_domain::schedule::Level;
use console_kernel_core::OrgId;
use console_platform_authz::access::{NodeKind, NodeRef};
use console_platform_authz::cedar_pbac::visible::DecisionFacts;
use console_platform_authz::{Feature, Principal};

use crate::schedule::{WRITE, caller};

/// Who writes hours. A holder of departments alone has no branch: the store checks each day.
pub(super) fn writer(p: &Principal) -> CallerScope {
    caller(p, WRITE).unwrap_or_else(|_| super::read_scope(p))
}

pub(crate) fn unavailable(_: impl std::fmt::Display) -> ScheduleStoreError {
    ScheduleStoreError::Corrupt("attendance read access")
}

pub(crate) fn target_node(
    org: OrgId,
    target: BoardReadTarget,
) -> Result<NodeRef, ScheduleStoreError> {
    Ok(match target {
        BoardReadTarget::Scope(level, id) => NodeRef {
            kind: match level {
                Level::LegalEntity => NodeKind::LegalEntity,
                Level::Workplace => NodeKind::Workplace,
                Level::Department => NodeKind::Department,
                _ => return Err(ScheduleStoreError::Forbidden),
            },
            id,
        },
        BoardReadTarget::Department { .. }
        | BoardReadTarget::Position(..)
        | BoardReadTarget::PeriodLocks => {
            return Err(ScheduleStoreError::Forbidden);
        }
        BoardReadTarget::Person { workplace } => NodeRef {
            kind: if workplace.is_some() {
                NodeKind::Workplace
            } else {
                NodeKind::Tenant
            },
            id: workplace.unwrap_or(*org.as_uuid()),
        },
    })
}

pub(crate) fn access_for(
    facts: DecisionFacts,
    org: OrgId,
    action: &'static str,
    dated_roster: bool,
) -> Result<BoardReadAccess, ScheduleStoreError> {
    let mut admitted = false;
    for kind in [NodeKind::Tenant, NodeKind::LegalEntity, NodeKind::Workplace] {
        admitted |= !facts
            .visible(action, kind, "id", 1)
            .map_err(unavailable)?
            .is_deny_all();
    }
    let departments: std::collections::HashMap<_, _> = if dated_roster {
        facts
            .permitted_department_placements(action)
            .map_err(unavailable)?
            .into_iter()
            .collect()
    } else {
        Default::default()
    };
    let sites: std::collections::HashSet<_> = departments.values().copied().collect();
    if !admitted && departments.is_empty() {
        return Err(ScheduleStoreError::Forbidden);
    }
    Ok(Box::new(move |target| {
        match target {
            BoardReadTarget::Department { unit, workplace } => {
                return Ok(departments.get(&unit) == Some(&workplace));
            }
            // A site may be selected as a filter without granting its other people.
            BoardReadTarget::Scope(Level::Workplace, id) if sites.contains(&id) => return Ok(true),
            BoardReadTarget::Position(unit, workplace) => {
                let staff = Feature::EmployeeDirectoryRead.as_str();
                let place = target_node(org, BoardReadTarget::Person { workplace })?;
                let kind = NodeKind::Department;
                let unit = unit.map(|id| NodeRef { kind, id });
                for node in unit.into_iter().chain([place]) {
                    if facts.authorize(staff, node).map_err(unavailable)? {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            BoardReadTarget::PeriodLocks => {
                let tenant = target_node(org, BoardReadTarget::Person { workplace: None })?;
                return facts
                    .authorize(crate::CLOSE.as_str(), tenant)
                    .map_err(unavailable);
            }
            _ => {}
        }
        let node = target_node(org, target)?;
        facts.authorize(action, node).map_err(unavailable)
    }))
}

macro_rules! load {
    (roster: $org:expr, $actor:expr) => {
        $crate::records::access::load!(
            $org,
            $actor,
            console_platform_authz::access::cedar::ATTENDANCE_READ,
            true
        )
    };
    ($org:expr, $actor:expr) => {
        $crate::records::access::load!(
            $org,
            $actor,
            console_platform_authz::access::cedar::ATTENDANCE_READ,
            false
        )
    };
    ($org:expr, $actor:expr, $feature:expr) => {
        $crate::records::access::load!($org, $actor, $feature.as_str(), true)
    };
    ($org:expr, $actor:expr, $action:expr, $dated:expr) => {{
        let (org, actor) = ($org, $actor);
        move |tx| {
            Box::pin(async move {
                let facts = console_platform_authz::cedar_pbac::visible::load_facts(tx, org, actor)
                    .await
                    .map_err($crate::records::access::unavailable)?;
                $crate::records::access::access_for(facts, org, $action, $dated)
            })
        }
    }};
}
pub(crate) use load;

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn target_node_maps_entity_scope_and_keeps_person_reads_confined_to_workplace_or_tenant() {
        let org = OrgId::one();
        let entity_id = Uuid::new_v4();
        let wp_id = Uuid::new_v4();
        let dept_id = Uuid::new_v4();

        assert_eq!(
            target_node(org, BoardReadTarget::Scope(Level::LegalEntity, entity_id)).unwrap(),
            NodeRef {
                kind: NodeKind::LegalEntity,
                id: entity_id,
            }
        );
        assert_eq!(
            target_node(org, BoardReadTarget::Scope(Level::Workplace, wp_id)).unwrap(),
            NodeRef {
                kind: NodeKind::Workplace,
                id: wp_id,
            }
        );
        assert_eq!(
            target_node(org, BoardReadTarget::Scope(Level::Department, dept_id)).unwrap(),
            NodeRef {
                kind: NodeKind::Department,
                id: dept_id,
            }
        );
        assert_eq!(
            target_node(
                org,
                BoardReadTarget::Person {
                    workplace: Some(wp_id)
                }
            )
            .unwrap(),
            NodeRef {
                kind: NodeKind::Workplace,
                id: wp_id,
            }
        );
        assert_eq!(
            target_node(org, BoardReadTarget::Person { workplace: None }).unwrap(),
            NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            }
        );
    }
}
