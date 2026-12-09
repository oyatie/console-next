// SPDX-License-Identifier: LicenseRef-Proprietary
//! Attendance read set, filter and count decisions use one Cedar snapshot.
use console_attendance_adapter_postgres::{BoardReadAccess, BoardReadTarget, ScheduleStoreError};
use console_attendance_domain::schedule::Level;
use console_kernel_core::OrgId;
use console_platform_authz::Feature;
use console_platform_authz::access::{NodeKind, NodeRef};
use console_platform_authz::cedar_pbac::visible::DecisionFacts;

pub(crate) fn unavailable(_: impl std::fmt::Display) -> ScheduleStoreError {
    ScheduleStoreError::Corrupt("attendance read access")
}

pub(crate) fn access_for(
    facts: DecisionFacts,
    org: OrgId,
    feature: Feature,
) -> Result<BoardReadAccess, ScheduleStoreError> {
    let action = feature.as_str();
    let mut admitted = false;
    for kind in [NodeKind::Tenant, NodeKind::LegalEntity, NodeKind::Workplace] {
        admitted |= !facts
            .visible(action, kind, "id", 1)
            .map_err(unavailable)?
            .is_deny_all();
    }
    if !admitted {
        return Err(ScheduleStoreError::Forbidden);
    }
    Ok(Box::new(move |target| {
        let node = match target {
            BoardReadTarget::Scope(level, id) => NodeRef {
                kind: match level {
                    Level::LegalEntity => NodeKind::LegalEntity,
                    Level::Workplace => NodeKind::Workplace,
                    Level::Department => NodeKind::Department,
                    _ => return Err(ScheduleStoreError::Forbidden),
                },
                id,
            },
            BoardReadTarget::Person { workplace } => NodeRef {
                // Keep the board's workplace boundary until all attendance surfaces move together.
                kind: if workplace.is_some() {
                    NodeKind::Workplace
                } else {
                    NodeKind::Tenant
                },
                id: workplace.unwrap_or(*org.as_uuid()),
            },
        };
        facts.authorize(action, node).map_err(unavailable)
    }))
}

macro_rules! load {
    ($org:expr, $actor:expr) => {
        $crate::records::access::load!(
            $org,
            $actor,
            console_platform_authz::Feature::EmployeeDirectoryRead
        )
    };
    ($org:expr, $actor:expr, $feature:expr) => {{
        let (org, actor) = ($org, $actor);
        move |tx| {
            Box::pin(async move {
                let facts = console_platform_authz::cedar_pbac::visible::load_facts(tx, org, actor)
                    .await
                    .map_err($crate::records::access::unavailable)?;
                $crate::records::access::access_for(facts, org, $feature)
            })
        }
    }};
}
pub(crate) use load;
