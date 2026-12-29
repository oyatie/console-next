//! Attendance record persistence (ATT S2): the day board, the month grid, one
//! person's month, and the batch writes (save, correction, record void, batch undo).
//! Errors share `ScheduleStoreError` and its codes.

mod board;
mod board_access;
mod board_fold;
mod board_issues;
mod board_ledger;
mod board_page;
mod break_prefill;
mod cells;
mod clocks;
pub(crate) mod close_marks;
pub(crate) mod day;
pub(crate) mod decisions;
mod edits;
pub(crate) mod entries;
mod grid;
mod grid_query;
mod grid_summary;
mod half_leave;
mod judged;
mod late_clocks;
pub use late_clocks::waits_for_hr;
pub(crate) mod next_month;
pub(crate) mod off_work;
pub(crate) mod overtime;
mod overtime_days;
mod overtime_days_rows;
mod overtime_declared;
mod overtime_holds;
mod overtime_minutes;
mod overtime_register;
pub use overtime_holds::{
    PayrollHolds, lock_payroll_months, payroll_holds_for_employees, payroll_overtime_holds,
    payroll_overtime_holds_for_employees,
};
mod overtime_source;
pub use overtime_source::{verify_overtime_components, verify_overtime_source};
pub(crate) mod own_days;
mod own_decisions;
pub(crate) mod own_month;
pub use own_month::open_shift;
mod own_record;
mod person_month;
mod preview_week;
mod punch_import;
pub(crate) mod roster;
mod save;
mod save_rules;
pub(crate) mod snapshot;
pub use snapshot::{
    ClosePreview, ensure_close_snapshots, fill_planned_minutes, preview_close_snapshots,
};
pub(crate) mod thresholds;
pub(crate) mod weekly_limit;
mod write_reach;

pub(crate) use board::once_per_target;
pub use board::{BoardAccessFuture, BoardQuery, BoardReadAccess, BoardReadTarget};
pub use board_fold::Folded;
pub use grid_query::GridQuery;

pub const RECORDS_PAGE_LIMIT: usize = 200;

/// Whether the range covers a person as placed on a day.
pub(crate) fn covers(
    access: &BoardReadAccess,
    p: &crate::schedule::org::Person,
) -> Result<bool, crate::schedule::ScheduleStoreError> {
    reaches(access, p.unit, p.workplace_id)
}

/// Whether the range holds a day spent in `unit` at `workplace`: by the workplace, or by the
/// department there.
fn reaches(
    access: &BoardReadAccess,
    unit: Option<uuid::Uuid>,
    workplace: Option<uuid::Uuid>,
) -> Result<bool, crate::schedule::ScheduleStoreError> {
    if access(BoardReadTarget::Person { workplace })? {
        return Ok(true);
    }
    match (unit, workplace) {
        (Some(unit), Some(workplace)) => access(BoardReadTarget::Department { unit, workplace }),
        _ => Ok(false),
    }
}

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
            let site = match kind {
                Level::Workplace => universe.org.workplaces.contains_key(&id).then_some(id),
                // Its people may stand at another workplace than the one it hangs under today, or it under none.
                _ => (universe.org.held_unit(id))
                    .and_then(|_| workplace.or_else(|| universe.org.workplace_of_unit(id))),
            }
            .ok_or(crate::schedule::ScheduleStoreError::NotFound(
                crate::schedule::codes::SCOPE_NOT_FOUND,
            ))?;
            if !access(BoardReadTarget::Scope(Level::Workplace, site))?
                || (kind == Level::Department
                    && !access(BoardReadTarget::Person {
                        workplace: Some(site),
                    })?
                    && !access(BoardReadTarget::Department {
                        unit: id,
                        workplace: site,
                    })?)
            {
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
    use crate::schedule::org::{OrgModel, Unit, Workplace};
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
            layers: Default::default(),
            patterns: HashMap::new(),
            public: HashMap::new(),
            contractual: Vec::new(),
            loaded_years: Vec::new(),
            floors: Vec::new(),
            beginnings: Default::default(),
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

    /// The page counts people by where they stood; opening their line must not ask about another workplace.
    #[test]
    fn a_department_is_judged_at_the_workplace_named_with_it() {
        let (site, other, unit) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut u = sample_universe(Uuid::new_v4(), Uuid::new_v4(), site, other);
        let reader = |own: Uuid| -> BoardReadAccess {
            Box::new(move |target| match target {
                BoardReadTarget::Scope(Level::Workplace, id)
                | BoardReadTarget::Person {
                    workplace: Some(id),
                } => Ok(id == own),
                _ => Ok(false),
            })
        };
        let opened =
            |u: &Universe, at, own| authorize_filters(u, None, at, Some(unit), &reader(own));
        let missing = |r| matches!(r, Err(ScheduleStoreError::NotFound(_)));
        assert!(missing(opened(&u, Some(site), site)));
        // Under no workplace: only the one named with it says where to look.
        u.org.units.insert(unit, Unit::default());
        assert!(opened(&u, Some(site), site).is_ok());
        assert!(opened(&u, Some(site), other).is_err());
        assert!(missing(opened(&u, None, site)));
        // Under another workplace since.
        u.org.units.insert(
            unit,
            Unit {
                is_site: true,
                workplace: Some(other),
                ..Default::default()
            },
        );
        assert!(opened(&u, Some(site), site).is_ok());
        assert!(opened(&u, None, site).is_err());
    }

    #[test]
    fn entity_and_workplace_scoped_callers_see_no_extra_rows_outside_permitted_scope() {
        let (entity_a, entity_b) = (Uuid::new_v4(), Uuid::new_v4());
        let (wp_a1, wp_a2, wp_b1) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut u = sample_universe(entity_a, entity_b, wp_a1, wp_b1);
        u.org.workplaces.insert(
            wp_a2,
            Workplace {
                legal_entity_id: entity_a,
                branch_id: None,
                name: "Site A2".into(),
            },
        );

        let roster = [
            ("a1", Some(entity_a), Some(wp_a1)),
            ("a2", Some(entity_a), Some(wp_a2)),
            ("b1", Some(entity_b), Some(wp_b1)),
            ("unplaced", None, None),
        ];

        // Entity-scoped caller granted Entity A sees only workplaces under Entity A
        // (never Entity B and never unplaced Tenant-only people).
        let entity_a_access: BoardReadAccess = Box::new(move |target| match target {
            BoardReadTarget::Scope(Level::LegalEntity, id) => Ok(id == entity_a),
            BoardReadTarget::Scope(Level::Workplace, id) => Ok(id == wp_a1 || id == wp_a2),
            BoardReadTarget::Person { workplace: Some(w) } => Ok(w == wp_a1 || w == wp_a2),
            BoardReadTarget::Person { workplace: None } => Ok(false),
            _ => Ok(false),
        });
        assert!(authorize_filters(&u, Some(entity_a), None, None, &entity_a_access).is_ok());
        assert!(authorize_filters(&u, Some(entity_b), None, None, &entity_a_access).is_err());
        let entity_visible: Vec<&str> = roster
            .iter()
            .filter(|(_, le, wp)| {
                *le == Some(entity_a)
                    && entity_a_access(BoardReadTarget::Person { workplace: *wp }).unwrap()
            })
            .map(|(tag, _, _)| *tag)
            .collect();
        assert_eq!(entity_visible, vec!["a1", "a2"]);

        // Workplace-scoped caller granted only wp_a1 inside Entity A can filter by Entity A,
        // yet row-level authorization still confines them strictly to wp_a1 (never sibling wp_a2).
        let wp_a1_access: BoardReadAccess = Box::new(move |target| match target {
            BoardReadTarget::Scope(Level::Workplace, id) => Ok(id == wp_a1),
            BoardReadTarget::Person { workplace: Some(w) } => Ok(w == wp_a1),
            _ => Ok(false),
        });
        assert!(authorize_filters(&u, Some(entity_a), None, None, &wp_a1_access).is_ok());
        let wp_visible: Vec<&str> = roster
            .iter()
            .filter(|(_, le, wp)| {
                *le == Some(entity_a)
                    && wp_a1_access(BoardReadTarget::Person { workplace: *wp }).unwrap()
            })
            .map(|(tag, _, _)| *tag)
            .collect();
        assert_eq!(wp_visible, vec!["a1"]);
    }
}
