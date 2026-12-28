// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose hours an account may write: the people of its branches, and the people placed that day
//! in a department its grants name.

use std::collections::HashSet;

use console_attendance_application::CallerScope;
use console_kernel_core::OrgId;
use console_platform_authz::Feature;
use console_platform_authz::cedar_pbac::visible::load_facts;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;
use crate::schedule::org::Person;
use crate::schedule::preview::visible;
use crate::schedule::universe::Universe;

pub(crate) struct WriteReach {
    caller: CallerScope,
    /// Each department with the workplace it sits at.
    departments: HashSet<(Uuid, Uuid)>,
}

impl WriteReach {
    /// Refuses a caller whose grants let them write nobody's hours.
    pub async fn load(
        tx: &mut Transaction<'_, Postgres>,
        caller: &CallerScope,
    ) -> Result<Self, ScheduleStoreError> {
        let mut departments = HashSet::new();
        if !caller.org_wide {
            const UNAVAILABLE: ScheduleStoreError =
                ScheduleStoreError::Corrupt("attendance write access");
            let facts = load_facts(tx, OrgId::from_uuid(caller.org_id), caller.user_id)
                .await
                .map_err(|_| UNAVAILABLE)?;
            let write = Feature::AttendanceExceptionManage.as_str();
            let held = facts.permitted_department_placements(write);
            departments.extend(held.map_err(|_| UNAVAILABLE)?);
            if departments.is_empty() && caller.branch_ids.is_empty() {
                return Err(ScheduleStoreError::Forbidden);
            }
        }
        Ok(Self {
            caller: caller.clone(),
            departments,
        })
    }

    /// Whether the range holds a day on which the person was placed nowhere: no department has it.
    pub fn unplaced(&self) -> bool {
        self.caller.org_wide || !self.caller.branch_ids.is_empty()
    }

    /// Whether the person, as placed on the day written, is in the range.
    pub fn covers(&self, u: &Universe, p: &Person) -> bool {
        visible(&self.caller, u, p)
            || p.unit
                .zip(p.workplace_id)
                .is_some_and(|at| self.departments.contains(&at))
    }
}
