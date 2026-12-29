// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the events of one action ask the database, each question asked once. One event starts with
//! nothing known; an action on many people reads their placements together first.

use std::collections::BTreeMap;

use console_entity_adapter_postgres::employment_hire::{Placed, unit_placement};
use console_entity_adapter_postgres::employment_moves::{
    Placement, open_workplace_entity, placement_on,
};
use console_entity_adapter_postgres::employment_moves_many::placements_on;
use console_kernel_core::ChangeMode;
use sqlx::Postgres;
use time::Date;
use uuid::Uuid;

use super::placement::lifecycle_change_mode;
use super::title_reason::coded;
use crate::HrError;
use crate::directory::create::require_assignable_org_unit;

type Tx<'a, 'b> = &'a mut sqlx::Transaction<'b, Postgres>;

/// The answers so far, of one tenant in one transaction. A refusal is not kept: it is asked again.
#[derive(Default)]
pub(crate) struct Lookups {
    /// The recorded event that a correction takes the place of: it counts no more.
    pub(super) replaced: Option<Uuid>,
    change_modes: BTreeMap<String, Option<ChangeMode>>,
    unit_names: BTreeMap<Uuid, String>,
    unit_places: BTreeMap<Uuid, Option<Placed>>,
    open_workplaces: BTreeMap<(Uuid, Date), Uuid>,
    placements: Option<(Date, BTreeMap<Uuid, Placement>)>,
}

impl Lookups {
    pub(super) fn replacing(event: Uuid) -> Self {
        Self {
            replaced: Some(event),
            ..Self::default()
        }
    }

    /// Knows where each of `employees` works on `on`; the rows are locked.
    pub(crate) async fn of_people(
        tx: Tx<'_, '_>,
        org: Uuid,
        employees: &[Uuid],
        on: Date,
    ) -> Result<Self, HrError> {
        let placed = placements_on(tx.as_mut(), org, employees, on)
            .await
            .map_err(coded)?;
        Ok(Self {
            placements: Some((on, placed)),
            ..Self::default()
        })
    }

    pub(super) async fn change_mode(
        &mut self,
        tx: Tx<'_, '_>,
        org: Uuid,
        event_type: &str,
    ) -> Result<Option<ChangeMode>, HrError> {
        if let Some(known) = self.change_modes.get(event_type) {
            return Ok(*known);
        }
        let mode = lifecycle_change_mode(tx, org, event_type).await?;
        self.change_modes.insert(event_type.to_owned(), mode);
        Ok(mode)
    }

    pub(super) async fn unit_name(
        &mut self,
        tx: Tx<'_, '_>,
        org: Uuid,
        unit: Uuid,
    ) -> Result<String, HrError> {
        if let Some(known) = self.unit_names.get(&unit) {
            return Ok(known.clone());
        }
        let name = require_assignable_org_unit(tx, org, unit).await?;
        self.unit_names.insert(unit, name.clone());
        Ok(name)
    }

    pub(super) async fn unit_place(
        &mut self,
        tx: Tx<'_, '_>,
        org: Uuid,
        unit: Uuid,
    ) -> Result<Option<Placed>, HrError> {
        if let Some(known) = self.unit_places.get(&unit) {
            return Ok(*known);
        }
        let place = unit_placement(tx.as_mut(), org, unit)
            .await
            .map_err(coded)?;
        self.unit_places.insert(unit, place);
        Ok(place)
    }

    /// The legal entity of `workplace`, which admits a placement on `on`.
    pub(super) async fn open_workplace(
        &mut self,
        tx: Tx<'_, '_>,
        org: Uuid,
        workplace: Uuid,
        on: Date,
    ) -> Result<Uuid, HrError> {
        if let Some(known) = self.open_workplaces.get(&(workplace, on)) {
            return Ok(*known);
        }
        let entity = open_workplace_entity(tx.as_mut(), org, workplace, Some(on))
            .await
            .map_err(coded)?;
        self.open_workplaces.insert((workplace, on), entity);
        Ok(entity)
    }

    pub(super) async fn placement(
        &self,
        tx: Tx<'_, '_>,
        org: Uuid,
        employee: Uuid,
        on: Date,
    ) -> Result<Option<Placement>, HrError> {
        match &self.placements {
            Some((day, placed)) if *day == on => Ok(placed.get(&employee).copied()),
            _ => placement_on(tx.as_mut(), org, employee, on)
                .await
                .map_err(coded),
        }
    }
}
