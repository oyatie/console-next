// SPDX-License-Identifier: LicenseRef-Proprietary
//! The tenant the planner tests plan against.

use std::collections::BTreeMap;

use time::macros::date;
use uuid::Uuid;

use super::super::plan_rows;
use crate::import::plan::{Decisions, ImportRow, OnFile, PlanFacts};

pub(in super::super) struct World {
    pub company_workplaces: BTreeMap<String, Vec<Uuid>>,
    pub people: Vec<OnFile>,
    pub units: BTreeMap<String, Vec<Uuid>>,
    pub unit_paths: BTreeMap<String, Vec<Uuid>>,
    pub unit_workplaces: BTreeMap<Uuid, Uuid>,
    pub entity_names: BTreeMap<Uuid, String>,
    pub workplaces: BTreeMap<String, Vec<Uuid>>,
    pub former_load_open: bool,
    pub numbering: crate::import::numbering::Numbering,
    pub setup: bool,
}

impl World {
    pub fn new(people: Vec<OnFile>) -> Self {
        Self {
            company_workplaces: BTreeMap::new(),
            people,
            units: BTreeMap::from([("인사팀".into(), vec![Uuid::new_v4()])]),
            unit_paths: BTreeMap::new(),
            unit_workplaces: BTreeMap::new(),
            entity_names: BTreeMap::new(),
            workplaces: BTreeMap::new(),
            former_load_open: true,
            numbering: crate::import::numbering::Numbering::default(),
            setup: false,
        }
    }

    pub fn plan(
        &self,
        rows: &[ImportRow],
        decisions: &Decisions,
    ) -> Vec<crate::import::plan::PlannedRow> {
        let facts = PlanFacts {
            company_workplaces: &self.company_workplaces,
            people: &self.people,
            units: &self.units,
            unit_paths: &self.unit_paths,
            unit_workplaces: &self.unit_workplaces,
            entity_names: &self.entity_names,
            workplaces: &self.workplaces,
            today: date!(2026 - 10 - 05),
            former_load_open: self.former_load_open,
            numbering: &self.numbering,
            setup: self.setup,
            planned_units: None,
        };
        plan_rows(rows, &facts, decisions)
    }
}
