// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant readiness only; destination permissions remain the destination's decision.
use console_kernel_core::TenantPhase;
use serde::Serialize;

use crate::SetupFacts;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Module {
    pub key: &'static str,
    pub ready: bool,
    pub unblock: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct ModulePrerequisites {
    pub has_entity: bool,
    pub has_workplace: bool,
    pub has_employee: bool,
}

impl From<&SetupFacts> for ModulePrerequisites {
    fn from(f: &SetupFacts) -> Self {
        Self {
            has_entity: f.entities > 0,
            has_workplace: f.workplaces > 0,
            has_employee: f.employees > 0,
        }
    }
}

#[must_use]
pub fn readiness(facts: impl Into<ModulePrerequisites>, phase: TenantPhase) -> Vec<Module> {
    let f = facts.into();
    // Schedules sit at a workplace, so attendance waits for the structure it places people in.
    let structure = if !f.has_entity {
        Some("create_legal_entity")
    } else if !f.has_workplace {
        Some("create_workplace")
    } else {
        None
    };
    let operating = if phase != TenantPhase::Operating {
        Some("open_go_live_preview")
    } else if !f.has_employee {
        Some("register_employee")
    } else {
        None
    };
    // Schedules carry no phase rule, so attendance is set up alongside the people it places.
    let attendance = structure.or((!f.has_employee).then_some("register_employee"));
    [
        ("home", None),
        ("org", None),
        ("access", None),
        // People are registered from the start and land unplaced; placement is asked where needed (owner).
        ("people", None),
        ("exits", operating),
        ("attendance", attendance),
        ("statutory", operating),
    ]
    .into_iter()
    .map(|(key, unblock)| Module {
        key,
        ready: unblock.is_none(),
        unblock,
    })
    .collect()
}
