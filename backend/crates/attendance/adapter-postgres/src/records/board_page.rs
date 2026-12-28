// SPDX-License-Identifier: LicenseRef-Proprietary
//! Filter and page rows only after the full authorized scope has been counted.
use console_attendance_application::records_read::BoardGroup;
use console_attendance_domain::schedule::DayKind;
use uuid::Uuid;

use super::board::declared;
use super::{BoardQuery, RECORDS_PAGE_LIMIT};

/// A list of one kind of row folds nobody.
fn fold_nothing(g: &mut BoardGroup) {
    (g.hidden, g.clocked_in, g.waiting) = (0, 0, 0);
}

/// The groups and rows the query keeps, rows with marks first.
fn arrange(groups: &mut Vec<BoardGroup>, q: &BoardQuery) {
    if q.issues_only {
        groups.retain(|g| g.marks.blocking + g.marks.decision + g.marks.info > 0);
    }
    for g in groups.iter_mut() {
        if q.no_schedule_only {
            g.rows.retain(|r| r.day.plan.kind == DayKind::NoSchedule);
            fold_nothing(g);
        }
        g.rows.sort_by_key(|r| {
            (
                r.day.marks.is_empty(),
                r.day
                    .marks
                    .iter()
                    .map(|m| m.tone_on(declared(&r.day)))
                    .min(),
                r.employee_number.clone(),
            )
        });
    }
    if q.no_schedule_only {
        groups.retain(|g| g.no_schedule > 0);
    }
}

pub(super) fn page(groups: &mut Vec<BoardGroup>, q: &BoardQuery) -> Option<Uuid> {
    arrange(groups, q);
    if q.folded.is_some() {
        groups.retain(|g| (g.workplace_id, g.unit_id) == (q.workplace_id, q.unit_id));
    }
    if let Some(mark) = q.mark {
        for group in groups.iter_mut() {
            group.rows.retain(|row| row.day.marks.contains(&mark));
            fold_nothing(group);
        }
        groups.retain(|group| !group.rows.is_empty());
    }
    let mut ids: Vec<_> = groups
        .iter()
        .flat_map(|g| &g.rows)
        .map(|row| row.employee_id)
        .filter(|id| q.cursor.is_none_or(|cursor| *id > cursor))
        .collect();
    ids.sort_unstable();
    let limit = q
        .limit
        .map(|limit| limit.clamp(1, RECORDS_PAGE_LIMIT))
        .unwrap_or(ids.len());
    let next_cursor = (ids.len() > limit).then(|| ids[limit - 1]);
    ids.truncate(limit);
    if q.cursor.is_some() || q.limit.is_some() {
        for group in groups.iter_mut() {
            group
                .rows
                .retain(|row| ids.binary_search(&row.employee_id).is_ok());
        }
        groups.retain(|group| !group.rows.is_empty());
    }
    next_cursor
}
