//! Attendance record persistence (ATT S2): the day board, the month grid, one
//! person's month, and the batch writes (save, correction, record void, batch undo).
//! Errors share `ScheduleStoreError` and its codes.

mod board;
mod board_issues;
mod board_page;
mod cells;
pub(crate) mod day;
pub(crate) mod decisions;
mod edits;
pub(crate) mod entries;
mod grid;
mod grid_summary;
pub(crate) mod overtime;
mod overtime_holds;
mod overtime_register;
pub use overtime_holds::{payroll_overtime_holds, payroll_overtime_holds_for_employees};
mod overtime_source;
pub use overtime_source::{verify_overtime_component, verify_overtime_source};
mod punch_import;
pub(crate) mod roster;
mod save;
pub(crate) mod thresholds;
pub(crate) mod unified;

pub use board::{BoardAccessFuture, BoardQuery, BoardReadAccess, BoardReadTarget};
pub use grid::GridQuery;

pub const RECORDS_PAGE_LIMIT: usize = 200;

/// Explicit filters are resources and resolve to the board's workplace boundary.
pub(crate) fn authorize_filters(
    universe: &crate::schedule::universe::Universe,
    legal_entity: Option<uuid::Uuid>,
    workplace: Option<uuid::Uuid>,
    unit: Option<uuid::Uuid>,
    access: &BoardReadAccess,
) -> Result<(), crate::schedule::ScheduleStoreError> {
    use console_attendance_domain::schedule::Level;
    if let Some(id) = legal_entity {
        if !universe.org.entities.contains_key(&id) {
            return Err(crate::schedule::ScheduleStoreError::NotFound(
                crate::schedule::codes::SCOPE_NOT_FOUND,
            ));
        }
        let mut allowed = access(BoardReadTarget::Scope(Level::LegalEntity, id))?;
        if !allowed {
            for (wp_id, wp) in &universe.org.workplaces {
                if wp.legal_entity_id == id
                    && access(BoardReadTarget::Scope(Level::Workplace, *wp_id))?
                {
                    allowed = true;
                    break;
                }
            }
        }
        if !allowed {
            return Err(crate::schedule::ScheduleStoreError::Forbidden);
        }
    }
    for (kind, id) in [(Level::Workplace, workplace), (Level::Department, unit)] {
        if let Some(id) = id {
            let workplace = match kind {
                Level::Workplace => universe.org.workplaces.contains_key(&id).then_some(id),
                Level::Department => universe.org.workplace_of_unit(id),
                _ => None,
            }
            .ok_or(crate::schedule::ScheduleStoreError::NotFound(
                crate::schedule::codes::SCOPE_NOT_FOUND,
            ))?;
            if !access(BoardReadTarget::Scope(Level::Workplace, workplace))? {
                return Err(crate::schedule::ScheduleStoreError::Forbidden);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use console_attendance_domain::schedule::Level;
    use uuid::Uuid;

    use super::*;
    use crate::schedule::ScheduleStoreError;
    use crate::schedule::org::{OrgModel, Workplace};
    use crate::schedule::universe::Universe;

    fn sample_universe(entity_a: Uuid, entity_b: Uuid, wp_a: Uuid, wp_b: Uuid) -> Universe {
        let mut org = OrgModel::default();
        org.entities.insert(entity_a, "Entity A".into());
        org.entities.insert(entity_b, "Entity B".into());
        org.workplaces.insert(
            wp_a,
            Workplace {
                legal_entity_id: entity_a,
                branch_id: None,
                name: "Site A".into(),
            },
        );
        org.workplaces.insert(
            wp_b,
            Workplace {
                legal_entity_id: entity_b,
                branch_id: None,
                name: "Site B".into(),
            },
        );
        Universe {
            org,
            layers: Vec::new(),
            patterns: HashMap::new(),
            public: HashMap::new(),
            contractual: Vec::new(),
            loaded_years: Vec::new(),
            floors: Vec::new(),
        }
    }

    #[test]
    fn authorize_filters_validates_legal_entity_within_caller_scope() {
        let (entity_a, entity_b) = (Uuid::new_v4(), Uuid::new_v4());
        let (wp_a, wp_b) = (Uuid::new_v4(), Uuid::new_v4());
        let u = sample_universe(entity_a, entity_b, wp_a, wp_b);

        let entity_grant: BoardReadAccess = Box::new(move |target| match target {
            BoardReadTarget::Scope(Level::LegalEntity, id) => Ok(id == entity_a),
            _ => Ok(false),
        });
        assert!(authorize_filters(&u, Some(entity_a), None, None, &entity_grant).is_ok());
        assert!(matches!(
            authorize_filters(&u, Some(entity_b), None, None, &entity_grant),
            Err(ScheduleStoreError::Forbidden)
        ));
        assert!(matches!(
            authorize_filters(&u, Some(Uuid::new_v4()), None, None, &entity_grant),
            Err(ScheduleStoreError::NotFound(_))
        ));

        let workplace_grant: BoardReadAccess = Box::new(move |target| match target {
            BoardReadTarget::Scope(Level::Workplace, id) => Ok(id == wp_a),
            _ => Ok(false),
        });
        assert!(authorize_filters(&u, Some(entity_a), None, None, &workplace_grant).is_ok());
        assert!(matches!(
            authorize_filters(&u, Some(entity_b), None, None, &workplace_grant),
            Err(ScheduleStoreError::Forbidden)
        ));
    }
}
